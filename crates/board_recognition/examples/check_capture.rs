//! Offline regression probe for the user's supplied board screenshot, not screen automation.
use analyzer_chess::{Game, fen};
use analyzer_recognition::Recognizer;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("Provide the supplied screenshot path")?;
    let shot = image::open(path)?.to_rgba8();
    let board = image::imageops::crop_imm(&shot, 1059, 146, 547, 548).to_image();
    let mut game = Game::default();
    game.play_uci("e2e4")?;
    game.play_uci("e7e5")?;
    let mut bank = Recognizer::default();
    bank.calibrate(&board, &game.position, true)?;
    let prediction = bank.predict(&board, true)?;
    println!(
        "Captured e4/e5 board: {:.1}% confidence; FEN {} w KQkq - 0 2",
        prediction.confidence * 100.0,
        prediction.placement()
    );
    assert!(prediction.confidence > 0.92);
    assert_eq!(prediction.continuation(&Game::default().position)?.len(), 2);
    let mut start = board.clone();
    let cell = |column: u32, row: u32| {
        image::imageops::crop_imm(&board, column * 547 / 8, row * 548 / 8, 547 / 8, 548 / 8)
            .to_image()
    };
    let white_pawn = cell(4, 4);
    let black_pawn = cell(4, 3);
    let white_empty = cell(4, 6);
    let black_empty = cell(4, 1);
    for (tile, col, row) in [
        (&white_pawn, 4, 6),
        (&white_empty, 4, 4),
        (&black_pawn, 4, 1),
        (&black_empty, 4, 3),
    ] {
        image::imageops::replace(
            &mut start,
            tile,
            i64::from(col * 547 / 8),
            i64::from(row * 548 / 8),
        );
    }
    let predicted = bank.predict(&start, true)?;
    println!(
        "Reconstructed start: {:.1}% confidence; {}",
        predicted.confidence * 100.0,
        predicted.placement()
    );
    assert_eq!(
        predicted.placement(),
        analyzer_chess::placement(&Game::default().position)
    );
    let padded = image::imageops::crop_imm(&shot, 1054, 140, 555, 557).to_image();
    let padded_prediction = bank.predict(&padded, true)?;
    println!(
        "User's padded ROI: {:.1}% confidence; {}",
        padded_prediction.confidence * 100.0,
        padded_prediction.placement()
    );
    let mut linked = Recognizer::default();
    linked.calibrate(&padded, &game.position, true)?;
    println!(
        "Padded calibration grid: {}",
        serde_json::to_value(&linked)?["bounds"]
    );
    let mut padded_start = padded.clone();
    image::imageops::replace(&mut padded_start, &start, 5, 6);
    let linked_prediction = linked.predict(&padded_start, true)?;
    println!(
        "Linked padded start: {:.1}% confidence; {}",
        linked_prediction.confidence * 100.0,
        linked_prediction.placement()
    );
    assert_eq!(
        linked_prediction.placement(),
        analyzer_chess::placement(&Game::default().position)
    );
    let knight = cell(6, 7);
    let empty_dark = cell(4, 5);
    let mut knight_frame = board.clone();
    image::imageops::replace(
        &mut knight_frame,
        &empty_dark,
        i64::from(6 * 547 / 8),
        i64::from(7 * 548 / 8),
    );
    let bg = knight.get_pixel(3, knight.height() / 2);
    for y in 0..knight.height() {
        for x in 0..knight.width() {
            let pixel = knight.get_pixel(x, y);
            let contrast = (0..3).map(|c| pixel[c].abs_diff(bg[c])).max().unwrap_or(0);
            if contrast > 40 && y < knight.height() * 9 / 10 {
                knight_frame.put_pixel(5 * 547 / 8 + x, 5 * 548 / 8 + y, *pixel);
            }
        }
    }
    let knight_prediction = bank.predict(&knight_frame, true)?;
    println!(
        "Knight g1-f3 transfer: {:.1}% confidence; {}",
        knight_prediction.confidence * 100.0,
        knight_prediction.placement()
    );
    let mut knight_game = game.clone();
    knight_game.play_uci("g1f3")?;
    assert_eq!(
        knight_prediction.placement(),
        analyzer_chess::placement(&knight_game.position)
    );
    assert!(knight_prediction.confidence >= 0.92);
    println!("Legal two-move replay: {}", fen(&game.position));
    if let Some(output) = std::env::args().nth(2) {
        linked.save(std::path::Path::new(&output))?;
        println!("Saved calibrated profile to {output}");
    }
    Ok(())
}
