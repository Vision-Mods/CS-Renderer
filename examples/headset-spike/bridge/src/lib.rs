//! M6/M11 spike bridge: draws CS3D Renderer's headset renderer (a synthetic scene of cards) into a CompositorServices
//! drawable's `MTLTexture`, wrapped with `create_texture_from_hal`. Swift passes each frame's drawable texture and
//! the eyes' view-projection matrices (window space to clip space).

use cs3d_renderer::headset::{EyeTarget, HeadsetRenderer};
use cs3d_renderer::{ATLAS_SIZE, Card, Scene, Target};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLTexture, MTLTextureType};
use std::ffi::c_void;
use wgpu::hal::api::Metal;

const FRAME: (u32, u32) = (1280, 720);

pub struct Headset {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: HeadsetRenderer,
    atlas: Vec<u8>,
    cards: Vec<Card>,
    palette: [u8; 1024],
    first: bool,
    same_device: Option<bool>,
    srgb: bool,
}

/// A grid of sprites, each its own colour, on planes that tilt and sink with their row and column
fn scene() -> (Vec<u8>, Vec<Card>, [u8; 1024]) {
    let mut atlas = vec![0u8; (ATLAS_SIZE as usize).pow(2)];
    let mut cards = Vec::new();
    // 16 sprites of 24 × 16 pixels with a border
    for n in 0..16u32 {
        for y in 0..16usize {
            for x in 0..24usize {
                let edge = x == 0 || y == 0 || x == 23 || y == 15;
                atlas[y * ATLAS_SIZE as usize + (n as usize * 24 + x)] = if edge { 255 } else { 1 + n as u8 };
            }
        }
    }
    for row in 0..30 {
        for col in 0..40 {
            let n = (row * 7 + col * 3) % 16;
            cards.push(Card {
                view_x: col as f32 * 32.0,
                view_y: row as f32 * 24.0,
                depth: -(((col * 13 + row * 29) % 40) as f32) * 8.0,
                depth_step_x: -0.1,
                depth_step_y: 0.0,
                atlas_x: (n * 24) as u16,
                atlas_y: 0,
                width: 24,
                height: 16,
                ..Default::default()
            });
        }
    }
    let mut palette = [0u8; 1024];
    for i in 1..256usize {
        let hue = (i as f32 / 17.0) * 6.28;
        let c = |o: f32| ((hue + o).sin() * 0.5 + 0.5) * 255.0;
        let colour = if i == 255 { [255, 255, 255] } else { [c(0.0) as u8, c(2.1) as u8, c(4.2) as u8] };
        palette[i * 4..i * 4 + 4].copy_from_slice(&[colour[0], colour[1], colour[2], 255]);
    }
    (atlas, cards, palette)
}

#[unsafe(no_mangle)]
pub extern "C" fn cs_headset_create(srgb: u32) -> *mut Headset {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
        eprintln!("headset: no adapter");
        return std::ptr::null_mut();
    };
    let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else {
        return std::ptr::null_mut();
    };
    let format = if srgb != 0 {
        wgpu::TextureFormat::Bgra8UnormSrgb
    } else {
        wgpu::TextureFormat::Bgra8Unorm
    };
    let renderer = HeadsetRenderer::new(&device, format);
    let (atlas, cards, palette) = scene();
    Box::into_raw(Box::new(Headset {
        device,
        queue,
        renderer,
        atlas,
        cards,
        palette,
        first: true,
        same_device: None,
        srgb: srgb != 0,
    }))
}

/// Draws every slice of `texture` (an `id<MTLTexture>`) with the matching matrix of `view_proj` (16 floats a slice,
/// column major). `device` is the layer's `id<MTLDevice>`. Returns whether it drew.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cs_headset_draw(
    headset: *mut Headset,
    device: *mut c_void,
    texture: *mut c_void,
    width: u32,
    height: u32,
    layers: u32,
    is_array: u32,
    view_proj: *const f32,
) -> u32 {
    let headset = unsafe { &mut *headset };
    let Some(raw) = (unsafe { Retained::<ProtocolObject<dyn MTLTexture>>::retain(texture.cast()) }) else {
        return 0;
    };
    if headset.same_device.is_none() {
        let theirs = unsafe { headset.device.as_hal::<Metal>() }
            .map(|hal| Retained::as_ptr(hal.raw_device()).cast::<c_void>());
        headset.same_device = Some(theirs == Some(device));
        eprintln!("headset: wgpu's MTLDevice is the layer's: {:?}", headset.same_device);
    }
    if headset.first {
        headset.first = false;
        let scene = Scene {
            atlas: &headset.atlas,
            atlas_changed: 0..16,
            cards: &headset.cards,
            remaps: &[],
            view_per_pixel: 1.0,
            sprite_scale: 1,
        };
        let view = Target {
            viewport_x: 0,
            viewport_y: 0,
            width: FRAME.0,
            height: FRAME.1,
            frame_width: FRAME.0,
            frame_height: FRAME.1,
            backing: 0,
        };
        headset
            .renderer
            .set_frame(&headset.device, &headset.queue, &scene, &view, &headset.palette);
    }
    let format = if headset.srgb {
        wgpu::TextureFormat::Bgra8UnormSrgb
    } else {
        wgpu::TextureFormat::Bgra8Unorm
    };
    let (raw_type, layers) = if is_array != 0 {
        (MTLTextureType::Type2DArray, layers)
    } else {
        (MTLTextureType::Type2D, 1)
    };
    let hal = unsafe {
        wgpu::hal::metal::Device::texture_from_raw(
            raw,
            format,
            raw_type,
            layers,
            1,
            wgpu::hal::CopyExtent {
                width,
                height,
                depth: 1,
            },
            None,
        )
    };
    let desc = wgpu::TextureDescriptor {
        label: Some("drawable"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    };
    let texture = unsafe {
        headset
            .device
            .create_texture_from_hal::<Metal>(hal, &desc, wgpu::TextureUses::UNINITIALIZED, false)
    };
    let views: Vec<wgpu::TextureView> = (0..layers)
        .map(|layer| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    let matrices = unsafe { std::slice::from_raw_parts(view_proj, layers as usize * 16) };
    let eyes: Vec<EyeTarget> = views
        .iter()
        .enumerate()
        .map(|(i, view)| {
            let m = &matrices[i * 16..i * 16 + 16];
            EyeTarget {
                view_proj: [
                    [m[0], m[1], m[2], m[3]],
                    [m[4], m[5], m[6], m[7]],
                    [m[8], m[9], m[10], m[11]],
                    [m[12], m[13], m[14], m[15]],
                ],
                view,
            }
        })
        .collect();
    headset.renderer.draw(&headset.device, &headset.queue, &eyes, (width, height));
    // The drawable is presented after this returns: wait for the work, as a first measure
    let _ = headset.device.poll(wgpu::PollType::wait_indefinitely());
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cs_headset_destroy(headset: *mut Headset) {
    if !headset.is_null() {
        drop(unsafe { Box::from_raw(headset) });
    }
}
