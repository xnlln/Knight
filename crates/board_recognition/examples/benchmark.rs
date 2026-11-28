use analyzer_chess::parse_fen;
use analyzer_recognition::Recognizer;
use std::{hint::black_box, time::Instant};

fn median_ms(samples: usize, mut run: impl FnMut()) -> f64 {
    run();
    let mut timings: Vec<_> = (0..samples)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    timings.sort_by(f64::total_cmp);
    timings[samples / 2]
}

fn main() {
    let image = image::load_from_memory(include_bytes!("../tests/fixtures/ongoing-standard.jpg"))
        .unwrap()
        .to_rgba8();
    let position = parse_fen("r2qkbnr/pp1b1ppp/4p3/3pP3/P7/1P2P3/2P3PP/RN2KBNR w - - 0 1").unwrap();
    let standard = Recognizer::builtin_standard().unwrap();
    let mut calibrated = standard.clone();
    calibrated.calibrate(&image, &position, true).unwrap();
    let prediction = calibrated.predict(&image, true).unwrap();
    for (label, ms) in [
        (
            "Initial board scan",
            median_ms(27, || {
                black_box(standard.read_best(&image, None, None).unwrap());
            }),
        ),
        (
            "Live frame prediction",
            median_ms(55, || {
                black_box(calibrated.predict(&image, true).unwrap());
            }),
        ),
        (
            "Legal move matching",
            median_ms(101, || {
                black_box(prediction.track(&position).unwrap());
            }),
        ),
    ] {
        println!("{label}: {ms:.3} ms median");
    }
}
