use analyzer_recognition::Recognizer;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let dir = std::path::Path::new(args.get(1).ok_or("Reference PNG directory required")?);
    let mut images = Vec::new();
    for label in "KQRBNPkqrbnp".chars() {
        let name = format!(
            "{}{}.png",
            if label.is_uppercase() { 'w' } else { 'b' },
            label.to_ascii_lowercase()
        );
        images.push((label, image::open(dir.join(name))?.to_rgba8()));
    }
    let bank = Recognizer::from_piece_images(&images)?;
    if let Some(output) = args.get(2) {
        if let Some(parent) = std::path::Path::new(output).parent() {
            std::fs::create_dir_all(parent)?;
        }
        bank.save(std::path::Path::new(output))?;
    }
    if let Some(picture) = args.get(3) {
        let im = image::open(picture)?.to_rgba8();
        let p = bank.read_board(&im, true)?;
        println!(
            "{}\nminimum similarity {:.1}%",
            p.placement(),
            p.confidence * 100.0
        );
        for square in [analyzer_chess::Square::D8, analyzer_chess::Square::F1] {
            println!("{square}: {:?}", &p.alternatives(square)[..4]);
        }
    }
    Ok(())
}
