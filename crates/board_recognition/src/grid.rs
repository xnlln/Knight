use image::RgbaImage;

/// Fit the seven internal grid boundaries within a small selection margin.
/// This corrects loose rectangular crops; it is not a general board detector.
pub(crate) fn bounds(image: &RgbaImage) -> [f32; 4] {
    fn axis(image: &RgbaImage, horizontal: bool) -> (u32, u32) {
        let (w, h) = image.dimensions();
        let (n, across) = if horizontal { (w, h) } else { (h, w) };
        let mut edges = vec![0.0; n as usize];
        let scan = (across / 8..across * 7 / 8).step_by(3);
        let keep = (scan.len() * 4 / 5).max(1);
        let stride = w as usize * 4;
        let (along, cross) = if horizontal { (4, stride) } else { (stride, 4) };
        let pixels = image.as_raw();
        for (p, edge) in edges.iter_mut().enumerate().skip(1) {
            // Count the possible RGB differences instead of sorting each line.
            let mut counts = [0u16; 766];
            for q in scan.clone() {
                let start = (p - 1) * along + q as usize * cross;
                let next = start + along;
                let difference = (0..3)
                    .map(|c| usize::from(pixels[start + c].abs_diff(pixels[next + c])))
                    .sum::<usize>();
                counts[difference] += 1;
            }
            let mut remaining = keep;
            let mut total = 0usize;
            for (difference, count) in counts.into_iter().enumerate() {
                let take = remaining.min(usize::from(count));
                total += take * difference;
                remaining -= take;
                if remaining == 0 {
                    break;
                }
            }
            *edge = total as f32 / (3 * keep) as f32;
        }
        let score = |lo: u32, hi: u32| {
            let mut sum = 0.0;
            for k in 1..8 {
                let p = (lo as f32 + (hi - lo) as f32 * k as f32 / 8.0).round() as usize;
                sum += edges[p.min(edges.len() - 1)];
            }
            sum / 7.0
        };
        let base = score(0, n);
        let mut best = (base, 0, n);
        let margin = (n / 20).min(40);
        for lo in 0..=margin {
            for hi in n - margin..=n {
                let s = score(lo, hi);
                if s > best.0 {
                    best = (s, lo, hi);
                }
            }
        }
        if best.0 > 18.0 && best.0 > base * 1.10 {
            (best.1, best.2 - best.1)
        } else {
            (0, n)
        }
    }
    let (x, w) = axis(image, true);
    let (y, h) = axis(image, false);
    [
        x as f32 / image.width() as f32,
        y as f32 / image.height() as f32,
        w as f32 / image.width() as f32,
        h as f32 / image.height() as f32,
    ]
}
