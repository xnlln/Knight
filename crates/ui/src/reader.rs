//! Read and review a position without needing its move history.
use crate::{AnalyzerApp, draw_piece};
use analyzer_chess::{Chess, Game, Piece, parse_fen};
use analyzer_recognition::{Recognizer, Worker, encode_placement, screen_square};
use egui::{Color32, RichText};
use image::RgbaImage;
use std::{path::Path, sync::Arc};

pub(crate) struct PositionReader {
    worker: Worker,
    pub pending: bool,
    pub open: bool,
    pub path: String,
    image: Option<Arc<RgbaImage>>,
    squares: [Option<char>; 64],
    confidence: [f32; 64],
    castling_known: bool,
    rights: [bool; 4],
    ep: String,
    editing: bool,
    brush: Option<char>,
    previous_recognition: bool,
    white_bottom: bool,
    calibration: Option<Recognizer>,
}

impl Default for PositionReader {
    fn default() -> Self {
        Self {
            worker: Worker::new(Recognizer::builtin_standard().unwrap_or_default()),
            pending: false,
            open: false,
            path: String::new(),
            image: None,
            squares: [None; 64],
            confidence: [0.0; 64],
            castling_known: false,
            rights: [false; 4],
            ep: String::new(),
            editing: false,
            brush: Some('P'),
            previous_recognition: false,
            white_bottom: true,
            calibration: None,
        }
    }
}

impl PositionReader {
    fn position(&self, side: char) -> Result<Chess, analyzer_chess::Error> {
        let mut rights: String = "KQkq"
            .chars()
            .zip(self.rights)
            .filter_map(|(label, enabled)| (self.castling_known && enabled).then_some(label))
            .collect();
        if rights.is_empty() {
            rights.push('-');
        }
        let ep = self.ep.trim();
        let ep = if ep.is_empty() { "-" } else { ep };
        parse_fen(&format!(
            "{} {side} {rights} {ep} 0 1",
            encode_placement(&self.squares)
        ))
    }

    fn flip(&mut self) {
        self.squares.reverse();
        self.confidence.reverse();
        self.white_bottom = !self.white_bottom;
        self.castling_known = false;
        self.rights = [false; 4];
        self.ep.clear();
    }

    fn review_board(&mut self, ui: &mut egui::Ui, size: f32) {
        let unit = size / 8.0;
        let sense = if self.editing {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
        for screen in 0..64 {
            let sq = screen_square(screen, self.white_bottom).to_usize();
            let cell = egui::Rect::from_min_size(
                rect.min + egui::vec2((screen % 8) as f32 * unit, (screen / 8) as f32 * unit),
                egui::vec2(unit, unit),
            );
            let background = if (screen / 8 + screen % 8) % 2 == 0 {
                Color32::from_rgb(238, 216, 179)
            } else {
                Color32::from_rgb(179, 137, 103)
            };
            ui.painter().rect_filled(cell, 0.0, background);
            if let Some(piece) = self.squares[sq].and_then(Piece::from_char) {
                draw_piece(ui.painter(), cell, piece);
            }
            if self.confidence[sq] < 0.55 {
                ui.painter().rect_stroke(
                    cell.shrink(1.0),
                    0.0,
                    egui::Stroke::new(1.5, Color32::from_rgb(255, 191, 75)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if response.clicked()
            && let Some(point) = response.interact_pointer_pos()
        {
            let col = ((point.x - rect.left()) / unit).floor().clamp(0.0, 7.0) as usize;
            let row = ((point.y - rect.top()) / unit).floor().clamp(0.0, 7.0) as usize;
            let square = screen_square(row * 8 + col, self.white_bottom).to_usize();
            self.squares[square] = self.brush;
            self.confidence[square] = 1.0;
        }
    }
}

impl AnalyzerApp {
    pub(crate) fn read_current_board(&mut self) {
        if self.guest() || self.reader.pending || self.reader.open {
            return;
        }
        let Some(image) = self.last_image.clone() else {
            return;
        };
        self.capture_read_after = None;
        let r = &mut self.reader;
        r.previous_recognition = self.recognition_enabled;
        r.calibration = if self.recognition_enabled {
            self.recognizer.bank.lock().ok().map(|bank| bank.clone())
        } else {
            Recognizer::load(&analyzer_storage::data_dir().join("recognition.json")).ok()
        };
        self.recognition_enabled = false;
        r.image = Some(image.clone());
        r.castling_known = false;
        r.rights = [false; 4];
        r.ep.clear();
        r.editing = false;
        r.pending = true;
        r.worker
            .submit_board_read(image, None, r.calibration.clone());
        self.recognition_status = "Reading the board…".into();
    }

    pub(crate) fn load_board_image(&mut self, path: &Path, ctx: &egui::Context) {
        if self.guest() || self.reader.pending || self.reader.open || self.selector.is_some() {
            return;
        }
        let result = (|| -> Result<RgbaImage, String> {
            let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
            if bytes > 32 * 1024 * 1024 {
                return Err("Image file exceeds 32 MiB".into());
            }
            let (w, h) = image::ImageReader::open(path)
                .map_err(|e| e.to_string())?
                .with_guessed_format()
                .map_err(|e| e.to_string())?
                .into_dimensions()
                .map_err(|e| e.to_string())?;
            if !(128..=8192).contains(&w) || !(128..=8192).contains(&h) {
                return Err("Board image must be 128–8192 pixels on each side".into());
            }
            image::open(path)
                .map(|im| im.to_rgba8())
                .map_err(|e| format!("Cannot decode JPG/PNG image: {e}"))
        })();
        match result {
            Ok(image) => {
                self.stop_capture();
                let image = Arc::new(image);
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                );
                self.preview = Some(ctx.load_texture(
                    "loaded-board-image",
                    color,
                    egui::TextureOptions::LINEAR,
                ));
                self.last_image = Some(image);
                self.capture_status = format!(
                    "Still image · {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                self.reader.path = path.to_string_lossy().into();
                self.read_current_board();
            }
            Err(e) => self.notice = e,
        }
    }

    fn end_board_read(&mut self) {
        self.reader.open = false;
        self.reader.pending = false;
        self.reader.image = None;
        self.reader.calibration = None;
        self.stable_count = 0;
        self.stable_placement.clear();
        self.last_hash = 0;
    }

    fn accept_board_read(&mut self, position: Chess) -> bool {
        if self.guest() {
            self.end_board_read();
            return false;
        }
        let live = self.capture.is_some();
        if live {
            let Some(image) = &self.reader.image else {
                return false;
            };
            let mut bank = self
                .reader
                .calibration
                .clone()
                .unwrap_or_else(|| Recognizer::builtin_standard().unwrap_or_default());
            if let Err(e) = bank.calibrate(image, &position, self.reader.white_bottom) {
                self.notice = e.to_string();
                return false;
            }
            self.use_recognizer(bank);
        }
        self.game = if live && !self.reader.castling_known {
            Game::from_observed_position(position)
        } else {
            Game::from_position(position)
        };
        self.orientation = if self.reader.white_bottom { 1 } else { 2 };
        self.flipped = !self.reader.white_bottom;
        self.recognition_enabled = live;
        self.tracking_lost = false;
        self.recognition_status = if live {
            "Board linked. Following moves.".into()
        } else {
            "Picture imported.".into()
        };
        self.changed("Read board");
        self.end_board_read();
        true
    }

    pub(crate) fn reader_window(&mut self, ctx: &egui::Context) {
        if self.reader.pending
            && let Some(result) = self.reader.worker.take()
        {
            self.reader.pending = false;
            match result {
                Ok(p) => {
                    self.reader.squares = p.squares;
                    self.reader.confidence = p.square_confidence;
                    self.reader.white_bottom = p.white_bottom;
                    if !p.from_calibration {
                        self.reader.calibration = None;
                    }
                    if self.capture.is_some()
                        && p.is_starting_board()
                        && !self.reader.previous_recognition
                        && self.accept_board_read(Chess::default())
                    {
                        return;
                    }
                    self.reader.open = true;
                }
                Err(e) => {
                    self.end_board_read();
                    self.tracking_lost = true;
                    self.recognition_status = e.to_string();
                }
            }
        }
        if self.reader.pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            return;
        }
        if !self.reader.open {
            return;
        }
        let mut accepted = None;
        let mut cancel = false;
        let dialog = egui::Id::unique("review_recognized_position");
        let width = (ctx.content_rect().width() - 60.0).clamp(320.0, 580.0);
        let height = (ctx.content_rect().height() - 70.0).min(650.0);
        let response = egui::Modal::new(dialog)
            .area(egui::Modal::default_area(dialog).default_size(egui::vec2(width, height)))
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    ui.heading("Check the board and choose whose turn it is");
                    let size = ((ui.available_width() - 28.0) * 0.5).min(270.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            let bottom = if self.reader.white_bottom { "White" } else { "Black" };
                            ui.label(format!("Detected board · {bottom} at bottom"));
                            self.reader.review_board(ui, size);
                        });
                        ui.vertical(|ui| {
                            ui.label("Captured board");
                            if let Some(preview) = &self.preview {
                                ui.add(egui::Image::new(preview).fit_to_exact_size(egui::vec2(size, size)));
                            }
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.toggle_value(&mut self.reader.editing, "Correct pieces");
                        if ui.button("Flip orientation").clicked() {
                            self.reader.flip();
                        }
                    });
                    if self.reader.editing {
                        ui.label("Choose a piece, then click its square. Uppercase is White.");
                        ui.horizontal_wrapped(|ui| {
                            for label in "KQRBNPkqrbnp".chars() {
                                ui.selectable_value(&mut self.reader.brush, Some(label), label.to_string());
                            }
                            ui.selectable_value(&mut self.reader.brush, None, "Erase");
                        });
                    }
                    let white = self.reader.position('w');
                    let black = self.reader.position('b');
                    if white.is_err() && black.is_err() {
                        ui.colored_label(Color32::LIGHT_RED, "The detected pieces don't form a legal position. Correct the board or select it again.");
                    } else if self.reader.confidence.iter().any(|&score| score < 0.55) {
                        ui.label("Check the highlighted squares before picking the turn.");
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(white.is_ok(), egui::Button::new(RichText::new("White to move").strong())).clicked() {
                            accepted = white.ok();
                        }
                        if ui.add_enabled(black.is_ok(), egui::Button::new(RichText::new("Black to move").strong())).clicked() {
                            accepted = black.ok();
                        }
                        cancel = ui.button("Cancel").clicked();
                    });
                    egui::CollapsingHeader::new("Castling and en passant").show(ui, |ui| {
                        ui.checkbox(&mut self.reader.castling_known, "I know the castling rights")
                            .on_hover_text("Leave this off to recognize a castle when it happens on the captured board.");
                        ui.add_enabled_ui(self.reader.castling_known, |ui| {
                            ui.label("Select the rights still available in this game.");
                            ui.horizontal_wrapped(|ui| {
                                for (right, label) in self.reader.rights.iter_mut().zip(["White kingside", "White queenside", "Black kingside", "Black queenside"]) {
                                    ui.checkbox(right, label);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label("En passant target");
                            ui.text_edit_singleline(&mut self.reader.ep);
                        });
                    });
                });
            });
        if let Some(position) = accepted {
            self.accept_board_read(position);
        } else if cancel || response.should_close() {
            self.recognition_enabled = self.reader.previous_recognition && self.capture.is_some();
            self.tracking_lost = self.capture.is_some();
            self.recognition_status = if self.capture.is_some() {
                "Choose Scan again when the board is ready.".into()
            } else {
                String::new()
            };
            self.end_board_read();
        }
    }
}
