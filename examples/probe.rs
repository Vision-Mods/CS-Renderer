//! Opens the GPU and clears a 1080p frame: `cargo run --release --example probe`
use cs3d_renderer::gpu::Gpu;
use std::time::Instant;

fn main() {
    let start = Instant::now();
    let gpu = match Gpu::new() {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let adapter = gpu.adapter();
    println!(
        "{} on {}, opened in {:?}",
        adapter.name,
        adapter.backend,
        start.elapsed()
    );
    if !adapter.driver.is_empty() {
        println!("driver: {}", adapter.driver);
    }
    for _ in 0..3 {
        let start = Instant::now();
        let frame = gpu.clear_frame(1920, 1080, 0x2A).expect("clear");
        assert!(frame.iter().all(|&i| i == 0x2A));
        println!("1080p clear and readback: {:?}", start.elapsed());
    }
}
