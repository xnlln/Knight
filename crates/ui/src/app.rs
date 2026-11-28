use analyzer_analysis::Thresholds;
use analyzer_capture::{Capture, Region};
use analyzer_chess::{Game, Move, Square, fen};
use analyzer_engine::{Client, Info, Options, State};
use analyzer_networking::{Session, Snapshot};
use analyzer_recognition::{Recognizer, Track, Worker};
use analyzer_storage::{History, SearchPreset, Settings, automatic_threads};
use eframe::egui;
use image::RgbaImage;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, mpsc::Receiver},
    time::{Duration, Instant},
};

pub struct AnalyzerApp {
    pub(crate) settings: Settings,
    pub(crate) db: Option<History>,
    pub(crate) notice: String,
    pub(crate) settings_open: bool,
    pub(crate) game: Game,
    pub(crate) selected: Option<Square>,
    pub(crate) flipped: bool,
    pub(crate) promotion: Vec<Move>,
    pub(crate) fen_input: String,
    pub(crate) editor_open: bool,
    pub(crate) editor_board: [Option<char>; 64],
    pub(crate) brush: Option<char>,
    pub(crate) editor_metadata: String,
    pub(crate) engine: Client,
    pub(crate) engine_state: State,
    pub(crate) evaluations: HashMap<String, Info>,
    pub(crate) review: VecDeque<String>,
    pub(crate) handled_generation: u64,
    pub(crate) capture: Option<Capture>,
    pub(crate) selector: Option<Receiver<Result<Option<Region>, analyzer_capture::Error>>>,
    pub(crate) capture_read_after: Option<Instant>,
    track_sample: Option<Instant>,
    track_pending: bool,
    pending_move: Option<Track>,
    pub(crate) tracking_lost: bool,
    pub(crate) preview: Option<egui::TextureHandle>,
    pub(crate) last_image: Option<Arc<RgbaImage>>,
    pub(crate) capture_status: String,
    pub(crate) recognizer: Worker,
    pub(crate) recognition_enabled: bool,
    pub(crate) recognition_status: String,
    pub(crate) orientation: usize,
    pub(crate) stable_placement: String,
    pub(crate) stable_count: u8,
    pub(crate) capture_moves_input: String,
    pub(crate) last_hash: u64,
    pub(crate) preview_hash: u64,
    pub(crate) thresholds: Thresholds,
    pub(crate) session: Option<Session>,
    pub(crate) session_open: bool,
    pub(crate) address: String,
    pub(crate) session_key: String,
    pub(crate) consent: bool,
    pub(crate) shared_revision: u64,
    pub(crate) last_published: String,
    pub(crate) saved: Vec<(String, String)>,
    pub(crate) history_open: bool,
    pub(crate) move_input: String,
    pub(crate) pgn_input: String,
    pub(crate) inspector: crate::panels::Inspector,
    capture_first: bool,
    repaint: egui::Context,
    backdrop: egui::TextureHandle,
    pub(crate) reader: crate::reader::PositionReader,
}
impl AnalyzerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let backdrop = crate::glass::theme(&cc.egui_ctx);
        let dir = analyzer_storage::data_dir();
        let mut notice = String::new();
        let settings = Settings::load(&dir.join("settings.toml")).unwrap_or_else(|e| {
            notice = e.to_string();
            Settings::default()
        });
        let db = match History::open(&dir.join("history.db")) {
            Ok(h) => Some(h),
            Err(e) => {
                notice = e.to_string();
                None
            }
        };
        let evaluations = db
            .as_ref()
            .and_then(|h| h.analyses().ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(fen, json)| {
                serde_json::from_str::<Info>(&json)
                    .ok()
                    .map(|info| (fen, info))
            })
            .collect();
        let saved = db
            .as_ref()
            .and_then(|h| h.recent().ok())
            .unwrap_or_default();
        let bank = Recognizer::load(&dir.join("recognition.json")).unwrap_or_default();
        let thresholds = std::fs::read_to_string(dir.join("classification.toml"))
            .ok()
            .and_then(|s| toml::from_str::<Thresholds>(&s).ok())
            .filter(Thresholds::valid)
            .unwrap_or_default();
        let game = Game::default();
        let fen_input = fen(&game.position);
        let repaint = cc.egui_ctx.clone();
        let tracking_repaint = cc.egui_ctx.clone();
        let mut app = Self {
            settings,
            db,
            notice,
            settings_open: false,
            game,
            selected: None,
            flipped: false,
            promotion: Vec::new(),
            fen_input,
            editor_open: false,
            editor_board: [None; 64],
            brush: Some('P'),
            editor_metadata: "w - - 0 1".into(),
            engine: Client::with_update_callback(move || repaint.request_repaint()),
            engine_state: State::default(),
            evaluations,
            review: VecDeque::new(),
            handled_generation: 0,
            capture: None,
            selector: None,
            capture_read_after: None,
            track_sample: None,
            track_pending: false,
            pending_move: None,
            tracking_lost: false,
            preview: None,
            last_image: None,
            capture_status: "Capture stopped".into(),
            recognizer: Worker::with_update_callback(bank, move || {
                tracking_repaint.request_repaint()
            }),
            recognition_enabled: false,
            recognition_status: String::new(),
            orientation: 0,
            stable_placement: String::new(),
            stable_count: 0,
            capture_moves_input: String::new(),
            last_hash: 0,
            preview_hash: 0,
            thresholds,
            session: None,
            session_open: false,
            address: "127.0.0.1:7531".into(),
            session_key: String::new(),
            consent: false,
            shared_revision: 0,
            last_published: String::new(),
            saved,
            history_open: false,
            move_input: String::new(),
            pgn_input: String::new(),
            inspector: Default::default(),
            capture_first: false,
            repaint: cc.egui_ctx.clone(),
            backdrop,
            reader: Default::default(),
        };
        if app.settings.auto_analyze {
            app.analyze(app.fen_input.clone());
        }
        app
    }
    pub(crate) fn guest(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.host)
    }
    pub(crate) fn options(&self) -> Options {
        let path = std::path::PathBuf::from(&self.settings.engine_path);
        let path = if path.is_relative() && !path.exists() {
            std::env::current_exe()
                .ok()
                .and_then(|exe| {
                    exe.parent().and_then(|dir| {
                        dir.ancestors()
                            .take(3)
                            .map(|dir| dir.join(&path))
                            .find(|candidate| candidate.is_file())
                    })
                })
                .unwrap_or(path)
        } else {
            path
        };
        let mut options = Options {
            path: path.to_string_lossy().into(),
            threads: self.settings.threads,
            hash_mb: self.settings.hash_mb,
            multipv: self.settings.multipv,
            depth: self.settings.depth,
            time_ms: self.settings.time_ms,
            elo: self.settings.limit_strength.then_some(self.settings.elo),
        };
        if let Some(preset) = self.settings.search_preset.limits() {
            options.threads = automatic_threads();
            options.hash_mb = 128;
            options.multipv = preset.multipv;
            options.depth = preset.depth;
            options.time_ms = preset.time_ms;
            options.elo = None;
        }
        options
    }
    pub(crate) fn select_preset(&mut self, preset: SearchPreset) {
        self.review.clear();
        let changed = self.settings.search_preset != preset;
        self.settings.search_preset = preset;
        if !self.guest() {
            self.analyze(fen(&self.game.position));
        }
        if changed || preset == SearchPreset::Custom {
            self.save_settings();
        }
    }
    pub(crate) fn analyze(&mut self, position: String) {
        match self.engine.analyze(position.clone(), self.options()) {
            Ok(generation) => {
                self.engine_state = State {
                    generation,
                    fen: position,
                    searching: true,
                    status: "Starting analysis…".into(),
                    ..State::default()
                };
            }
            Err(e) => self.notice = e,
        }
    }
    pub(crate) fn changed(&mut self, label: &str) {
        self.fen_input = fen(&self.game.position);
        self.selected = None;
        self.promotion.clear();
        self.pending_move = None;
        self.stable_count = 0;
        self.last_hash = 0;
        self.review.clear();
        if self.settings.auto_analyze && !self.guest() {
            self.analyze(self.fen_input.clone());
        } else if self.engine_state.searching && !self.guest() {
            let _ = self.engine.stop();
        }
        if let Some(db) = &self.db
            && let Err(e) = db.insert(&self.fen_input, label)
        {
            self.notice = e.to_string();
        }
    }
    pub(crate) fn make_move(&mut self, m: Move) {
        if self.guest() {
            return;
        }
        match self.game.play(m) {
            Ok(()) => {
                let label = self
                    .game
                    .moves
                    .last()
                    .map(|e| e.san.clone())
                    .unwrap_or_default();
                self.changed(&label);
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub(crate) fn apply_captured_moves(&mut self, moves: &[Move]) {
        if self.guest() || moves.is_empty() {
            return;
        }
        let mut game = self.game.clone();
        for m in moves {
            if let Err(e) = game.play_captured(*m) {
                self.notice = e.to_string();
                return;
            }
        }
        self.game = game;
        self.changed("Captured move");
    }
    pub(crate) fn link_capture(&mut self) {
        let Some(image) = &self.last_image else {
            self.notice = "Start capture first".into();
            return;
        };
        let mut bank = Recognizer::default();
        match bank.calibrate(image, &self.game.position, self.orientation != 2) {
            Ok(()) => {
                if let Err(e) = bank.save(&analyzer_storage::data_dir().join("recognition.json")) {
                    self.notice = e.to_string();
                    return;
                }
                self.use_recognizer(bank);
                self.orientation = if self.orientation == 2 { 2 } else { 1 };
                self.capture_read_after = None;
                self.recognition_enabled = self.capture.is_some();
                self.last_hash = 0;
                self.stable_count = 0;
                self.stable_placement.clear();
                self.tracking_lost = false;
                self.recognition_status = if self.recognition_enabled {
                    "Board linked. Following moves.".into()
                } else {
                    "Piece theme saved.".into()
                };
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub(crate) fn apply_fen(&mut self) {
        if self.guest() {
            return;
        }
        match self.game.set_fen(&self.fen_input) {
            Ok(()) => self.changed("FEN import"),
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub(crate) fn start_capture(&mut self) {
        self.stop_capture();
        if let Some(region) = self.settings.region.clone() {
            let repaint = self.repaint.clone();
            match Capture::start_with_update_callback(
                region,
                self.settings.capture_fps,
                move || {
                    repaint.request_repaint();
                },
            ) {
                Ok(c) => {
                    self.capture = Some(c);
                    self.capture_status = "Waiting for the board…".into();
                    self.capture_read_after = Some(Instant::now() + Duration::from_millis(350));
                }
                Err(e) => self.notice = e.to_string(),
            }
        } else {
            self.notice = "Select a region first".into();
        }
    }
    pub(crate) fn stop_capture(&mut self) {
        self.capture = None;
        self.capture_read_after = None;
        self.track_sample = None;
        self.tracking_lost = false;
        self.recognition_enabled = false;
        self.pending_move = None;
        self.stable_count = 0;
        self.stable_placement.clear();
        self.last_hash = 0;
        self.preview_hash = 0;
        self.preview = None;
        self.last_image = None;
        self.recognition_status.clear();
        self.capture_status = "Capture stopped".into();
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.selector {
            match rx.try_recv() {
                Ok(result) => {
                    self.selector = None;
                    match result {
                        Ok(Some(r)) => {
                            self.settings.region = Some(r);
                            self.save_settings();
                            self.start_capture();
                        }
                        Ok(None) => {
                            self.capture_status = "Capture stopped · selection cancelled".into();
                        }
                        Err(e) => self.notice = e.to_string(),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.selector = None;
                    self.notice = "Region selector closed unexpectedly".into();
                }
                _ => {}
            }
        }
        let mut incoming = None;
        if let Some(c) = &self.capture {
            if self.capture_read_after.is_none() || c.finished() {
                self.capture_status = c.status();
            }
            if !self.reader.pending && !self.reader.open {
                incoming = c.take_frame();
            }
            if c.finished() {
                self.capture = None;
                self.capture_read_after = None;
                self.recognition_enabled = false;
                self.tracking_lost = false;
                self.recognition_status.clear();
            }
        }
        if let Some(frame) = incoming
            && let Some(image) = RgbaImage::from_raw(frame.width, frame.height, frame.rgba)
        {
            let hash = image
                .as_raw()
                .iter()
                .step_by(29)
                .fold(0xcbf29ce484222325u64, |h, b| {
                    (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
                });
            if hash != self.preview_hash || self.preview.is_none() {
                self.preview_hash = hash;
                // WGC has already written opaque RGBA.
                let color = egui::ColorImage::from_rgba_premultiplied(
                    [frame.width as usize, frame.height as usize],
                    image.as_raw(),
                );
                if let Some(texture) = &mut self.preview {
                    texture.set(color, egui::TextureOptions::LINEAR);
                } else {
                    self.preview = Some(ctx.load_texture(
                        "capture-preview",
                        color,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                self.last_image = Some(Arc::new(image));
            }
        }
        if self
            .capture_read_after
            .is_some_and(|when| Instant::now() >= when)
            && self.last_image.is_some()
        {
            self.capture_read_after = None;
            self.read_current_board();
        }
        self.poll_tracking();
        if !self.guest() {
            if let Some(state) = self.engine.take_updated_state() {
                if state.generation >= self.engine_state.generation {
                    self.engine_state = state;
                }
            } else if self.engine_state.status == "Host engine" {
                self.engine_state = self.engine.state();
            }
        }
        if !self.engine_state.searching && self.engine_state.generation > self.handled_generation {
            self.handled_generation = self.engine_state.generation;
            if self.engine_state.status == "Search complete" {
                if let Some(info) = self
                    .engine_state
                    .candidates
                    .iter()
                    .find(|i| i.multipv == 1 && !i.bound)
                {
                    if let Some(db) = &self.db
                        && let Ok(payload) = serde_json::to_string(info)
                        && let Err(e) = db.save_analysis(&self.engine_state.fen, &payload)
                    {
                        self.notice = e.to_string();
                    }
                    self.evaluations
                        .insert(self.engine_state.fen.clone(), info.clone());
                }
                if let Some(next) = self.review.pop_front() {
                    self.analyze(next);
                }
            } else {
                self.review.clear();
            }
        }
        if let Some(session) = &self.session {
            let status = session.status();
            if !session.host {
                if let Some(snapshot) = status.snapshot
                    && snapshot.revision > self.shared_revision
                {
                    self.shared_revision = snapshot.revision;
                    if let Ok(game) = snapshot.validate() {
                        self.game = game;
                        self.fen_input = fen(&self.game.position);
                        self.engine_state = State {
                            fen: snapshot.fen,
                            candidates: snapshot.candidates,
                            searching: snapshot.analysis_active,
                            status: "Host engine".into(),
                            ..State::default()
                        };
                    }
                }
            } else {
                let stamp = format!(
                    "{}:{}:{}:{}",
                    fen(&self.game.position),
                    self.game.moves.len(),
                    self.engine_state.generation,
                    self.engine_state.searching
                );
                if stamp != self.last_published {
                    let mut snapshot = Snapshot::from_game(&self.game);
                    snapshot.analysis_active = self.engine_state.searching;
                    if self.engine_state.fen == snapshot.fen {
                        snapshot.candidates = self.engine_state.candidates.clone();
                    }
                    if let Err(e) = session.publish(snapshot) {
                        self.notice = e;
                    } else {
                        self.last_published = stamp;
                    }
                }
            }
        }
        if self.pending_move.is_some()
            && let Some(sample) = self.track_sample
        {
            ctx.request_repaint_after(self.tracking_interval().saturating_sub(sample.elapsed()));
        }
        if let Some(when) = self.capture_read_after
            && self.last_image.is_some()
        {
            ctx.request_repaint_after(when.saturating_duration_since(Instant::now()));
        }
        if self.capture.is_some() || self.selector.is_some() || self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
    pub(crate) fn use_recognizer(&mut self, bank: Recognizer) {
        let repaint = self.repaint.clone();
        self.recognizer = Worker::with_update_callback(bank, move || repaint.request_repaint());
        self.track_pending = false;
        self.pending_move = None;
    }

    fn poll_tracking(&mut self) {
        let result = self.recognizer.take_tracking();
        if result.is_some() {
            self.track_pending = false;
        }
        if !self.recognition_enabled
            || self.reader.pending
            || self.reader.open
            || self.guest()
            || self
                .capture
                .as_ref()
                .is_none_or(|capture| capture.is_paused())
        {
            if self.pending_move.is_some() || result.is_some() {
                self.last_hash = 0;
            }
            self.pending_move = None;
            return;
        }
        if self.preview_hash != self.last_hash {
            self.pending_move = None;
            if !self.track_pending
                && let Some(image) = &self.last_image
            {
                let orientation = match self.orientation {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                self.recognizer.submit_tracking(
                    image.clone(),
                    self.game.tracking_position().clone(),
                    orientation,
                );
                self.track_sample = Some(Instant::now());
                self.track_pending = true;
                self.last_hash = self.preview_hash;
            }
            return;
        }
        if let Some(result) = result {
            match result {
                Ok(track) if track.confidence >= self.settings.confidence => {
                    self.confirm_track(track)
                }
                other => {
                    self.pending_move = None;
                    self.stable_count = 0;
                    self.stable_placement.clear();
                    self.tracking_lost = true;
                    self.recognition_status = match other {
                        Ok(_) => "Move unclear. Clear any overlay or scan again.".into(),
                        Err(error) => error.to_string(),
                    };
                }
            }
            return;
        }

        // WGC can go idle after delivering the changed frame. Keep the same
        // confirmation interval without classifying an identical frame again.
        if self
            .track_sample
            .is_some_and(|sample| sample.elapsed() >= self.tracking_interval())
            && let Some(track) = self.pending_move.take()
        {
            self.track_sample = Some(Instant::now());
            self.confirm_track(track);
        }
    }

    fn tracking_interval(&self) -> Duration {
        Duration::from_millis(u64::from(
            (1000 / self.settings.capture_fps.max(1)).max(110),
        ))
    }

    fn confirm_track(&mut self, track: Track) {
        if track.placement == self.stable_placement {
            self.stable_count = self.stable_count.saturating_add(1);
        } else {
            self.stable_placement.clone_from(&track.placement);
            self.stable_count = 1;
        }
        self.tracking_lost = false;
        let confirmations = if track.wait_for_castle { 4 } else { 3 };
        if track.moves.is_empty() || self.stable_count >= confirmations {
            self.recognition_status = "Board linked. Following moves.".into();
            self.apply_captured_moves(&track.moves);
        } else {
            self.recognition_status = "Checking the move…".into();
            self.pending_move = Some(track);
        }
    }
}
impl eframe::App for AnalyzerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if let Some(path) =
            ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            self.load_board_image(&path, ui.ctx());
        }
        self.poll(ui.ctx());
        self.workspace(ui);
        self.settings_window(ui.ctx());
        self.editor_window(ui.ctx());
        self.session_window(ui.ctx());
        self.saved_window(ui.ctx());
        self.reader_window(ui.ctx());
        if !self.promotion.is_empty() {
            egui::Window::new("Choose promotion")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    let choices = self.promotion.clone();
                    ui.horizontal(|ui| {
                        for m in choices {
                            if ui.button(format!("{:?}", m.promotion())).clicked() {
                                self.make_move(m);
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.promotion.clear();
                        }
                    });
                });
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_settings();
    }
}
impl AnalyzerApp {
    fn workspace(&mut self, ui: &mut egui::Ui) {
        use crate::glass;
        let viewport = ui.max_rect();
        ui.painter().image(
            self.backdrop.id(),
            viewport,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 14))
            .show(ui, |ui| {
                self.workspace_header(ui);
                if !self.notice.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(&self.notice)
                                .color(egui::Color32::from_rgb(250, 206, 155)),
                        );
                        if ui.small_button("Dismiss").clicked() {
                            self.notice.clear();
                        }
                    });
                }
                if let Some(session) = &self.session {
                    ui.label(
                        egui::RichText::new(session.status().text)
                            .small()
                            .color(glass::MUTED),
                    );
                }
                ui.add_space(6.0);
                let height = ui.available_height().max(180.0);
                let width = ui.available_width();
                if self.settings.compact || width < 880.0 {
                    egui::ScrollArea::vertical()
                        .id_salt("compact_workspace")
                        .show(ui, |ui| {
                            let available = ui.available_width();
                            let size = (available - 32.0)
                                .min(580.0)
                                .min((height - 72.0).max(300.0));
                            if self.capture_first {
                                self.capture_panel(ui);
                            }
                            self.board_surface(ui, size);
                            self.evaluation_panel(ui);
                            self.inspector_panel(ui);
                            if !self.capture_first {
                                self.capture_panel(ui);
                            }
                        });
                } else {
                    let gap = 24.0;
                    let size = ((width - gap) * 0.54 - 32.0)
                        .min(height - 80.0)
                        .clamp(340.0, 650.0);
                    let board_width = size + 32.0;
                    let right = (width - gap - board_width).min(560.0);
                    let inset = ((width - board_width - right - gap) / 2.0).max(0.0);
                    ui.horizontal_top(|ui| {
                        if inset > 0.0 {
                            ui.add_space(inset);
                        }
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.vertical(|ui| {
                            ui.set_width(board_width);
                            self.board_surface(ui, size);
                        });
                        ui.allocate_ui_with_layout(
                            egui::vec2(right, height),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(right);
                                ui.spacing_mut().item_spacing.x = 9.0;
                                egui::ScrollArea::vertical()
                                    .id_salt("workspace_inspector")
                                    .max_height(height)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        if self.capture_first {
                                            self.capture_panel(ui);
                                        }
                                        self.evaluation_panel(ui);
                                        ui.add_space(3.0);
                                        self.inspector_panel(ui);
                                        ui.add_space(3.0);
                                        if !self.capture_first {
                                            self.capture_panel(ui);
                                        }
                                    });
                            },
                        );
                    });
                }
            });
    }

    fn workspace_header(&mut self, ui: &mut egui::Ui) {
        use crate::glass;
        glass::tray(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (mark, _) =
                    ui.allocate_exact_size(egui::vec2(31.0, 31.0), egui::Sense::hover());
                ui.painter().rect(
                    mark,
                    9.0,
                    egui::Color32::from_rgba_unmultiplied(109, 169, 229, 65),
                    egui::Stroke::new(1.0, egui::Color32::from_white_alpha(56)),
                    egui::StrokeKind::Inside,
                );
                crate::draw_piece(
                    ui.painter(),
                    mark.shrink(3.0),
                    analyzer_chess::Piece {
                        color: analyzer_chess::Color::White,
                        role: analyzer_chess::Role::Knight,
                    },
                );
                ui.label(
                    glass::emphasis("Knight")
                        .size(20.0)
                        .strong()
                        .color(glass::TEXT),
                );
                ui.add_space(8.0);
                self.search_presets(ui);
                if ui.available_width() > 255.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.header_actions(ui)
                    });
                } else {
                    self.header_actions(ui);
                }
            });
        });
    }

    fn search_presets(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.guest();
        for (preset, help) in [
            (
                SearchPreset::Bullet,
                "Quickest check. One line, up to 0.25 seconds per position.",
            ),
            (
                SearchPreset::Blitz,
                "Quick first move, then a deeper check for up to 0.9 seconds. Focuses on one line.",
            ),
            (
                SearchPreset::TenMinute,
                "More time to compare two lines. Up to 2.5 seconds per position.",
            ),
        ] {
            let button =
                egui::Button::selectable(self.settings.search_preset == preset, preset.label());
            if ui
                .add_enabled(enabled, button)
                .on_hover_text(help)
                .clicked()
            {
                self.select_preset(preset);
            }
        }
        if self.settings.search_preset == SearchPreset::Custom {
            ui.label(
                egui::RichText::new("Custom active")
                    .small()
                    .color(crate::glass::MUTED),
            )
            .on_hover_text("Using the search and training controls from Settings.");
        }
    }

    fn header_actions(&mut self, ui: &mut egui::Ui) {
        if ui
            .button("Settings")
            .on_hover_text("Change board behavior or set up a custom search.")
            .clicked()
        {
            self.settings_open = true;
        }
        if ui
            .add(egui::Button::selectable(self.capture_first, "Capture"))
            .on_hover_text("Bring board capture to the top of the workspace.")
            .clicked()
        {
            self.capture_first = !self.capture_first;
        }
        ui.menu_button("More", |ui| self.workspace_actions(ui));
    }

    fn workspace_actions(&mut self, ui: &mut egui::Ui) {
        if ui
            .add(egui::Button::selectable(self.settings.compact, "Compact"))
            .on_hover_text("Stack the board and panels in a narrower window.")
            .clicked()
        {
            self.settings.compact = !self.settings.compact;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(
                if self.settings.compact {
                    egui::vec2(620.0, 760.0)
                } else {
                    egui::vec2(1250.0, 820.0)
                },
            ));
            self.save_settings();
            ui.close_kind(egui::UiKind::Menu);
        }
        if ui.button("Share").clicked() {
            self.session_open = true;
            ui.close_kind(egui::UiKind::Menu);
        }
        if ui.button("Saved").clicked() {
            self.history_open = true;
            if let Some(history) = &self.db {
                match history.recent() {
                    Ok(saved) => self.saved = saved,
                    Err(error) => self.notice = error.to_string(),
                }
            }
            ui.close_kind(egui::UiKind::Menu);
        }
    }
}
