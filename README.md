# CS3D Renderer

**See the depth in OpenLoco and OpenRCT2 without losing the original pixel art.**

| Rotating the view | Leaning while panning |
| --- | --- |
| ![The view swinging through four rotations](docs/rotate.webp) | ![The eye leaning as the view pans, there and back](docs/lean.webp) |

| 3D depth in VR (Coming Soon) |
| --- |
| ![The game's window seen from its left, then its right, with the park's depth behind it](docs/vr.webp) |

Captured in OpenRCT2 with `scripts/demo`. VR is coming soon; this view is simulated: the headset renderer draws the middle of the window as someone walking from its left to its right would see it.

**CS3D Renderer** stands for **Chris Sawyer 3D Renderer**. It places the games’ own sprites in 3D. Watch scenery slide past in parallax as the camera turns, or enable **Lean with panning** for a subtle sense of depth as you move around. The game still draws its own interface, and the view matches the original 2D rendering at rest.

## Get started

You need a game build with **renderer plugin API 1**. The standard upstream releases aren’t compatible unless they include that API.

| Game | Compatible source branch | Where to select the plugin |
| --- | --- | --- |
| OpenLoco | [`renderer-plugins`](https://github.com/Vision-Mods/OpenLoco/tree/renderer-plugins) | **Options → Rendering → Renderer** |
| OpenRCT2 | [`renderer-plugins`](https://github.com/Vision-Mods/OpenRCT2/tree/renderer-plugins) | **Options → Rendering → Main view** (use a software drawing engine) |

1. Download the zip for your system from [Releases](https://github.com/Vision-Mods/CS3D-Renderer/releases) (macOS Apple silicon is signed and notarized; Windows and Linux x64), or [build it from source](#build-from-source). The plugin must match the game's CPU architecture.
2. Unzip it. In the game, choose **Options → Rendering → Open Renderers Folder**, copy the library (`libcs3d_renderer.dylib`, `cs3d_renderer.dll` or `libcs3d_renderer.so`) into that folder, and restart the game.
3. Select **CS3D Renderer** in the menu above, then rotate or pan the main view. Choose the built-in renderer again to switch back.

## Performance

**While the effects aren't visible, CS3D costs next to nothing:** the game draws the view itself, and the table shows the same times as the built-in renderer. The depth effect only runs while you rotate, or pan with **Lean with panning** on (the default). Then CS3D redraws the whole view each frame, which takes a few extra milliseconds on an Apple M4 Pro, still well inside a 60 fps frame (16.7 ms). On a slower machine or zoomed far out, it skips the effect and the game pans normally rather than stutter.

Times per frame, mean / 95th percentile:

| Game | Camera | Built-in mean / p95 | CS3D mean / p95 |
| --- | --- | ---: | ---: |
| OpenLoco (2048 × 1152) | Still | 0.05 / 0.22 ms | 0.05 / 0.24 ms |
| OpenLoco (2048 × 1152) | Panning, Lean with panning off | 0.13 / 0.33 ms | 0.13 / 0.33 ms |
| OpenLoco (2048 × 1152) | Panning, Lean with panning on | — | 4.33 / 6.04 ms |
| OpenRCT2 (2560 × 1285) | Still | 3.79 / 4.25 ms | 3.98 / 4.80 ms |
| OpenRCT2 (2560 × 1285) | Panning, Lean with panning off | 4.91 / 5.53 ms | 4.80 / 5.35 ms |
| OpenRCT2 (2560 × 1285) | Panning, Lean with panning on | — | 9.37 / 10.25 ms |

<sub>`scripts/bench`, release builds on macOS 27.3, scripted pan at zoom level 0, three interleaved runs per row. Times are the game drawing its window, not whole-game frames. Still views redraw only what changed, so they cost almost nothing. Forcing a whole-viewport redraw every frame (`scripts/bench --whole-viewport`, 2560 × 1440) takes 6.31 / 6.67 ms built in against CS3D's 7.47 / 8.90 ms in OpenLoco, and 1.58 / 2.01 ms against 6.04 / 7.94 ms in OpenRCT2.</sub>

## Build from source

Install the stable Rust toolchain, then run:

```sh
cargo build --release --locked
```

Cargo writes the plugin to its `release` output directory (`target/release` by default): `libcs3d_renderer.dylib` on macOS, `libcs3d_renderer.so` on Linux, or `cs3d_renderer.dll` on Windows.

If you already have a sibling checkout of either game configured for a Ninja build, `scripts/install openloco` or `scripts/install openrct2` builds and installs the plugin, builds the game, and launches it. Add `--no-run` to build without launching.

`scripts/bench` reruns the Performance table above: it builds timing copies of both games, then times each renderer still and panning (`--baseline <git rev>` adds the plugin at that revision, to compare a change). The games run in the background without taking focus, so you can keep working in a fullscreen app.

`scripts/demo openloco` (or `openrct2`) captures looping animated WebPs of the rotation, lean, and VR views into `target/demo/` (the ones above are in `docs/`); it needs `img2webp` (`brew install webp`).

## How it works

The plugin uses the game’s sprite and palette data to draw the viewport. It measures a CPU reference renderer and a [wgpu](https://wgpu.rs/) GPU renderer (Metal, Vulkan, or Direct3D 12), then uses the faster one on your machine. If the plugin can’t draw a frame, the game falls back to its built-in renderer.

Both games load the same library through their own APIs: [OpenLoco](vendor/openloco/RendererPluginApi.h) and [OpenRCT2](vendor/openrct2/RendererPluginApi.h).

```sh
cargo test                                     # includes both host API tests
cargo run --release --example probe             # inspect the GPU adapter
cargo test --release measure -- --ignored --nocapture  # compare CPU and GPU timings
```

[MIT licensed](LICENSE). Not affiliated with OpenLoco, OpenRCT2, or Chris Sawyer.
