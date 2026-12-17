# CS3D Renderer

- Games own their plugin APIs; this implements them. `vendor/openloco/RendererPluginApi.h` is a verbatim copy of
  OpenLoco's `src/OpenLoco/include/OpenLoco/Ui/RendererPluginApi.h`, mirrored by `src/openloco.rs`;
  `vendor/openrct2/RendererPluginApi.h` of OpenRCT2's `src/openrct2-ui/renderers/RendererPluginApi.h` (branch
  `renderer-plugins` on the Vision-Mods fork), mirrored by `src/openrct2.rs`. Update each header, its copy and its
  mirror together. Never put CS3D Renderer-specific code in a game.
- MIT: never copy from OpenRCT2 (GPL); its plugin API header alone is MIT. Port from OpenLoco's MIT code or from
  behaviour.
- `scripts/install openloco|openrct2 [--no-run] [game args]` puts a release build in the game's renderers folder,
  then builds the game (its repo next to this one) and runs it.
- `scripts/bench [openloco] [openrct2] [--rounds N] [--baseline REV] ...` is the README's Performance table: it links
  timing builds of the games (`examples/bench`: patched copies of a few sources, never the games' repos) into Cargo's
  target directory and times built-in vs CS3D (lean off and on; vs the plugin at REV) still and panning, the simulation running, rounds
  interleaved, the games in the background (SDL hints; `awake.m` holds off App Nap): the games'
  own frames (built in, still redraws only what changed and panning shifts pixels, so it is far cheaper than a plugin
  painting the whole view), or `--whole-viewport` every frame. Rerun it after changing the per-pixel paths; if a game's source moved, update the patch anchors in `examples/bench/main.rs`.
- `scripts/demo openloco|openrct2 [--size WxH] [--fps N] [--keep] [save]` installs, runs the game on a save and has the
  plugin (`src/demo.rs`, on `CS3D_RENDERER_DEMO=<dir>`) play a scripted rotation, lean and VR walk-around (`headset`) on
  its own 60 Hz clock, saving the view's middle as PPMs; img2webp (`brew install webp`) makes looping
  `target/demo/<game>-rotate|lean|vr.webp`.
- `scripts/package [--no-notarize]` builds the macOS arm64 release, signs it with the Developer ID named by
  `git config cs3d.signIdentity` (local only) and notarizes it, into `target/package/*.zip`. Publishing is the user's call.
- Remaining work is in the Dev Ready backlog, not repo files.
- `cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test` before committing. Tests need `cc`/`c++` on
  PATH. GPU tests skip without an adapter; `CS3D_RENDERER_REQUIRE_GPU=1` makes them fail instead.

## How it works

- Rust cdylib exporting `openloco_renderer_plugin` and `openrct2_renderer_plugin`. Each game paints as usual and hands
  over every painted image by column (sort box, tile); the plugin draws the view's palette indices into the game's
  buffer, before the call returns (the game puts its UI over it). No plugin or a failed draw = the game's own 2D view.
- `openloco`/`openrct2` only mirror their header and adapt to `host`; `host` is everything shared: images drawn once
  into the 8192² `atlas` through the game's calls, `geometry` places them as cards on planes (bounding boxes, tile
  slopes), `camera` swings the eye through rotations (the game asks the plugin first) and leans it as the view pans
  (`update` hands over the view; zooming never moves the eye; no lean where that zoom and size took over 1/60 s from the
  game's update to the plugin's draw done, on the renderer kept; zoomed out the plugin's part is ~10 ms on an M4 Pro, so
  keep it lean: images are cropped to their sprites' opaque columns and to what the eye can see, and big per-frame
  arrays are written in place, never concatenated), `reference` is the CPU renderer, `gpu` (wgpu: Vulkan/DX12/Metal,
  WGSL) must give the same pixels, `renderers` times both and uses the faster. `options` is the plugin's menu options.
- Plugin options: a static `options` list on the plugin struct, each a short choice list (two = on/off). The game
  shows them in Options, keeps the choices in its settings and answers the host's `get_option_choice`. For automated
  testing only: `CS3D_RENDERER_LEAN=0|1` overrides the choice, `CS3D_RENDERER=cpu|gpu` forces a renderer (else the faster).
- Per-pixel maths is whole numbers (box-local fixed-point homography, fixed-point depth; no f64 in WGSL) so CPU and GPU
  agree exactly. Cards whose numbers fit under 2^30 within 1/64 sprite pixel are `narrow`: the GPU works them in 32
  bits (Apple GPUs emulate i64); the rest stay i64. Placement stays on the CPU for the same reason (f64).
  Zoomed out, `get_image`'s zoom parameter gives the game's own zoomed sprites, so rest matches 2D.
- Blended cards (water) tint their column as in 2D and leave a per-pixel veil that tints what's drawn later behind
  them (`reference::VEIL_MARGIN`), so the seabed seen from aside stays under the water.
- Cards must stay planes in the window's space (`reference::sink`), so cards cut from one image and level ground meet
  exactly from any eye; sloped tiles take a quarter-pixel margin (`EDGE_SHIFT`), their overlays (snow) only off the tile's ground sprite so dithering keeps its holes; seen 1:1, overlays keep the pixels' checkerboard parity (`Placed::snap`) so dithering doesn't shimmer. Seams: `swinging_leaves_no_seams_in_the_ground`/`_in_snow`.
- Release builds abort on panic; entry points catch unwinds. The game calls on its main thread; the plugin calls the
  game only from within those calls. Hardened-runtime games need `disable-library-validation` to load plugins.
- The headset ("Vision Pro") means a Mac drawing through a macOS 27 remote immersive space (CompositorServices
  `MTLTexture`s wrapped by wgpu's Metal HAL), not visionOS. One wgpu backend, no Vulkan-on-Metal.
- Measured (M4 Pro, 8,000 cards): CPU vs GPU 1080p 3.9/1.4 ms, 4K 16.5/3.6 ms; in game at 1440p the GPU wins by 2-3 ms. The GPU path is about half fixed cost
  (submit, readback, CPU placing); short bursts also leave the GPU's clocks low.
