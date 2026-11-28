use crate::{AnalyzerApp, glass};
use analyzer_chess::{Game, Position, fen, parse_fen, pv_san};
use egui::{self, Color32, RichText, Ui};

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Inspector {
    #[default]
    Lines,
    Moves,
    Notation,
}

impl AnalyzerApp {
    pub(crate) fn board_surface(&mut self, ui: &mut Ui, size: f32) {
        glass::tray(ui, |ui| self.board_ui(ui, size));
        ui.add_space(2.0);
        glass::tray(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let active = self.engine_state.searching;
                let action = if active { "Stop" } else { "Analyze" };
                if ui
                    .add_enabled(!self.guest(), glass::primary(action))
                    .clicked()
                {
                    if active {
                        self.review.clear();
                        if let Err(error) = self.engine.stop() {
                            self.notice = error;
                        }
                    } else {
                        self.analyze(fen(&self.game.position));
                    }
                }
                if ui
                    .button("Flip")
                    .on_hover_text("Flip the analysis board")
                    .clicked()
                {
                    self.flipped = !self.flipped;
                }
                if ui
                    .add_enabled(
                        !self.guest() && !self.game.moves.is_empty(),
                        egui::Button::new("Undo"),
                    )
                    .clicked()
                {
                    match self.game.undo() {
                        Ok(()) => self.changed("Undo"),
                        Err(error) => self.notice = error.to_string(),
                    }
                }
                ui.menu_button("Board", |ui| {
                    ui.add_enabled_ui(!self.guest(), |ui| {
                        if ui.button("Edit position").clicked() {
                            self.open_editor();
                            ui.close();
                        }
                        if ui.button("New board").clicked() {
                            self.game = Game::default();
                            self.changed("New board");
                            ui.close();
                        }
                    });
                    if ui.button("Copy FEN").clicked() {
                        ui.ctx().copy_text(fen(&self.game.position));
                        ui.close();
                    }
                    if ui.button("Copy PGN").clicked() {
                        ui.ctx().copy_text(self.game.pgn());
                        ui.close();
                    }
                });
            });
        });
    }

    pub(crate) fn evaluation_panel(&mut self, ui: &mut Ui) {
        glass::card(ui, |ui| {
            let current = fen(&self.game.position);
            let engine_current = self.engine_state.fen == current;
            let candidate = if engine_current {
                self.engine_state
                    .candidates
                    .iter()
                    .find(|line| line.multipv == 1)
            } else {
                self.evaluations.get(&current)
            };
            let score = candidate.and_then(|line| line.score);
            ui.horizontal(|ui| {
                ui.label(
                    glass::emphasis("Evaluation")
                        .strong()
                        .size(15.0)
                        .color(glass::TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(self.game.status())
                            .size(12.0)
                            .color(glass::MUTED),
                    );
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    glass::emphasis(score.map_or("—".into(), |s| s.text()))
                        .size(40.0)
                        .strong()
                        .color(glass::TEXT),
                );
                ui.vertical(|ui| {
                    if let Some(hint) = crate::hints::best_hint(
                        &self.game.position,
                        &self.engine_state,
                        self.evaluations.get(&current),
                    ) {
                        ui.label(
                            RichText::new(hint.instruction)
                                .strong()
                                .color(glass::ACCENT),
                        );
                    }
                    if let Some(line) = candidate.filter(|line| !line.terminal) {
                        ui.label(
                            RichText::new(format!(
                                "Depth {}  ·  {:.2}M nodes/s",
                                line.depth,
                                line.nps as f64 / 1_000_000.0
                            ))
                            .size(11.0)
                            .color(glass::MUTED),
                        );
                    } else if candidate.is_none() {
                        let status = if self.engine_state.searching && engine_current {
                            "Analyzing position…"
                        } else {
                            "Ready to analyze"
                        };
                        ui.label(RichText::new(status).color(glass::MUTED));
                    }
                });
            });
            ui.add(
                egui::ProgressBar::new(score.map_or(0.5, |s| s.white_expectation() as f32))
                    .desired_height(5.0)
                    .fill(glass::ACCENT),
            )
            .on_hover_text("Evaluation from White’s perspective");
            if self.settings.limit_strength
                && engine_current
                && let Some(training) = &self.engine_state.bestmove
            {
                let san = pv_san(&self.game.position, std::slice::from_ref(training));
                if candidate.and_then(|line| line.pv.first()) != Some(training) {
                    ui.label(
                        RichText::new(format!("Training move  {san}"))
                            .small()
                            .color(glass::MUTED),
                    );
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let mut changed =
                    glass::toggle(ui, &mut self.settings.limit_strength, "Target Elo").changed();
                ui.add_enabled_ui(self.settings.limit_strength, |ui| {
                    let slider = ui
                        .add(egui::Slider::new(&mut self.settings.elo, 1320..=3190).step_by(10.0))
                        .on_hover_text("Approximate Stockfish training strength");
                    changed |= slider.drag_stopped()
                        || (slider.changed() && !slider.is_pointer_button_down_on());
                });
                if changed {
                    self.save_settings();
                    if !self.guest() {
                        self.analyze(current);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                glass::toggle(ui, &mut self.auto_analyze, "Auto-analyze");
                if glass::toggle(ui, &mut self.settings.show_best_move, "Best move arrow").changed()
                {
                    self.save_settings();
                }
            });
        });
    }

    pub(crate) fn inspector_panel(&mut self, ui: &mut Ui) {
        glass::card(ui, |ui| {
            egui::Frame::new()
                .inner_margin(3)
                .corner_radius(12)
                .fill(Color32::from_black_alpha(48))
                .stroke(egui::Stroke::new(1.0, glass::RULE))
                .show(ui, |ui| {
                    let width =
                        ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).max(0.0);
                    ui.horizontal(|ui| {
                        for (tab, title) in [
                            (Inspector::Lines, "Engine lines"),
                            (Inspector::Moves, "Moves"),
                            (Inspector::Notation, "FEN / PGN"),
                        ] {
                            if ui
                                .add_sized(
                                    [width, 29.0],
                                    egui::Button::selectable(self.inspector == tab, title)
                                        .corner_radius(9),
                                )
                                .clicked()
                            {
                                self.inspector = tab;
                            }
                        }
                    });
                });
            match self.inspector {
                Inspector::Lines => self.engine_lines(ui),
                Inspector::Moves => self.move_history(ui),
                Inspector::Notation => self.notation_panel(ui),
            }
        });
    }

    fn engine_lines(&self, ui: &mut Ui) {
        let current = fen(&self.game.position);
        let lines = if self.engine_state.fen == current && !self.engine_state.candidates.is_empty()
        {
            self.engine_state.candidates.as_slice()
        } else {
            self.evaluations
                .get(&current)
                .map_or(&[][..], std::slice::from_ref)
        };
        if lines.is_empty() {
            ui.label(RichText::new("Run an analysis to see candidate moves.").color(glass::MUTED));
        }
        egui::ScrollArea::vertical()
            .id_salt("engine_lines")
            .max_height(195.0)
            .show(ui, |ui| {
                for line in lines {
                    let primary = line.multipv == 1;
                    let ink = if primary { glass::ACCENT } else { glass::TEXT };
                    let pv = pv_san(&self.game.position, &line.pv);
                    let short = pv.split_whitespace().take(8).collect::<Vec<_>>().join(" ");
                    egui::Frame::new()
                        .inner_margin(8)
                        .corner_radius(10)
                        .fill(Color32::from_white_alpha(if primary { 17 } else { 7 }))
                        .stroke(egui::Stroke::new(1.0, glass::RULE))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [50.0, 17.0],
                                    egui::Label::new(
                                        RichText::new(line.score.map_or("—".into(), |s| s.text()))
                                            .strong()
                                            .color(ink),
                                    ),
                                );
                                let text = if line.terminal {
                                    self.game.status()
                                } else {
                                    short
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text).monospace().color(glass::TEXT),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "{}\nDepth {}{}",
                                    pv,
                                    line.depth,
                                    if line.bound { " · bound" } else { "" }
                                ));
                            });
                        });
                }
            });
    }

    fn notation_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Position (FEN)").strong());
        let edit = ui.add(
            egui::TextEdit::multiline(&mut self.fen_input)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.guest(), egui::Button::new("Load FEN"))
                .clicked()
            {
                self.apply_fen();
            }
            if ui.button("Paste").clicked() {
                self.fen_input.clear();
                edit.request_focus();
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            if ui.button("Copy FEN").clicked() {
                ui.ctx().copy_text(fen(&self.game.position));
            }
        });
        ui.separator();
        ui.label(RichText::new("Game (PGN)").strong());
        ui.add(
            egui::TextEdit::multiline(&mut self.pgn_input)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("Paste a game"),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.guest(), egui::Button::new("Load PGN"))
                .clicked()
            {
                match analyzer_chess::import_pgn(&self.pgn_input) {
                    Ok(game) => {
                        self.game = game;
                        self.changed("PGN import");
                    }
                    Err(error) => self.notice = error.to_string(),
                }
            }
            if ui.button("Copy PGN").clicked() {
                ui.ctx().copy_text(self.game.pgn());
            }
        });
    }

    fn move_history(&mut self, ui: &mut Ui) {
        let can_analyze = !self.guest()
            && !self.game.moves.is_empty()
            && self.review.is_empty()
            && !self.engine_state.searching;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(can_analyze, egui::Button::new("Analyze game"))
                .clicked()
            {
                self.review = std::iter::once(self.game.initial.clone())
                    .chain(self.game.moves.iter().map(|entry| entry.after.clone()))
                    .collect();
                if let Some(next) = self.review.pop_front() {
                    self.analyze(next);
                }
            }
            if !self.review.is_empty() {
                ui.label(format!("{} positions remaining", self.review.len()));
            }
        });
        if self.game.moves.is_empty() {
            ui.label(RichText::new("No moves played yet.").color(glass::MUTED));
        }
        let mut inspect = None;
        egui::ScrollArea::vertical()
            .id_salt("move_history")
            .max_height(210.0)
            .show(ui, |ui| {
                for (i, entry) in self.game.moves.iter().enumerate() {
                    let assessment = self
                        .evaluations
                        .get(&entry.before)
                        .zip(self.evaluations.get(&entry.after))
                        .and_then(|(before, after)| {
                            if (before.depth < 8 && !before.terminal)
                                || (after.depth < 8 && !after.terminal)
                                || before.bound
                                || after.bound
                            {
                                return None;
                            }
                            let position = parse_fen(&entry.before).ok()?;
                            analyzer_analysis::classify(
                                &analyzer_analysis::Evidence {
                                    before: before.score?,
                                    after: after.score?,
                                    mover: position.turn(),
                                    played_best: before.pv.first() == Some(&entry.uci),
                                    legal_moves: position.legal_moves().len(),
                                    verified_book: false,
                                    verified_brilliancy: false,
                                },
                                &self.thresholds,
                            )
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .small_button(format!("{}  {}", i + 1, entry.san))
                            .clicked()
                        {
                            inspect = Some(entry.after.clone());
                        }
                        if let Some(a) = assessment {
                            ui.label(
                                RichText::new(format!("{:?}", a.class)).color(class_color(a.class)),
                            )
                            .on_hover_text(a.explanation);
                            if let Some(loss) = a.cp_loss {
                                ui.label(
                                    RichText::new(format!("{loss} cp loss"))
                                        .small()
                                        .color(glass::MUTED),
                                );
                            }
                        }
                    });
                }
            });
        if let Some(position) = inspect {
            self.analyze(position);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.move_input)
                    .hint_text("Enter moves, e.g. e2e4")
                    .desired_width((ui.available_width() - 62.0).max(70.0)),
            );
            if ui
                .add_enabled(
                    !self.guest() && !self.move_input.trim().is_empty(),
                    egui::Button::new("Play"),
                )
                .clicked()
            {
                let mut game = self.game.clone();
                match self
                    .move_input
                    .split_whitespace()
                    .try_for_each(|m| game.play_uci(m))
                {
                    Ok(()) => {
                        self.move_input.clear();
                        self.game = game;
                        self.changed("Move input");
                    }
                    Err(error) => self.notice = error.to_string(),
                }
            }
        });
    }
    pub(crate) fn capture_panel(&mut self, ui: &mut egui::Ui) {
        glass::card(ui, |ui| self.capture_controls(ui));
    }

    fn capture_controls(&mut self, ui: &mut Ui) {
        ui.label(
            glass::emphasis("Board capture")
                .strong()
                .size(15.0)
                .color(glass::TEXT),
        );
        let busy = self.selector.is_some() || self.reader.pending || self.reader.open;
        let can_scan = !busy && !self.guest();
        ui.horizontal_wrapped(|ui| {
            let label = if self.capture.is_some() {
                "Select another board"
            } else {
                "Capture board"
            };
            if ui.add_enabled(can_scan, glass::primary(label)).clicked() {
                self.stop_capture();
                self.selector = Some(analyzer_capture::select_region(None));
                self.capture_status = "Drag around the board. Release to start.".into();
            }
            if self.capture.is_some() && ui.add_enabled(!busy, egui::Button::new("Stop")).clicked()
            {
                self.stop_capture();
            }
            if self.capture.is_none()
                && self.settings.region.is_some()
                && ui
                    .add_enabled(can_scan, egui::Button::new("Reuse last"))
                    .clicked()
            {
                self.start_capture();
            }
            if self.tracking_lost
                && self.last_image.is_some()
                && ui
                    .add_enabled(can_scan, egui::Button::new("Scan again"))
                    .clicked()
            {
                self.read_current_board();
            }
        });
        if self.preview.is_none() && self.capture_status == "Capture stopped" {
            ui.label(
                RichText::new("Select the 64 squares or drop a board image.")
                    .size(12.0)
                    .color(glass::MUTED),
            );
        } else {
            ui.label(
                RichText::new(&self.capture_status)
                    .small()
                    .color(glass::MUTED),
            );
        }
        if !self.recognition_status.is_empty() {
            ui.colored_label(
                if self.tracking_lost {
                    Color32::from_rgb(237, 183, 118)
                } else {
                    glass::ACCENT
                },
                &self.recognition_status,
            );
        }

        if let Some(texture) = &self.preview {
            ui.add(
                egui::Image::new(texture)
                    .corner_radius(10)
                    .max_size(egui::vec2(ui.available_width(), 350.0)),
            );
        }

        egui::CollapsingHeader::new("More capture options").show(ui, |ui| {
            ui.add_enabled_ui(can_scan, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.last_image.is_some() && ui.button("Scan board").clicked() {
                        self.read_current_board();
                    }
                    if let Some(capture) = &self.capture {
                        let paused = capture.is_paused();
                        if ui.button(if paused { "Resume" } else { "Pause" }).clicked() {
                            capture.pause(!paused);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.reader.path)
                        .hint_text("JPG or PNG path")
                        .desired_width((ui.available_width() - 110.0).max(100.0)));
                    if ui.button("Open image").clicked() {
                        let path = std::path::PathBuf::from(self.reader.path.trim().trim_matches('"'));
                        self.load_board_image(&path, ui.ctx());
                    }
                });
                ui.separator();
                ui.label("Different piece theme? Match the analyzer to the captured board once to teach Knight the pieces.");
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("orientation")
                        .selected_text(if self.orientation == 2 { "Black at bottom" } else { "White at bottom" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.orientation, 1, "White at bottom");
                            ui.selectable_value(&mut self.orientation, 2, "Black at bottom");
                        });
                    if ui.add_enabled(self.last_image.is_some(), egui::Button::new("Learn matching board")).clicked() {
                        self.link_capture();
                    }
                });
                egui::CollapsingHeader::new("Match from a move list").show(ui, |ui| {
                    ui.text_edit_singleline(&mut self.capture_moves_input);
                    if ui.button("Load moves").clicked() {
                        match analyzer_chess::import_pgn(&self.capture_moves_input) {
                            Ok(game) => {
                                self.game = game;
                                self.changed("Capture setup");
                            }
                            Err(error) => self.notice = error.to_string(),
                        }
                    }
                });
            });
        });
    }
}
fn class_color(c: analyzer_analysis::Classification) -> Color32 {
    use analyzer_analysis::Classification::*;
    match c {
        Brilliant | Best | Excellent => Color32::from_rgb(126, 220, 192),
        Good | Book => Color32::LIGHT_BLUE,
        Inaccuracy => Color32::YELLOW,
        Mistake => Color32::from_rgb(244, 167, 87),
        Blunder => Color32::LIGHT_RED,
    }
}
