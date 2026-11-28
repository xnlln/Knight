//! Visible local source board for testing capture-to-analysis without touching a user's game.
#![cfg_attr(windows, windows_subsystem = "windows")]
use analyzer_chess::{Game, Position};
use eframe::egui;
#[derive(Default)]
struct Source {
    game: Game,
    picture: Option<egui::TextureHandle>,
}

fn picture_frame(ctx: &egui::Context, bishop_moved: bool) -> egui::TextureHandle {
    let mut board = image::load_from_memory(include_bytes!(
        "../../board_recognition/tests/fixtures/ongoing-standard.jpg"
    ))
    .expect("board fixture")
    .to_rgba8();
    if bishop_moved {
        let bishop = image::imageops::crop_imm(&board, 412, 567, 81, 81).to_image();
        let empty = image::imageops::crop_imm(&board, 169, 324, 81, 81).to_image();
        image::imageops::replace(&mut board, &empty, 412, 567);
        image::imageops::replace(&mut board, &bishop, 331, 486);
    }
    let squares = image::imageops::crop_imm(&board, 7, 0, 648, 648).to_image();
    ctx.load_texture(
        "live-picture-fixture",
        egui::ColorImage::from_rgba_unmultiplied([648, 648], squares.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}
impl eframe::App for Source {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Local capture test board");
            ui.label("This window only changes its own test position.");
            ui.horizontal(|ui| {
                if ui.button("1. e4 e5").clicked() {
                    self.game = Game::default();
                    let _ = self.game.play_uci("e2e4");
                    let _ = self.game.play_uci("e7e5");
                }
                if ui.button("2. Nf3").clicked() {
                    let _ = self.game.play_uci("g1f3");
                }
                if ui.button("Reset").clicked() {
                    self.game = Game::default();
                    self.picture = None;
                }
                if ui.button("Picture").clicked() {
                    self.picture = Some(picture_frame(ui.ctx(), false));
                }
                if self.picture.is_some() && ui.button("Be2").clicked() {
                    self.picture = Some(picture_frame(ui.ctx(), true));
                }
            });
            if let Some(picture) = &self.picture {
                ui.add(egui::Image::new(picture).fit_to_exact_size(egui::vec2(480.0, 480.0)));
                return;
            }
            let (rect, _) = ui.allocate_exact_size(egui::vec2(480.0, 480.0), egui::Sense::hover());
            for row in 0..8 {
                for col in 0..8 {
                    let sq = analyzer_recognition::screen_square(row * 8 + col, true);
                    let cell = egui::Rect::from_min_size(
                        rect.min + egui::vec2(col as f32 * 60.0, row as f32 * 60.0),
                        egui::vec2(60.0, 60.0),
                    );
                    ui.painter().rect_filled(
                        cell,
                        0.0,
                        if (row + col) % 2 == 0 {
                            egui::Color32::from_rgb(201, 207, 198)
                        } else {
                            egui::Color32::from_rgb(88, 121, 113)
                        },
                    );
                    if let Some(piece) = self.game.position.board().piece_at(sq) {
                        analyzer_ui::draw_piece(ui.painter(), cell, piece);
                    }
                }
            }
            ui.label(analyzer_chess::fen(&self.game.position));
        });
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "Knight capture test source",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([510.0, 620.0])
                .with_position([1300.0, 60.0])
                .with_always_on_top(),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        Box::new(|_| Ok(Box::<Source>::default())),
    )
}
