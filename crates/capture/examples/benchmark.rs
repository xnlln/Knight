use analyzer_capture::{Capture, Region, monitors};
use std::time::{Duration, Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let m = monitors()?.remove(0);
    let capture = Capture::start(
        Region {
            x: m.region.x + 10,
            y: m.region.y + 10,
            width: 480,
            height: 480,
        },
        8,
    )?;
    let started = Instant::now();
    let mut samples = Vec::new();
    let mut times = Vec::new();
    while samples.len() < 32 {
        if let Some(f) = capture.take_frame() {
            samples.push(f.copy_ms);
            times.push(f.captured);
        }
        if capture.finished() || started.elapsed() > Duration::from_secs(12) {
            return Err(format!("Capture benchmark failed: {}", capture.status()).into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let fps = 31.0 / times[31].duration_since(times[0]).as_secs_f64();
    samples.sort_by(f32::total_cmp);
    println!(
        "480x480 RGBA, 32 samples, target 8 FPS: observed {:.2} FPS; readback+conversion p50 {:.3} ms, p95 {:.3} ms",
        fps, samples[16], samples[30]
    );
    Ok(())
}
