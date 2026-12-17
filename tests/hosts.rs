//! Builds C hosts playing each game's side of its renderer plugin API (`vendor/openloco`, `vendor/openrct2`) with the
//! system compiler, and runs them on the built library: the headers compile as C and C++, and the plugin draws and
//! turns through them.
#![cfg(unix)]

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::PathBuf;
use std::process::Command;

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// `cargo test` builds the cdylib into the same `deps` folder as this test binary
fn library() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.parent()
        .unwrap()
        .join(format!("{DLL_PREFIX}cs3d_renderer{DLL_SUFFIX}"))
}

fn compile(game: &str, compiler: &str, args: &[&str], output: &std::path::Path) {
    let status = Command::new(compiler)
        .args(args)
        .args(["-Wall", "-Wextra", "-Werror", "-I"])
        .arg(manifest().join("vendor").join(game))
        .arg(manifest().join(format!("tests/{game}_host.c")))
        .arg("-o")
        .arg(output)
        .status()
        .expect("a C compiler (cc / c++) on PATH");
    assert!(status.success(), "{compiler} failed");
}

// Builds a game's host as C and C++ and runs the C one on the library: its output lines
fn run_host(game: &str) -> Vec<String> {
    let library = library();
    assert!(library.exists(), "{} not built", library.display());
    let dir = std::env::temp_dir().join(format!("cs3d_renderer-{game}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = dir.join(format!("{game}_host"));
    compile(game, "cc", &["-std=c11"], &host);
    compile(
        game,
        "c++",
        &["-x", "c++", "-std=c++17"],
        &dir.join(format!("{game}_host_cpp")),
    );

    let output = Command::new(&host).arg(&library).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout.lines().map(str::to_owned).collect()
}

#[test]
fn openrct2_host_draws_and_turns() {
    assert_eq!(
        run_host("openrct2"),
        [
            "cs3d.renderer|CS3D Renderer",
            // 64-bit images with their colours, a mask with the image through it, and text that changes between
            // frames, drawn again each frame without being asked for again
            "draw|4|1288|3488|9996",
            "draw|4|1288|3488|9997",
            "option|lean|Lean with panning|2|1",
            "lean|0|0|0",
            "lean|1|1|0",
            "bad|0|an empty viewport",
            "camera|1|1|0|1|-1",
        ]
    );
}

#[test]
fn openloco_host_draws_and_turns() {
    assert_eq!(
        run_host("openloco"),
        [
            "cs3d.renderer|CS3D Renderer",
            // As far as a leaning eye can reveal across 100 pixels, and 8 to spare
            "overscan|14|12",
            // The game draws each sprite once: the image without pixels is asked for once too
            "draw|2|1299|3499|9999",
            "draw|2|1299|3499|9999",
            // The image without pixels at that zoom is asked for once too
            "zoomed|2|5999|9999|9999",
            "option|lean|Lean with panning|2|1",
            "lean|0|0|0",
            "lean|1|1|0",
            "bad|0|an empty viewport",
            // Held back, then the cut a moment later; a rotation still swinging in is made at once
            "camera|1|1|0|1|-1",
        ]
    );
}
