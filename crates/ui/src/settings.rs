use crate::{AnalyzerApp, board::draw_piece};
use analyzer_chess::{Piece, Position, Square, fen};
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
        egui::Window::new("Engine & recognition settings").open(&mut open).default_width(460.0).show(ctx,|ui|{
            ui.label(RichText::new("Stockfish NNUE").strong());ui.label("Executable path");ui.text_edit_singleline(&mut self.settings.engine_path);
            ui.checkbox(&mut self.settings.limit_strength,"Limit training strength");
            ui.add_enabled(self.settings.limit_strength,egui::Slider::new(&mut self.settings.elo,1320..=3190).text("Target Elo"));
            ui.label(RichText::new("Approximate Stockfish training target. Disable for full strength. Also available above the board.").small());
            ui.label(RichText::new(format!("{} logical CPUs detected",std::thread::available_parallelism().map_or(1,|n|n.get()))).small());
            ui.add(egui::Slider::new(&mut self.settings.threads,1..=64).text("Threads"));
            ui.add(egui::Slider::new(&mut self.settings.hash_mb,16..=4096).logarithmic(true).text("Hash MB"));
            ui.add(egui::Slider::new(&mut self.settings.depth,1..=60).text("Maximum depth"));
            ui.add(egui::Slider::new(&mut self.settings.multipv,1..=10).text("Multi-PV"));
            ui.add(egui::Slider::new(&mut self.settings.time_ms,100..=60000).logarithmic(true).text("Maximum search ms"));
            ui.label(RichText::new("Search stops at the first depth or time limit. Settings apply on the next search.").small());
            ui.separator();ui.label(RichText::new("Capture & recognition").strong());
            ui.add(egui::Slider::new(&mut self.settings.capture_fps,1..=30).text("Capture FPS"));
            ui.add(egui::Slider::new(&mut self.settings.confidence,0.75..=0.999).text("Minimum confidence"));
            if ui.button("Reset recognition calibration").clicked(){if let Ok(mut bank)=self.recognizer.bank.lock(){*bank=analyzer_recognition::Recognizer::default();let _=bank.save(&analyzer_storage::data_dir().join("recognition.json"));}self.recognition_enabled=false;self.recognition_status="Calibration cleared".into();}
            egui::CollapsingHeader::new("Move classification thresholds").show(ui,|ui|{
                ui.label("Expected-score loss, from the mover's perspective. These are heuristic training labels, not an engine win-probability model.");
                ui.add(egui::Slider::new(&mut self.thresholds.excellent,0.0..=0.10).text("Excellent ≤"));ui.add(egui::Slider::new(&mut self.thresholds.good,0.0..=0.20).text("Good ≤"));ui.add(egui::Slider::new(&mut self.thresholds.inaccuracy,0.0..=0.40).text("Inaccuracy ≤"));ui.add(egui::Slider::new(&mut self.thresholds.mistake,0.0..=0.60).text("Mistake ≤"));ui.add(egui::Slider::new(&mut self.thresholds.logistic_scale_cp,50.0..=1000.0).text("Logistic CP scale"));
                if !self.thresholds.valid(){ui.colored_label(Color32::LIGHT_RED,"Thresholds must increase from Excellent to Mistake.");}
            });
            if ui.add_enabled(self.thresholds.valid(),egui::Button::new("Save settings")).clicked(){self.save_settings();self.notice="Settings saved".into();}
        });
        self.settings_open = open;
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
