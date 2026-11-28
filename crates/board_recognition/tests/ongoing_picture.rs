//! Held-out real JPG regression. References come from independent piece artwork;
//! no template is calibrated from this photo before its assertions.
use analyzer_chess::{Chess, parse_fen};
use analyzer_recognition::{Recognizer, Worker};
const PLACEMENT: &str = "r2qkbnr/pp1b1ppp/4p3/3pP3/P7/1P2P3/2P3PP/RN2KBNR";
fn picture() -> image::RgbaImage {
    image::load_from_memory(include_bytes!("fixtures/ongoing-standard.jpg"))
        .unwrap()
        .to_rgba8()
}
#[test]
fn reads_all_64_squares_of_the_supplied_ongoing_game() {
    let bank = Recognizer::builtin_standard().unwrap();
    let p = bank.read_board(&picture(), true).unwrap();
    assert_eq!(p.placement(), PLACEMENT);
    assert_eq!(p.squares.iter().flatten().count(), 27);
    assert!(parse_fen(&format!("{PLACEMENT} w - - 0 1")).is_ok());
    assert!(
        p.track(&Chess::default()).is_err(),
        "This position cannot be imported through a two-ply tracker"
    );
}
#[test]
fn reads_the_same_picture_when_board_is_flipped() {
    // A chess UI flips square order while keeping the artwork upright.
    let source = picture();
    let mut flipped = image::RgbaImage::new(648, 648);
    for screen in 0..64u32 {
        let tile =
            image::imageops::crop_imm(&source, 7 + (screen % 8) * 81, (screen / 8) * 81, 81, 81)
                .to_image();
        image::imageops::replace(
            &mut flipped,
            &tile,
            i64::from((7 - screen % 8) * 81),
            i64::from((7 - screen / 8) * 81),
        );
    }
    let bank = Recognizer::builtin_standard().unwrap();
    let predicted = bank.read_best(&flipped, None, None).unwrap();
    assert_eq!(predicted.placement(), PLACEMENT);
    assert!(!predicted.white_bottom);
}
#[test]
fn reads_board_with_an_uneven_screen_capture_margin() {
    let source = picture();
    let mut padded = image::RgbaImage::from_pixel(704, 656, image::Rgba([26, 35, 48, 255]));
    image::imageops::replace(&mut padded, &source, 17, 3);
    let model = Recognizer::builtin_standard().unwrap();
    let predicted = model.read_best(&padded, None, None).unwrap();
    assert_eq!(predicted.placement(), PLACEMENT);
    assert!(!predicted.is_starting_board());
    let position = parse_fen(&format!("{PLACEMENT} w - - 0 1")).unwrap();
    let mut calibrated = model.clone();
    calibrated.calibrate(&padded, &position, true).unwrap();
    assert_eq!(
        calibrated.predict(&padded, true).unwrap().placement(),
        PLACEMENT
    );
}

#[test]
fn uses_a_matching_saved_calibration() {
    let image = picture();
    let position = parse_fen(&format!("{PLACEMENT} w - - 0 1")).unwrap();
    let mut saved = Recognizer::default();
    saved.calibrate(&image, &position, true).unwrap();
    let model = Recognizer::builtin_standard().unwrap();
    let predicted = model.read_best(&image, None, Some(&saved)).unwrap();
    assert!(predicted.from_calibration);
    assert_eq!(predicted.placement(), PLACEMENT);
}
#[test]
fn worker_reads_an_arbitrary_position_without_history() {
    let worker = Worker::new(Recognizer::builtin_standard().unwrap());
    worker.submit_read(std::sync::Arc::new(picture()), true);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(p) = worker.take() {
            assert_eq!(p.unwrap().placement(), PLACEMENT);
            break;
        }
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
#[test]
fn jpeg_resize_keeps_the_position() {
    let bank = Recognizer::builtin_standard().unwrap();
    let source = picture();
    let height = 600 * source.height() / source.width();
    let image =
        image::imageops::resize(&source, 600, height, image::imageops::FilterType::Triangle);
    assert_eq!(
        bank.read_board(&image, true).unwrap().placement(),
        PLACEMENT
    );
}
#[test]
fn follows_a_legal_move_after_importing_the_picture() {
    let source = picture();
    let pos = parse_fen(&format!("{PLACEMENT} w - - 0 1")).unwrap();
    let mut bank = Recognizer::builtin_standard().unwrap();
    bank.calibrate(&source, &pos, true).unwrap();
    let mut moved = source.clone();
    let bishop = image::imageops::crop_imm(&source, 412, 567, 81, 81).to_image();
    let empty = image::imageops::crop_imm(&source, 169, 324, 81, 81).to_image();
    image::imageops::replace(&mut moved, &empty, 412, 567);
    image::imageops::replace(&mut moved, &bishop, 331, 486);
    let tracked = bank.predict(&moved, true).unwrap().track(&pos).unwrap();
    assert_eq!(tracked.moves.len(), 1);
    assert_eq!(tracked.moves[0].from(), Some(analyzer_chess::Square::F1));
    assert_eq!(tracked.moves[0].to(), analyzer_chess::Square::E2);
    assert!(tracked.confidence >= 0.75, "{}", tracked.confidence);
}

#[test]
fn follows_black_castles_and_the_reply_from_an_ongoing_capture() {
    use analyzer_chess::{Game, fen, parse_move, uci};
    use image::imageops::{crop_imm, replace, rotate180};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let source = picture();
    let square =
        |file: u32, rank: u32| crop_imm(&source, 7 + file * 81, rank * 81, 81, 81).to_image();
    let empty_light = square(0, 2);
    let empty_dark = square(1, 0);
    let king = square(4, 0);
    // Use the same black rook artwork on a dark square for either side.
    let rook = square(7, 0);
    let mut before = source.clone();
    for file in [3, 5] {
        replace(&mut before, &empty_dark, 7 + file * 81, 0);
    }
    replace(&mut before, &empty_light, 7 + 6 * 81, 0);
    let pos = parse_fen("r3k2r/pp1b1ppp/4p3/3pP3/P7/1P2P3/2P3PP/RN2KBNR b - - 0 1").unwrap();

    for (white_bottom, rook_from, rook_to, king_to, rook_home, castle, san) in [
        (true, 7, 5, 6, &empty_dark, "e8g8", "O-O"),
        (false, 0, 3, 2, &empty_light, "e8c8", "O-O-O"),
    ] {
        let mut game = Game::from_observed_position(pos.clone());
        assert!(parse_move(&game.position, castle).is_err());
        let orient = |image: &image::RgbaImage| {
            if white_bottom {
                image.clone()
            } else {
                rotate180(image)
            }
        };
        let mut bank = Recognizer::builtin_standard().unwrap();
        bank.calibrate(&orient(&before), &pos, white_bottom)
            .unwrap();
        let worker = Worker::new(bank);
        let track = |frame: &image::RgbaImage, game: &Game| {
            worker.submit_tracking(
                Arc::new(orient(frame)),
                game.tracking_position().clone(),
                Some(white_bottom),
            );
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(result) = worker.take_tracking() {
                    break result.unwrap();
                }
                assert!(Instant::now() < deadline, "capture tracking timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut rook_only = before.clone();
        replace(&mut rook_only, rook_home, 7 + rook_from * 81, 0);
        replace(&mut rook_only, &rook, 7 + rook_to * 81, 0);
        assert!(track(&rook_only, &game).wait_for_castle);

        let mut after = rook_only;
        replace(&mut after, &empty_light, 7 + 4 * 81, 0);
        replace(&mut after, &king, 7 + king_to * 81, 0);
        let mut reply = after.clone();
        let bishop = square(5, 7);
        replace(&mut reply, &empty_light, 7 + 5 * 81, 7 * 81);
        replace(&mut reply, &bishop, 7 + 4 * 81, 6 * 81);

        let fast = track(&reply, &game);
        assert!(fast.confidence >= 0.92, "{castle}: {}", fast.confidence);
        assert!(fast.moves.into_iter().map(uci).eq([castle, "f1e2"]));

        for (frame, expected) in [(&after, castle), (&reply, "f1e2")] {
            let tracked = track(frame, &game);
            assert!(!tracked.wait_for_castle);
            assert!(
                tracked.confidence >= 0.92,
                "{expected}: {}",
                tracked.confidence
            );
            let [m] = tracked.moves.as_slice() else {
                panic!("{expected}: got {:?}", tracked.moves);
            };
            assert_eq!(uci(*m), expected);
            game.play_captured(*m).unwrap();
        }
        assert_eq!(game.moves[0].san, san);
        assert_eq!(game.moves[1].san, "Be2");
        assert_eq!(fen(&game.position).split_whitespace().nth(2), Some("-"));
    }
}
