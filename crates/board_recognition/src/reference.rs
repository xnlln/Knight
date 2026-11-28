//! Compile artwork references into the existing small CPU template classifier.
use super::*;

impl Recognizer {
    /// Standard/Wikipedia piece shapes, compiled from independent artwork,
    /// not from the user's test photograph or its piece placement.
    pub fn builtin_standard() -> Result<Self, Error> {
        let mut bank: Self = serde_json::from_str(include_str!(
            "../../../resources/recognition/wikipedia.json"
        ))
        .map_err(|e| Error(e.to_string()))?;
        bank.refresh_separation();
        Ok(bank)
    }
    pub fn from_piece_images(images: &[(char, RgbaImage)]) -> Result<Self, Error> {
        for label in "KQRBNPkqrbnp".chars() {
            if images.iter().filter(|(c, _)| *c == label).count() != 1 {
                return Err(Error(format!(
                    "Exactly one reference image is required for {label}"
                )));
            }
        }
        if images.len() != 12
            || images.iter().any(|(_, im)| {
                im.width() < 32 || im.height() < 32 || im.width() > 512 || im.height() > 512
            })
        {
            return Err(Error("Invalid reference set".into()));
        }
        let pos = Chess::default();
        let mut bank = Self::default();
        for size in [80, 81] {
            for (light, dark) in [
                ([240, 217, 181, 255], [181, 136, 99, 255]),
                ([249, 230, 143, 255], [214, 195, 104, 255]),
            ] {
                let mut board = RgbaImage::new(size * 8, size * 8);
                for screen in 0..64 {
                    let col = screen as u32 % 8;
                    let row = screen as u32 / 8;
                    let bg = if (col + row).is_multiple_of(2) {
                        light
                    } else {
                        dark
                    };
                    let mut cell = RgbaImage::from_pixel(size, size, image::Rgba(bg));
                    if let Some(piece) = pos.board().piece_at(screen_square(screen, true)) {
                        let image = &images
                            .iter()
                            .find(|(c, _)| *c == piece.char())
                            .ok_or_else(|| Error("Missing reference".into()))?
                            .1;
                        let resized = image::imageops::resize(
                            image,
                            size,
                            size,
                            image::imageops::FilterType::Triangle,
                        );
                        image::imageops::overlay(&mut cell, &resized, 0, 0);
                    }
                    image::imageops::replace(
                        &mut board,
                        &cell,
                        i64::from(col * size),
                        i64::from(row * size),
                    );
                }
                bank.calibrate(&board, &pos, true)?;
            }
        }
        // Repeated starting pawns otherwise contribute identical templates.
        let mut distinct: Vec<Template> = Vec::new();
        for t in bank.templates.drain(..) {
            if !distinct
                .iter()
                .any(|other| other.label == t.label && other.features == t.features)
            {
                distinct.push(t);
            }
        }
        bank.templates = distinct;
        bank.bounds = None;
        bank.refresh_separation();
        Ok(bank)
    }
    /// Read a position independently of move history, fitting the selected grid
    /// each time. This result must be reviewed with explicit FEN metadata.
    pub fn read_board(&self, image: &RgbaImage, white_bottom: bool) -> Result<Prediction, Error> {
        self.predict_aligned(image, white_bottom, board_bounds(image)?)
    }

    pub fn read_best(
        &self,
        image: &RgbaImage,
        orientation: Option<bool>,
        saved: Option<&Recognizer>,
    ) -> Result<Prediction, Error> {
        let bounds = board_bounds(image)?;
        let read = |bank: &Self| {
            let mut result = bank.predict_aligned(image, orientation.unwrap_or(true), bounds)?;
            if orientation.is_none() {
                result.choose_orientation();
            }
            Ok::<_, Error>(result)
        };
        let standard = read(self)?;
        if let Some(saved) = saved.filter(|bank| bank.trained()) {
            let mut calibrated = read(saved)?;
            // A calibration can belong to a completely different theme.
            // Prefer it only if the pieces fit and the position is plausible.
            if calibrated.legal_placement()
                && (calibrated.mean_distance() + 0.003 < standard.mean_distance()
                    || !standard.legal_placement()
                        && calibrated.mean_distance() <= standard.mean_distance() + 0.012)
            {
                calibrated.from_calibration = true;
                return Ok(calibrated);
            }
        }
        Ok(standard)
    }
}

impl Prediction {
    fn legal_placement(&self) -> bool {
        let placement = self.placement();
        ["w", "b"]
            .into_iter()
            .any(|side| analyzer_chess::parse_fen(&format!("{placement} {side} - - 0 1")).is_ok())
    }

    fn choose_orientation(&mut self) {
        let upright_legal = self.legal_placement();
        // When both orientations are legal, prefer the one with armies
        // nearer their own back ranks. The review always offers a flip.
        let home_score: i32 = self
            .squares
            .iter()
            .enumerate()
            .filter_map(|(i, piece)| {
                let rank = (i / 8) as i32;
                piece.map(|c| {
                    if c.is_ascii_uppercase() {
                        7 - 2 * rank
                    } else {
                        2 * rank - 7
                    }
                })
            })
            .sum();
        self.squares.reverse();
        let flipped_legal = self.legal_placement();
        if (upright_legal && !flipped_legal) || (upright_legal == flipped_legal && home_score >= 0)
        {
            self.squares.reverse();
        } else {
            self.square_confidence.reverse();
            self.costs.reverse();
            self.white_bottom = !self.white_bottom;
        }
    }
}
