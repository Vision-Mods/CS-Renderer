# CS3D Renderer

**See the depth in OpenLoco and OpenRCT2 without losing the original pixel art.**

| Rotating the view | Leaning while panning |
| --- | --- |
| ![The view swinging through four rotations](docs/rotate.webp) | ![The eye leaning as the view pans, there and back](docs/lean.webp) |

| 3D depth in VR |
| --- |
| ![The game's window seen from its left, then its right, with the park's depth behind it](docs/vr.webp) |

Captured in OpenRCT2 with `scripts/demo`. The VR view is simulated: the headset renderer draws the middle of the window as someone walking from its left to its right would see it.

**CS3D Renderer** stands for **Chris Sawyer 3D Renderer**. It places the games’ own sprites in 3D. Watch scenery slide past in parallax as the camera turns, or enable **Lean with panning** for a subtle sense of depth as you move around. The game still draws its own interface, and the view matches the original 2D rendering at rest.

## Get started

You need a game build with **renderer plugin API 1**. The standard upstream releases aren’t compatible unless they include that API.

| Game | Compatible source branch | Where to select the plugin |
| --- | --- | --- |
| OpenLoco | [`renderer-plugins`](https://github.com/Vision-Mods/OpenLoco/tree/renderer-plugins) | **Options → Rendering → Renderer** |
| OpenRCT2 | [`renderer-plugins`](https://github.com/Vision-Mods/OpenRCT2/tree/renderer-plugins) | **Options → Rendering → Main view** (use a software drawing engine) |

1. Check [Releases](https://github.com/Vision-Mods/CS3D-Renderer/releases) for a prebuilt plugin or [build it from source](#build-from-source). The plugin and game must use the same CPU architecture.
2. In the game, choose **Options → Rendering → Open Renderers Folder**. Copy the plugin library into that folder and restart the game.
3. Select **CS3D Renderer** in the menu above, then rotate or pan the main view. Choose the built-in renderer again to switch back.

## Performance

CS3D Renderer adds depth during camera motion rather than replacing every frame with a 3D render. When the camera settles, the game draws the view as usual. For moving views, the plugin measures its CPU and GPU renderers and uses the faster one. If a leaned frame, the game’s painting included, would drop below 60 frames a second, it turns off the panning effect at that zoom and viewport size while keeping rotation transitions available.

What CS3D costs depends on **Lean with panning**. Turned off, the camera is still while it pans, so the game draws every frame itself, just as built in. Turned on (the default), CS3D paints and draws the whole view every panning frame, while the game pans by shifting the pixels it already drew and drawing only the strip that comes into view. On an Apple M4 Pro, CS3D drew every leaning frame in both games, choosing its GPU renderer in each.

| Game | Camera | Built-in mean / p95 | CS3D mean / p95 |
| --- | --- | ---: | ---: |
| OpenLoco (2048 × 1152) | Still | 0.05 / 0.22 ms | 0.05 / 0.24 ms |
| OpenLoco (2048 × 1152) | Panning, Lean with panning off | 0.13 / 0.33 ms | 0.13 / 0.33 ms |
| OpenLoco (2048 × 1152) | Panning, Lean with panning on | — | 4.33 / 6.04 ms |
| OpenRCT2 (2560 × 1285) | Still | 3.79 / 4.25 ms | 3.98 / 4.80 ms |
| OpenRCT2 (2560 × 1285) | Panning, Lean with panning off | 4.91 / 5.53 ms | 4.80 / 5.35 ms |
| OpenRCT2 (2560 × 1285) | Panning, Lean with panning on | — | 9.37 / 10.25 ms |

Drawing the whole 2560 × 1440 viewport every frame (`scripts/bench --whole-viewport`, the world still), as the game must when it can't reuse pixels, OpenLoco takes 6.31 / 6.67 ms (mean / p95) built in against CS3D’s 7.47 / 8.90 ms leaning, and OpenRCT2 1.58 / 2.01 ms against 6.04 / 7.94 ms.

**Method:** `scripts/bench`: release builds on macOS 27.3, with the simulation running at normal speed, zoom level 0, and a scripted horizontal pan, in windows as large as the display allowed. Still views redraw only what moved, so most still frames in OpenLoco take almost no time; the mean counts the frames that redraw. Within each game, both renderers used the same save and camera path, and each case pooled three runs, interleaved with the other cases. The times are of the game drawing its windows each frame (OpenLoco 360 frames per run after 180 warm-up frames, including the plugin’s per-frame update; OpenRCT2 150 after 100, excluding it), not whole-game frame times: they exclude simulation and display presentation. The games run in the background and don’t take focus.

Panning leans only where a leaned frame, the game’s painting and CS3D’s drawing together, keeps 60 frames a second. Zoomed far out the game’s painting alone takes longer (in OpenLoco at 2560 × 1415, 22 ms at zoom level 2 and 33 ms at zoom level 3), so there the view pans in 2D rather than stutter; rotations still swing.

## Build from source

Install the stable Rust toolchain, then run:

```sh
cargo build --release --locked
```

Cargo writes the plugin to its `release` output directory (`target/release` by default): `libcs3d_renderer.dylib` on macOS, `libcs3d_renderer.so` on Linux, or `cs3d_renderer.dll` on Windows.

If you already have a sibling checkout of either game configured for a Ninja build, `scripts/install openloco` or `scripts/install openrct2` builds and installs the plugin, builds the game, and launches it. Remove any old plugin library as in step 2 above before running the script. Add `--no-run` to build without launching.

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
