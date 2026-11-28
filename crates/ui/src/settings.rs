use crate::{AnalyzerApp, board::draw_piece, glass};
use analyzer_chess::{Piece, Position, Square, fen};
use analyzer_storage::SearchPreset;
use egui::{self, Color32, RichText};
impl AnalyzerApp {
    pub(crate) fn save_settings(&mut self) {
        self.settings.normalize();
        if let Err(e) = self
            .settings
            .save(&analyzer_storage::data_dir().join("settings.toml"))
        {
            self.notice = e.to_string();
        }
        if !self.thresholds.valid() {
            return;
        }
        match toml::to_string_pretty(&self.thresholds) {
            Ok(s) => {
                if let Err(e) =
                    std::fs::write(analyzer_storage::data_dir().join("classification.toml"), s)
                {
                    self.notice = e.to_string();
                }
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut apply_custom = false;
        let mut done = false;
        egui::Window::new("Settings")
            .open(&mut open)
            .auto_sized()
            .default_width(350.0)
            .max_height((ctx.content_rect().height() - 90.0).clamp(240.0, 550.0))
            .collapsible(false)
            .vscroll(true)
            .show(ctx, |ui| {
                glass::toggle(ui, &mut self.settings.auto_analyze, "Auto-analyze")
                    .on_hover_text("Start a search when the board changes, including after a captured move.");
                glass::toggle(ui, &mut self.settings.show_best_move, "Best move arrow")
                    .on_hover_text("Mark the piece to move and its destination on the board.");

                ui.separator();
                egui::CollapsingHeader::new("Custom search & training").show(ui, |ui| {
                    apply_custom = self.custom_search_controls(ui);
                }).header_response.on_hover_text("Fine-tune Stockfish or limit training strength. Bullet, Blitz and 10 min use their own search limits.");
                egui::CollapsingHeader::new("Advanced").show(ui, |ui| {
                    self.advanced_controls(ui);
                }).header_response.on_hover_text("Change the Stockfish executable, capture tuning or move-grading thresholds.");

                if ui.add_enabled(self.thresholds.valid(), glass::primary("Done"))
                    .on_hover_text("Save changes and close Settings.")
                    .clicked()
                {
                    self.save_settings();
                    done = true;
                }
            });
        if apply_custom {
            self.select_preset(SearchPreset::Custom);
            self.settings_open = false;
        } else {
            self.settings_open = open && !done;
        }
    }

    fn custom_search_controls(&mut self, ui: &mut egui::Ui) -> bool {
        glass::toggle(
            ui,
            &mut self.settings.limit_strength,
            "Limit training strength",
        )
        .on_hover_text("Let Stockfish pick a weaker move for practice. This can slow down search.");
        ui.add_enabled(
            self.settings.limit_strength,
            egui::Slider::new(&mut self.settings.elo, 1320..=3190)
                .step_by(10.0)
                .text("Target Elo"),
        )
        .on_hover_text("Approximate strength of the training move. The best-move arrow still shows the top analysis line.")
        .on_disabled_hover_text("Turn on the training strength limit to set a target.");
        ui.add(egui::Slider::new(&mut self.settings.threads, 1..=64).clamping(egui::SliderClamping::Edits).text("CPU threads"))
            .on_hover_text("How many threads Stockfish can use. More can search deeper and leave less CPU for the rest of your PC.");
        ui.add(
            egui::Slider::new(&mut self.settings.hash_mb, 16..=4096)
                .clamping(egui::SliderClamping::Edits)
                .logarithmic(true)
                .text("Search memory (MB)"),
        )
        .on_hover_text("RAM reserved to reuse positions Stockfish has already searched.");
        ui.add(egui::Slider::new(&mut self.settings.depth, 1..=100).text("Depth limit"))
            .on_hover_text("Stop once this depth is reached or the time limit expires.");
        ui.add(
            egui::Slider::new(&mut self.settings.time_ms, 100..=300_000)
                .logarithmic(true)
                .text("Time limit (ms)"),
        )
        .on_hover_text("Search budget per position. 1,000 milliseconds equals one second.");
        ui.add(egui::Slider::new(&mut self.settings.multipv, 1..=10).text("Candidate lines"))
            .on_hover_text(
                "One line focuses on finding the strongest move. More lines compare alternatives.",
            );
        ui.add_enabled(
            !self.guest() && self.thresholds.valid(),
            glass::primary("Use Custom"),
        )
        .on_hover_text("Save these controls and analyze the current board with them.")
        .clicked()
    }

    fn advanced_controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Stockfish executable");
        ui.text_edit_singleline(&mut self.settings.engine_path)
            .on_hover_text("Path to the UCI engine. Use the bundled Stockfish unless you installed a different build.");
        ui.separator();
        ui.add(egui::Slider::new(&mut self.settings.capture_fps, 1..=30).text("Capture FPS"))
            .on_hover_text(
                "How often Knight samples the screen. Changes apply when capture restarts.",
            );
        ui.add(
            egui::Slider::new(&mut self.settings.confidence, 0.75..=0.999)
                .text("Recognition confidence"),
        )
        .on_hover_text("Higher values ask for a clearer match before following a move.");
        if ui
            .button("Reset board calibration")
            .on_hover_text("Remove the saved piece theme and stop following the captured board.")
            .clicked()
        {
            self.use_recognizer(analyzer_recognition::Recognizer::default());
            if let Ok(bank) = self.recognizer.bank.lock()
                && let Err(error) =
                    bank.save(&analyzer_storage::data_dir().join("recognition.json"))
            {
                self.notice = error.to_string();
            }
            self.recognition_enabled = false;
            self.recognition_status = "Calibration cleared".into();
        }
        egui::CollapsingHeader::new("Move grading").show(ui, |ui| {
            ui.add(egui::Slider::new(&mut self.thresholds.excellent, 0.0..=0.10).text("Excellent ≤"));
            ui.add(egui::Slider::new(&mut self.thresholds.good, 0.0..=0.20).text("Good ≤"));
            ui.add(egui::Slider::new(&mut self.thresholds.inaccuracy, 0.0..=0.40).text("Inaccuracy ≤"));
            ui.add(egui::Slider::new(&mut self.thresholds.mistake, 0.0..=0.60).text("Mistake ≤"));
            ui.add(egui::Slider::new(&mut self.thresholds.logistic_scale_cp, 50.0..=1000.0).text("Logistic CP scale"))
                .on_hover_text("Controls how changes in the engine score affect the move grade.");
        }).header_response.on_hover_text("Maximum estimated score loss for each grade, from the moving player's perspective.");
        if !self.thresholds.valid() {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Thresholds must increase from Excellent to Mistake.",
            );
        }
    }
    pub(crate) fn open_editor(&mut self) {
        for i in 0..64 {
            self.editor_board[i] = self
                .game
                .position
                .board()
                .piece_at(Square::new(i as u32))
                .map(|p| p.char());
        }
        self.editor_metadata = fen(&self.game.position)
            .split_whitespace()
            .skip(1)
            .collect::<Vec<_>>()
            .join(" ");
        self.editor_open = true;
    }
    pub(crate) fn editor_window(&mut self, ctx: &egui::Context) {
        if !self.editor_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Manual board correction").open(&mut open).default_width(470.0).show(ctx,|ui|{
            ui.label("Choose a piece or eraser, then click squares. Set turn, castling and en passant explicitly.");
            ui.horizontal_wrapped(|ui|{for c in "KQRBNPkqrbnp".chars(){if ui.selectable_label(self.brush==Some(c),c.to_string()).clicked(){self.brush=Some(c);}}if ui.selectable_label(self.brush.is_none(),"Erase").clicked(){self.brush=None;}});
            let size=360.0;let (rect,response)=ui.allocate_exact_size(egui::vec2(size,size),egui::Sense::click());
            for i in 0..64{let row=i/8;let col=i%8;let sq=analyzer_recognition::screen_square(i,true);let cell=egui::Rect::from_min_size(rect.min+egui::vec2(col as f32*45.0,row as f32*45.0),egui::vec2(45.0,45.0));ui.painter().rect_filled(cell,0.0,if (row+col)%2==0{Color32::from_rgb(201,207,198)}else{Color32::from_rgb(88,121,113)});if let Some(piece)=self.editor_board[sq.to_usize()].and_then(Piece::from_char){draw_piece(ui.painter(),cell,piece);}}
            if response.clicked()&& let Some(p)=response.interact_pointer_pos(){let col=((p.x-rect.left())/45.0).floor().clamp(0.0,7.0) as usize;let row=((p.y-rect.top())/45.0).floor().clamp(0.0,7.0) as usize;self.editor_board[analyzer_recognition::screen_square(row*8+col,true).to_usize()]=self.brush;}
            ui.label("FEN metadata: turn · castling · en passant · halfmove · fullmove");ui.text_edit_singleline(&mut self.editor_metadata);
            let text=format!("{} {}",analyzer_recognition::encode_placement(&self.editor_board),self.editor_metadata);ui.label(RichText::new(&text).small());
            let valid=analyzer_chess::parse_fen(&text);if let Err(e)=&valid{ui.colored_label(Color32::LIGHT_RED,e.to_string());}
            ui.horizontal(|ui|{if ui.add_enabled(valid.is_ok()&&!self.guest(),egui::Button::new("Apply validated position")).clicked(){self.fen_input=text;self.apply_fen();self.editor_open=false;}
if ui.button("Clear board").clicked(){self.editor_board=[None;64];self.editor_metadata="w - - 0 1".into();}});
        });
        self.editor_open &= open;
    }
    pub(crate) fn session_window(&mut self, ctx: &egui::Context) {
        if !self.session_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Transparent shared analysis").open(&mut open).default_width(440.0).show(ctx,|ui|{
            ui.label("The host controls the board and broadcasts its move history, analysis status and finished engine candidates. One guest can follow.");
            if let Some(s)=&self.session{let status=s.status();ui.colored_label(if status.connected{Color32::LIGHT_GREEN}else{Color32::YELLOW},&status.text);if !status.peer.is_empty(){ui.label(format!("Participant: {}",status.peer));}
if ui.button("Disconnect session").clicked(){self.session=None;self.shared_revision=0;self.last_published.clear();}}
            else{
                ui.label("Host address (IP:port)");ui.text_edit_singleline(&mut self.address);ui.label("Session key (8+ characters)");ui.add(egui::TextEdit::singleline(&mut self.session_key).password(true));
                ui.label(RichText::new("Trusted LAN only: TCP is unencrypted. To host on your LAN, enter your LAN IP. No firewall rules are changed automatically.").small());
                ui.checkbox(&mut self.consent,"Everyone knows and consents to engine analysis");
                ui.add_enabled_ui(self.consent,|ui|{ui.horizontal(|ui|{
                    if ui.button("Create session").clicked(){match analyzer_networking::Session::host(self.address.clone(),self.session_key.clone(),analyzer_networking::Snapshot::from_game(&self.game)){Ok(s)=>{self.session=Some(s);self.last_published.clear();},Err(e)=>self.notice=e}}
                    if ui.button("Join session").clicked(){match analyzer_networking::Session::join(self.address.clone(),self.session_key.clone()){Ok(s)=>{let _=self.engine.stop();self.review.clear();self.session=Some(s);self.shared_revision=0;},Err(e)=>self.notice=e}}
                });});
            }
        });
        self.session_open = open;
    }
    pub(crate) fn saved_window(&mut self, ctx: &egui::Context) {
        if !self.history_open {
            return;
        }
        let mut open = true;
        let mut picked = None;
        egui::Window::new("Saved local positions")
            .open(&mut open)
            .default_width(580.0)
            .show(ctx, |ui| {
                ui.label("Latest 100 board changes, stored locally in SQLite.");
                egui::ScrollArea::vertical()
                    .max_height(500.0)
                    .show(ui, |ui| {
                        for (label, fen) in &self.saved {
                            ui.horizontal(|ui| {
                                if ui
                                    .button(if label.is_empty() { "Position" } else { label })
                                    .clicked()
                                {
                                    picked = Some(fen.clone());
                                }
                                ui.label(RichText::new(fen).small().monospace());
                            });
                        }
                    });
            });
        self.history_open = open;
        if let Some(f) = picked {
            self.fen_input = f;
            self.apply_fen();
        }
    }
}
