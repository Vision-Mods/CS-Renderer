//! The headset renderer: the cards of a frame as quads in 3D, drawn in colours for each eye of a headset. The window
//! the game is drawn in floats in front of the player, 2 metres across, and each card sits behind it as far as it
//! would be pushed on a desktop (`reference.rs`), scaled along the rays from where a desktop eye rests so that from
//! there the cards line up with the game's frame. From anywhere else, the eyes see the depth for real.
//!
//! Window space, in metres: the window's middle is the origin, x right, y up, z towards the player; the desktop eye
//! rests at `SCREEN_DISTANCE` on z. The caller makes each eye's view and projection from the headset's tracking.
//!
//! Limits so far: blended cards (glass, water) are left out, and cards are ordered by depth, with later painted
//! cards winning ties, rather than by the game's paint columns as the desktop renderers do.

use crate::atlas::ATLAS_SIZE;
use crate::geometry::BLENDED;
use crate::reference::{SCREEN_DISTANCE, SCREEN_WIDTH, Scene, Target};
use wgpu::util::DeviceExt;

/// A card's GPU form (headset.wgsl `Card`)
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GpuCard {
    corner: [[f32; 4]; 4],
    flat_xy: [[f32; 4]; 4],
    atlas: [u32; 4],
    fold: [i32; 4], // the half of a folded ground tile it keeps, in sprite pixels (`reference::Placed::fold`)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    rect: [f32; 4],
    srgb: u32,
    order: f32,
    pad: [u32; 2],
}

fn bytes<T>(values: &[T]) -> &[u8] {
    // Plain old data with no padding bytes that matter: copied to the GPU as is
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

/// One eye: window space to clip space (column major, as wgpu takes it) and where it is drawn
pub struct EyeTarget<'a> {
    pub view_proj: [[f32; 4]; 4],
    pub view: &'a wgpu::TextureView,
}

pub struct HeadsetRenderer {
    atlas: wgpu::Texture,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    palette: wgpu::Buffer,
    cards: Option<wgpu::Buffer>,
    card_capacity: usize,
    count: u32,
    rect: [f32; 4],
    depth: Option<(wgpu::Texture, (u32, u32))>,
    srgb: bool,
}

impl HeadsetRenderer {
    pub fn new(device: &wgpu::Device, colour: wgpu::TextureFormat) -> Self {
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("headset atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("headset"),
            entries: &[
                entry(0, both, buffer(wgpu::BufferBindingType::Uniform)),
                entry(1, both, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
                entry(
                    2,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    3,
                    wgpu::ShaderStages::FRAGMENT,
                    buffer(wgpu::BufferBindingType::Uniform),
                ),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("headset"),
            source: wgpu::ShaderSource::Wgsl(include_str!("headset.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("headset"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(colour.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let palette = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("headset palette"),
            size: 256 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            atlas,
            pipeline,
            layout,
            palette,
            cards: None,
            card_capacity: 0,
            count: 0,
            rect: [0.0; 4],
            depth: None,
            srgb: matches!(
                colour,
                wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
            ),
        }
    }

    /// Takes a frame: its sprites (the atlas rows drawn into since the last one), its cards placed in the window's
    /// space, and the palette (256 colours of r, g, b, a bytes)
    pub fn set_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        view: &Target,
        palette: &[u8; 1024],
    ) {
        let whole = [0, 0, view.width, view.height];
        self.set_frame_within(device, queue, scene, view, palette, whole);
    }

    /// As `set_frame`, showing only a part of the viewport (left, top, width, height in its pixels): the rest is cut
    /// away as the viewport's edges are
    pub fn set_frame_within(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        view: &Target,
        palette: &[u8; 1024],
        within: [u32; 4],
    ) {
        let rows = scene.atlas_changed.start..scene.atlas_changed.end.min(ATLAS_SIZE);
        if !rows.is_empty() && scene.atlas.len() == (ATLAS_SIZE as usize).pow(2) {
            let start = rows.start as usize * ATLAS_SIZE as usize;
            let end = rows.end as usize * ATLAS_SIZE as usize;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: rows.start,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &scene.atlas[start..end],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS_SIZE),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: ATLAS_SIZE,
                    height: rows.end - rows.start,
                    depth_or_array_layers: 1,
                },
            );
        }
        let colours: Vec<[f32; 4]> = palette
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| c.map(|b| f32::from(b) / 255.0))
            .collect();
        queue.write_buffer(&self.palette, 0, bytes(&colours));

        let (cards, rect) = place_cards(scene, view, within);
        self.rect = rect;
        self.count = cards.len() as u32;
        if cards.len() > self.card_capacity {
            self.card_capacity = cards.len().next_power_of_two().max(1024);
            self.cards = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("headset cards"),
                size: (self.card_capacity * size_of::<GpuCard>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.cards
            && !cards.is_empty()
        {
            queue.write_buffer(buffer, 0, bytes(&cards));
        }
    }

    /// Draws the last frame for each eye, into its target (all `size`), clearing it to transparent
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, eyes: &[EyeTarget], size: (u32, u32)) {
        if self.depth.as_ref().is_none_or(|(_, have)| *have != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("headset depth"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((texture, size));
        }
        let depth_view = self.depth.as_ref().unwrap().0.create_view(&Default::default());
        let atlas_view = self.atlas.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        for eye in eyes {
            let uniform = FrameUniform {
                view_proj: eye.view_proj,
                rect: self.rect,
                srgb: u32::from(self.srgb),
                order: ORDER,
                pad: [0; 2],
            };
            let frame = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytes(&[uniform]),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("headset eye"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: eye.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(cards), true) = (&self.cards, self.count > 0) {
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: frame.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: cards.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: self.palette.as_entire_binding(),
                        },
                    ],
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..6, 0..self.count);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Metres each later card sits nearer than the one before: about a millimetre over 10,000 cards
const ORDER: f32 = 1e-7;

/// The projection and view for an eye at `eye` (window space) looking at the window straight on, through the window's
/// frame: the desktop's view from where it rests when `eye` is (0, 0, SCREEN_DISTANCE)
pub fn eye_through_window(eye: [f32; 3], frame_width: u32, frame_height: u32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let half_w = (SCREEN_WIDTH / 2.0) as f32;
    let half_h = half_w * frame_height as f32 / frame_width as f32;
    // The window's edges seen from the eye, at the near plane
    let depth = eye[2];
    let scale = near / depth;
    let (l, r) = ((-half_w - eye[0]) * scale, (half_w - eye[0]) * scale);
    let (b, t) = ((-half_h - eye[1]) * scale, (half_h - eye[1]) * scale);
    // Frustum (column major), then the eye's move
    let frustum = [
        [2.0 * near / (r - l), 0.0, 0.0, 0.0],
        [0.0, 2.0 * near / (t - b), 0.0, 0.0],
        [(r + l) / (r - l), (t + b) / (t - b), far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ];
    let mut out = [[0.0; 4]; 4];
    for (c, column) in out.iter_mut().enumerate() {
        for (row, value) in column.iter_mut().enumerate() {
            // frustum * translate(-eye)
            *value = frustum[c][row];
        }
    }
    // The translation column: frustum * (-eye, 1)
    for row in 0..4 {
        out[3][row] = frustum[3][row] - eye[0] * frustum[0][row] - eye[1] * frustum[1][row] - eye[2] * frustum[2][row];
    }
    out
}

/// The scene's cards as quads in the window's space, and the part of the viewport shown (`within`: left, top, width,
/// height in its pixels) on the window (left, right, bottom, top)
fn place_cards(scene: &Scene, view: &Target, within: [u32; 4]) -> (Vec<GpuCard>, [f32; 4]) {
    let view_per_pixel = scene.view_per_pixel;
    let pixels_per_metre = f64::from(view.frame_width) / SCREEN_WIDTH;
    let middle_x = f64::from(view.frame_width) / 2.0 - f64::from(view.viewport_x);
    let middle_y = f64::from(view.frame_height) / 2.0 - f64::from(view.viewport_y);
    let metres_per_unit = crate::reference::DEPTH_STRENGTH * 2f64.sqrt() / view_per_pixel / pixels_per_metre;
    let scale = f64::from(scene.sprite_scale.max(1));

    // A point of the view on the window's surface, in metres
    let flat = |view_x: f64, view_y: f64| {
        (
            (view_x / view_per_pixel - middle_x) / pixels_per_metre,
            -(view_y / view_per_pixel - middle_y) / pixels_per_metre,
        )
    };
    let [x, y, width, height] = within.map(f64::from);
    let (left, top) = flat(x * view_per_pixel, y * view_per_pixel);
    let (right, bottom) = flat((x + width) * view_per_pixel, (y + height) * view_per_pixel);
    let rect = [left as f32, right as f32, bottom as f32, top as f32];

    let mut cards = Vec::with_capacity(scene.cards.len());
    for card in scene.cards {
        if card.flags & BLENDED != 0 || card.width == 0 || card.height == 0 {
            continue;
        }
        let (w, h) = (f64::from(card.width), f64::from(card.height));
        let mut gpu = GpuCard {
            atlas: [
                u32::from(card.atlas_x),
                u32::from(card.atlas_y),
                u32::from(card.width),
                u32::from(card.height),
            ],
            fold: {
                let k = scene.sprite_scale.max(1) as i32;
                let [a, b, c] = card.fold;
                [2 * a * k, 2 * b * k, (a + b) * k + c, 0]
            },
            ..Default::default()
        };
        const CORNERS: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (c, corner) in CORNERS.iter().enumerate() {
            let x = f64::from(card.view_x) + corner[0] * w * scale;
            let y = f64::from(card.view_y) + corner[1] * h * scale;
            let depth = f64::from(card.depth) + f64::from(card.depth_step_x) * x + f64::from(card.depth_step_y) * y;
            // As the desktop sinks it (`reference::sink`), so the card is a plane
            let push = crate::reference::sink(crate::reference::linear_push(depth, metres_per_unit));
            let (fx, fy) = flat(x, y);
            // Along the ray from the desktop eye's rest, sunk behind the window by push
            let along = (SCREEN_DISTANCE + push) / SCREEN_DISTANCE;
            gpu.corner[c] = [(fx * along) as f32, (fy * along) as f32, (-push) as f32, 1.0];
            gpu.flat_xy[c] = [fx as f32, fy as f32, 0.0, 0.0];
        }
        cards.push(gpu);
    }
    (cards, rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Eye;
    use crate::geometry::Card;
    use crate::gpu::tests::gpu;
    use crate::reference::ReferenceRenderer;

    const FRAME: (u32, u32) = (320, 240);
    const VIEW: (u32, u32) = (160, 120);

    /// Draws cards over a sprite sheet on the reference renderer (indices) and on the headset renderer from the
    /// desktop eye's rest, returning both as colours per pixel of the viewport
    type Pixels = Vec<[u8; 4]>;

    fn both(sprites: &[(u16, u16, u16, u8)], cards: &[Card]) -> Option<(Pixels, Pixels)> {
        let gpu = gpu()?;
        let (device, queue) = (gpu.device(), gpu.queue());
        let mut atlas = vec![0u8; (ATLAS_SIZE as usize).pow(2)];
        for &(x, w, h, index) in sprites {
            for y in 0..h as usize {
                for i in 0..w as usize {
                    atlas[y * ATLAS_SIZE as usize + x as usize + i] = index;
                }
            }
        }
        let scene = Scene {
            atlas: &atlas,
            atlas_changed: 0..64,
            cards,
            remaps: &[],
            view_per_pixel: 1.0,
            sprite_scale: 1,
        };
        let view = Target {
            viewport_x: 80,
            viewport_y: 60,
            width: VIEW.0,
            height: VIEW.1,
            frame_width: FRAME.0,
            frame_height: FRAME.1,
            backing: 0,
        };
        // The palette: index i is (i, 2i, 3i)
        let mut palette = [0u8; 1024];
        for i in 0..256 {
            palette[i * 4..i * 4 + 4].copy_from_slice(&[i as u8, (2 * i) as u8, (3 * i) as u8, 255]);
        }

        let mut indices = vec![0u8; (VIEW.0 * VIEW.1) as usize];
        ReferenceRenderer::default().draw(&scene, &view, Eye::default(), &mut indices, VIEW.0 as usize);
        let expected = indices
            .iter()
            .map(|&i| {
                if i == 0 {
                    [0, 0, 0, 0]
                } else {
                    [i, i.wrapping_mul(2), i.wrapping_mul(3), 255]
                }
            })
            .collect();

        let mut renderer = HeadsetRenderer::new(device, wgpu::TextureFormat::Rgba8Unorm);
        renderer.set_frame(device, queue, &scene, &view, &palette);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: FRAME.0,
                height: FRAME.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let target_view = target.create_view(&Default::default());
        let view_proj = eye_through_window([0.0, 0.0, SCREEN_DISTANCE as f32], FRAME.0, FRAME.1, 0.1, 20.0);
        renderer.draw(
            device,
            queue,
            &[EyeTarget {
                view_proj,
                view: &target_view,
            }],
            FRAME,
        );
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(FRAME.0 * FRAME.1 * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(FRAME.0 * 4),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: FRAME.0,
                height: FRAME.1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = read.slice(..).get_mapped_range().expect("mapped").to_vec();
        let mut got = Vec::new();
        for y in 0..VIEW.1 {
            for x in 0..VIEW.0 {
                let at = (((y + view.viewport_y as u32) * FRAME.0 + x + view.viewport_x as u32) * 4) as usize;
                got.push([data[at], data[at + 1], data[at + 2], data[at + 3]]);
            }
        }
        Some((expected, got))
    }

    fn card(x: f32, y: f32, atlas_x: u16, w: u16, h: u16, depth: f32) -> Card {
        Card {
            view_x: x,
            view_y: y,
            depth,
            atlas_x,
            width: w,
            height: h,
            ..Default::default()
        }
    }

    #[test]
    fn at_the_desktop_eyes_rest_the_headset_view_is_the_frame() {
        // Two sprites side by side at different depths, and a third partly behind the second
        let sprites = [(0, 20, 12, 5), (32, 16, 10, 9), (64, 30, 6, 200)];
        let cards = [
            card(10.0, 8.0, 0, 20, 12, -50.0),
            card(60.0, 30.0, 32, 16, 10, -300.0),
            card(52.0, 36.0, 64, 30, 6, -100.0),
        ];
        let Some((expected, got)) = both(&sprites, &cards) else {
            return;
        };
        let different = expected.iter().zip(&got).filter(|(a, b)| a != b).count();
        // Only the cards' edges, where a pixel's centre can fall either side of a sprite's edge
        assert!(
            different * 100 < expected.len(),
            "{different} of {} pixels differ",
            expected.len()
        );
        // And the sprites are really there
        assert!(got.iter().filter(|p| p[3] == 255).count() > 400);
    }
}
