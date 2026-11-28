//! Theme-calibrated recognition of tightly cropped, axis-aligned boards.
//! Metadata is inherited only through an unambiguous legal move, never guessed.
use analyzer_chess::{Chess, Move, Position, Role, Square, castling_destinations, placement};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
mod grid;
mod reference;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug, thiserror::Error)]
#[error("Recognition: {0}")]
pub struct Error(pub String);
#[derive(Clone, Serialize, Deserialize)]
struct Template {
    label: Option<char>,
    features: Vec<f32>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Recognizer {
    templates: Vec<Template>,
    #[serde(default)]
    bounds: Option<[f32; 4]>,
    #[serde(default)]
    variation: Vec<f32>,
    /// Calibrated distance between each pair of labels; derived from the
    /// templates on calibrate/load, so it is not persisted.
    #[serde(skip, default = "default_separation")]
    separation: [[f32; 13]; 13],
}
fn default_separation() -> [[f32; 13]; 13] {
    [[SQUARE_CAP; 13]; 13]
}
impl Default for Recognizer {
    fn default() -> Self {
        Self {
            templates: Vec::new(),
            bounds: None,
            variation: Vec::new(),
            separation: default_separation(),
        }
    }
}
#[derive(Clone)]
pub struct Prediction {
    pub squares: [Option<char>; 64],
    /// Per board square (a1 = 0), the template distance to each label
    /// (`KQRBNPkqrbnp`, then empty), used to score legal hypotheses.
    costs: [[f32; 13]; 64],
    separation: [[f32; 13]; 13],
    /// Weakest per-square template match; display only. Following uses
    /// [`Prediction::track`], which tolerates isolated disturbed squares.
    pub confidence: f32,
    pub square_confidence: [f32; 64],
    pub white_bottom: bool,
    pub elapsed_ms: f32,
    pub from_calibration: bool,
}
/// Largest cost one square can add to a hypothesis, so a single occluded or
/// highlighted square cannot dominate the decision.
const SQUARE_CAP: f32 = 0.125;
/// A square whose hypothesised label is worse than its best label by more
/// than this counts as disagreeing with the hypothesis.
const OUTLIER: f32 = 0.02;
/// Disagreeing squares tolerated (arrows, cursor, coordinates, effects).
const MAX_OUTLIERS: usize = 4;
/// Fraction of the calibrated label separation, on the squares where the best
/// and runner-up hypotheses differ, that earns full confidence.
const FULL_MARGIN: f32 = 0.5;

/// The legal history (no move, one move, or a move plus reply) that best
/// explains a captured frame.
pub struct Track {
    pub moves: Vec<Move>,
    /// An apparent corner-rook move may be the first half of a castle animation.
    pub wait_for_castle: bool,
    /// Piece placement of the chosen hypothesis (stable even when single
    /// squares flicker), for frame-stability checks.
    pub placement: String,
    /// Separation from the runner-up hypothesis, 0–1.
    pub confidence: f32,
    /// Squares that disagree with the chosen hypothesis.
    pub outliers: usize,
    /// Total capped cost of the chosen hypothesis.
    pub cost: f32,
}

fn position_labels(pos: &Chess) -> [u8; 64] {
    let mut labels = [12u8; 64];
    for (square, piece) in pos.board() {
        labels[square.to_usize()] = label_index(Some(piece.char())) as u8;
    }
    labels
}

impl Prediction {
    /// Exact initial layout with good matches on every square. This is the
    /// only layout the capture UI can initialize without asking for the turn.
    pub fn is_starting_board(&self) -> bool {
        self.placement() == placement(&Chess::default())
            && self.mean_distance() < 0.065
            && self
                .costs
                .iter()
                .all(|costs| costs.iter().copied().fold(f32::INFINITY, f32::min) < 0.11)
    }

    fn mean_distance(&self) -> f32 {
        self.costs
            .iter()
            .map(|costs| costs.iter().copied().fold(f32::INFINITY, f32::min))
            .sum::<f32>()
            / 64.0
    }

    pub fn alternatives(&self, square: Square) -> Vec<(Option<char>, f32)> {
        let mut found: Vec<_> = self.costs[square.to_usize()]
            .iter()
            .enumerate()
            .map(|(i, c)| ("KQRBNPkqrbnp".chars().nth(i), *c))
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found
    }
    pub fn placement(&self) -> String {
        encode_placement(&self.squares)
    }
    /// Score every legal hypothesis within two plies of `pos` against the
    /// per-square label costs and return the best explanation. Unlike
    /// [`Prediction::continuation`], squares are not classified independently
    /// first, so isolated disturbed squares do not block a clear move.
    pub fn track(&self, pos: &Chess) -> Result<Track, Error> {
        // Excess cost of each label over the square's best label, capped.
        let mut excess = [[0f32; 13]; 64];
        for (sq, class) in self.costs.iter().enumerate() {
            let best = class.iter().copied().fold(f32::INFINITY, f32::min);
            for (k, c) in class.iter().enumerate() {
                excess[sq][k] = (c - best).min(SQUARE_CAP);
            }
        }
        let score = |labels: &[u8; 64]| -> f32 {
            labels
                .iter()
                .enumerate()
                .map(|(sq, &l)| excess[sq][l as usize])
                .sum()
        };
        let mut hypotheses = Vec::new();
        let current = position_labels(pos);
        hypotheses.push((score(&current), current, [None, None]));
        let first_moves = pos.legal_moves();
        for &first in &first_moves {
            let mut next = pos.clone();
            next.play_unchecked(first);
            let labels = position_labels(&next);
            hypotheses.push((score(&labels), labels, [Some(first), None]));
            for second in next.legal_moves() {
                let mut after = next.clone();
                after.play_unchecked(second);
                let labels = position_labels(&after);
                hypotheses.push((score(&labels), labels, [Some(first), Some(second)]));
            }
        }
        let (cost, labels, moves) = hypotheses
            .iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        let disagrees = |sq: usize| excess[sq][labels[sq] as usize] > OUTLIER;
        if moves.iter().flatten().any(|m| {
            let Move::Castle { king, rook } = *m else {
                return false;
            };
            let (king_to, rook_to) = castling_destinations(king, rook);
            [king, king_to, rook, rook_to]
                .iter()
                .any(|sq| disagrees(sq.to_usize()))
        }) {
            return Err(Error("Waiting for a clear castling frame".into()));
        }
        let outliers = (0..64).filter(|&sq| disagrees(sq)).count();
        if outliers > MAX_OUTLIERS {
            return Err(Error(format!(
                "Board is not within two legal moves of the analyzer ({outliers} squares disagree). Match its position using FEN or the captured move list, then link again."
            )));
        }
        if hypotheses.iter().any(|h| h.1 == *labels && h.2 != *moves) {
            return Err(Error(
                "Several legal histories produce this board. Match the move list manually.".into(),
            ));
        }
        let confidence = match hypotheses
            .iter()
            .filter(|h| h.1 != *labels)
            .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            None => 1.0,
            Some((_, other, _)) => {
                // Compare only the squares where the two hypotheses differ;
                // squares both explain equally (or equally badly) cancel out.
                let (mut mine, mut theirs, mut expected) = (0.0f32, 0.0f32, 0.0f32);
                for sq in (0..64).filter(|&sq| other[sq] != labels[sq]) {
                    mine += excess[sq][labels[sq] as usize];
                    theirs += excess[sq][other[sq] as usize];
                    expected += self.separation[labels[sq] as usize][other[sq] as usize];
                }
                // A clean frame separates the hypotheses by about the
                // calibrated label distance; scale the margin by that, so
                // confidence does not depend on how bold the piece artwork is.
                let margin = theirs - mine;
                (margin / (theirs + 1e-6))
                    .min(margin / (FULL_MARGIN * expected + 1e-6))
                    .clamp(0.0, 1.0)
            }
        };
        let mut squares = [None; 64];
        for (sq, &l) in labels.iter().enumerate() {
            squares[sq] = "KQRBNPkqrbnp".chars().nth(l as usize);
        }
        let wait_for_castle = match *moves {
            [Some(Move::Normal { role: Role::Rook, from, to, capture: None, .. }), None] => {
                first_moves.iter().any(|m| {
                    matches!(*m, Move::Castle { king, rook } if rook == from && castling_destinations(king, rook).1 == to)
                })
            }
            _ => false,
        };
        Ok(Track {
            moves: moves.iter().copied().flatten().collect(),
            wait_for_castle,
            placement: encode_placement(&squares),
            confidence,
            outliers,
            cost: *cost,
        })
    }
    pub fn transition(&self, pos: &Chess) -> Result<Option<Move>, Error> {
        let found = self.placement();
        if found == placement(pos) {
            return Ok(None);
        }
        let matches: Vec<_> = pos
            .legal_moves()
            .into_iter()
            .filter(|m| {
                let mut next = pos.clone();
                next.play_unchecked(*m);
                placement(&next) == found
            })
            .collect();
        if matches.len() == 1 {
            Ok(Some(matches[0]))
        } else {
            Err(Error("No unique legal transition. Wait for animations, or correct the board and FEN metadata manually.".into()))
        }
    }
    /// Accept at most one move plus a fast opponent reply, preserving all FEN
    /// metadata by legal replay. Multiple possible histories are rejected.
    pub fn continuation(&self, pos: &Chess) -> Result<Vec<Move>, Error> {
        let found = self.placement();
        if found == placement(pos) {
            return Ok(Vec::new());
        }
        let mut matches = Vec::new();
        for first in pos.legal_moves() {
            let mut next = pos.clone();
            next.play_unchecked(first);
            if placement(&next) == found {
                matches.push(vec![first]);
            }
            for second in next.legal_moves() {
                let mut after = next.clone();
                after.play_unchecked(second);
                if placement(&after) == found {
                    matches.push(vec![first, second]);
                }
            }
            if matches.len() > 1 {
                break;
            }
        }
        if matches.len() == 1 {
            Ok(matches.remove(0))
        } else {
            Err(Error("Board is not within two unique legal moves of the analyzer. Match its position using FEN or the captured move list, then link again.".into()))
        }
    }
}
impl Recognizer {
    pub fn trained(&self) -> bool {
        !self.templates.is_empty()
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), Error> {
        let data = serde_json::to_vec(self).map_err(|e| Error(e.to_string()))?;
        std::fs::write(path, data).map_err(|e| Error(e.to_string()))
    }
    pub fn load(path: &std::path::Path) -> Result<Self, Error> {
        let bytes = std::fs::read(path).map_err(|e| Error(e.to_string()))?;
        if bytes.len() > 4_000_000 {
            return Err(Error("Calibration file too large".into()));
        }
        let bank: Self = serde_json::from_slice(&bytes).map_err(|e| Error(e.to_string()))?;
        if bank.bounds.is_some_and(|b| {
            b.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
                || b[2] < 0.5
                || b[3] < 0.5
                || b[0] + b[2] > 1.001
                || b[1] + b[3] > 1.001
        }) || (!bank.variation.is_empty()
            && (bank.variation.len() != 13
                || bank
                    .variation
                    .iter()
                    .any(|v| !v.is_finite() || !(0.0..=0.08).contains(v))))
            || bank.templates.len() > 512
            || bank.templates.iter().any(|t| {
                t.features.len() != 20 * 20 * 3
                    || t.features.iter().any(|v| !v.is_finite())
                    || t.label.is_some_and(|c| !"KQRBNPkqrbnp".contains(c))
            })
        {
            return Err(Error("Invalid calibration data".into()));
        }
        let mut bank = bank;
        bank.refresh_separation();
        Ok(bank)
    }
    /// Smallest calibrated distance between templates of each pair of labels,
    /// less learned variation, within the per-square cost range.
    fn refresh_separation(&mut self) {
        let mut sep = [[f32::INFINITY; 13]; 13];
        for (i, a) in self.templates.iter().enumerate() {
            for b in &self.templates[i + 1..] {
                let (ia, ib) = (label_index(a.label), label_index(b.label));
                if ia == ib {
                    continue;
                }
                let d = feature_distance(&a.features, &b.features);
                sep[ia][ib] = sep[ia][ib].min(d);
                sep[ib][ia] = sep[ia][ib];
            }
        }
        for row in &mut sep {
            for v in row.iter_mut() {
                // Unseen pairs keep the cap; tiny separations are floored so a
                // near-identical pair still needs a real margin.
                *v = if v.is_finite() {
                    v.clamp(OUTLIER, SQUARE_CAP)
                } else {
                    SQUARE_CAP
                };
            }
        }
        self.separation = sep;
    }
    pub fn calibrate(
        &mut self,
        image: &RgbaImage,
        pos: &Chess,
        white_bottom: bool,
    ) -> Result<(), Error> {
        let bounds = board_bounds(image)?;
        self.bounds = Some(bounds);
        let mut templates = Vec::with_capacity(64);
        for screen in 0..64 {
            let sq = screen_square(screen, white_bottom);
            templates.push(Template {
                label: pos.board().piece_at(sq).map(|p| p.char()),
                features: features(image, screen, bounds).to_vec(),
            });
        }
        // Calibration can be supplemented with positions containing missing classes.
        self.templates.extend(templates);
        if self.templates.len() > 256 {
            self.templates.drain(..64);
        }
        self.variation = vec![0.0; 13];
        for (i, a) in self.templates.iter().enumerate() {
            for b in &self.templates[i + 1..] {
                if a.label == b.label {
                    let d = feature_distance(&a.features, &b.features);
                    let index = label_index(a.label);
                    self.variation[index] = self.variation[index].max(d.min(0.08));
                }
            }
        }
        self.refresh_separation();
        Ok(())
    }
    pub fn predict(&self, image: &RgbaImage, white_bottom: bool) -> Result<Prediction, Error> {
        validate_size(image)?;
        let bounds = match self.bounds {
            Some(bounds) if is_square(image, bounds) => bounds,
            _ => board_bounds(image)?,
        };
        self.predict_aligned(image, white_bottom, bounds)
    }

    fn predict_aligned(
        &self,
        image: &RgbaImage,
        white_bottom: bool,
        bounds: [f32; 4],
    ) -> Result<Prediction, Error> {
        if !self.trained() {
            return Err(Error(
                "Calibrate against the displayed, manually verified position first".into(),
            ));
        }
        let started = std::time::Instant::now();
        let mut squares = [None; 64];
        let mut costs = [[1.0f32; 13]; 64];
        let mut confidence = 1.0f32;
        let mut square_confidence = [0.0; 64];
        let templates: Vec<_> = self
            .templates
            .iter()
            .map(|template| (label_index(template.label), template))
            .collect();
        for screen in 0..64 {
            let f = features(image, screen, bounds);
            let mut class = [1.0f32; 13];
            let mut best_distance = f32::INFINITY;
            let mut best_label = 12;
            for &(label, template) in &templates {
                let distance = feature_distance(&f, &template.features);
                class[label] = class[label].min(distance);
                // Keep the first matching template in a tie.
                if distance < best_distance {
                    best_distance = distance;
                    best_label = label;
                }
            }
            let second = class
                .iter()
                .enumerate()
                .filter(|(label, _)| *label != best_label)
                .map(|(_, distance)| *distance)
                .fold(1.0, f32::min);
            // Learn normal same-piece variation across light/dark squares from
            // calibration. A near-tied different piece still scores zero.
            let tolerance = self.variation.get(best_label).copied().unwrap_or(0.0);
            let absolute = (1.0 - (best_distance - tolerance).max(0.0) * 8.0).clamp(0.0, 1.0);
            let separation =
                ((second - best_distance) / (second * 0.4 + 0.000_001)).clamp(0.0, 1.0);
            confidence = confidence.min(absolute.min(separation));
            let board_index = screen_square(screen, white_bottom).to_usize();
            square_confidence[board_index] = absolute.min(separation);
            squares[board_index] = "KQRBNPkqrbnp".chars().nth(best_label);
            costs[board_index] = class;
        }
        Ok(Prediction {
            squares,
            costs,
            separation: self.separation,
            confidence,
            square_confidence,
            white_bottom,
            elapsed_ms: started.elapsed().as_secs_f32() * 1000.0,
            from_calibration: false,
        })
    }
    /// Orientation is resolved against legal continuity, not a color heuristic.
    pub fn predict_auto(&self, image: &RgbaImage, pos: &Chess) -> Result<Prediction, Error> {
        let a = self.predict(image, true)?;
        let mut b = a.clone();
        b.squares.reverse();
        b.square_confidence.reverse();
        b.costs.reverse();
        b.white_bottom = false;
        match (a.track(pos), b.track(pos)) {
            (Ok(_), Err(_)) => Ok(a),
            (Err(_), Ok(_)) => Ok(b),
            // Both fit: accept only a decisively better explanation.
            (Ok(x), Ok(y)) if x.cost * 2.0 + 0.05 < y.cost => Ok(a),
            (Ok(x), Ok(y)) if y.cost * 2.0 + 0.05 < x.cost => Ok(b),
            _ => Err(Error(
                "Orientation is ambiguous; select White/Black at bottom explicitly".into(),
            )),
        }
    }
}
fn feature_distance(a: &[f32], b: &[f32]) -> f32 {
    // Independent sums let the compiler vectorize the inner loop.
    let (a_chunks, a_tail) = a.as_chunks::<8>();
    let (b_chunks, b_tail) = b.as_chunks::<8>();
    let mut sums = [0.0f32; 8];
    for (a, b) in a_chunks.iter().zip(b_chunks) {
        for lane in 0..8 {
            sums[lane] += (a[lane] - b[lane]).abs();
        }
    }
    let tail = a_tail
        .iter()
        .zip(b_tail)
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>();
    (sums.into_iter().sum::<f32>() + tail) / a.len() as f32
}

fn validate_size(image: &RgbaImage) -> Result<(), Error> {
    let (w, h) = image.dimensions();
    if !(128..=8192).contains(&w)
        || !(128..=8192).contains(&h)
        || w.max(h) as f32 / w.min(h) as f32 > 1.15
    {
        return Err(crop_error());
    }
    Ok(())
}
fn crop_error() -> Error {
    Error(
        "Drag from one corner of the board to the opposite corner, including all 64 squares."
            .into(),
    )
}
fn is_square(image: &RgbaImage, bounds: [f32; 4]) -> bool {
    let w = bounds[2] * image.width() as f32;
    let h = bounds[3] * image.height() as f32;
    w.min(h) >= 120.0 && w.max(h) / w.min(h) <= 1.035
}
fn board_bounds(image: &RgbaImage) -> Result<[f32; 4], Error> {
    validate_size(image)?;
    let bounds = grid::bounds(image);
    if is_square(image, bounds) {
        Ok(bounds)
    } else if is_square(image, [0.0, 0.0, 1.0, 1.0]) {
        Ok([0.0, 0.0, 1.0, 1.0])
    } else {
        Err(crop_error())
    }
}
fn label_index(label: Option<char>) -> usize {
    label.and_then(|c| "KQRBNPkqrbnp".find(c)).unwrap_or(12)
}
pub fn screen_square(screen: usize, white_bottom: bool) -> Square {
    let file = screen % 8;
    let rank = 7 - screen / 8;
    Square::new(if white_bottom {
        rank * 8 + file
    } else {
        (7 - rank) * 8 + 7 - file
    } as u32)
}
fn features(image: &RgbaImage, index: usize, bounds: [f32; 4]) -> [f32; 1200] {
    let (iw, ih) = image.dimensions();
    let ox = (bounds[0] * iw as f32).round() as u32;
    let oy = (bounds[1] * ih as f32).round() as u32;
    let w = ((bounds[2] * iw as f32).round() as u32).min(iw - ox);
    let h = ((bounds[3] * ih as f32).round() as u32).min(ih - oy);
    let x = ox + (index % 8) as u32 * w / 8;
    let y = oy + (index / 8) as u32 * h / 8;
    let sw = w / 8;
    let sh = h / 8;
    let rim = [
        (0.08, 0.5),
        (0.92, 0.5),
        (0.25, 0.08),
        (0.75, 0.08),
        (0.08, 0.8),
        (0.92, 0.2),
        (0.25, 0.92),
        (0.75, 0.92),
    ]
    .map(|(dx, dy)| *image.get_pixel(x + (sw as f32 * dx) as u32, y + (sh as f32 * dy) as u32));
    let mut bg = [0f32; 3];
    for c in 0..3 {
        let mut values = rim.map(|p| p[c]);
        values.sort_unstable();
        bg[c] = f32::from(values[values.len() / 2]);
    }
    let mut f = [0.0; 1200];
    for row in 0..20 {
        for col in 0..20 {
            let px = x + ((col as f32 + 0.5) / 20.0 * sw as f32) as u32;
            let py = y + ((row as f32 + 0.5) / 20.0 * sh as f32) as u32;
            let p = image.get_pixel(px, py);
            let contrast = (0..3)
                .map(|c| (p[c] as f32 - bg[c]).abs())
                .fold(0.0f32, f32::max);
            let foreground = if (row < 4 && col < 4) || (row >= 17 && col >= 16) {
                0.0
            } else {
                ((contrast - 18.0) / 30.0).clamp(0.0, 1.0)
            };
            // Background-free color silhouettes transfer between square colors.
            // A soft mask retains antialiasing; absolute foreground color still
            // distinguishes the two armies without assuming their artwork.
            for c in 0..3 {
                f[(row * 20 + col) * 3 + c] = foreground * (0.4 + 0.6 * p[c] as f32 / 255.0);
            }
        }
    }
    f
}
pub fn encode_placement(squares: &[Option<char>; 64]) -> String {
    let mut s = String::new();
    for rank in (0..8).rev() {
        if rank < 7 {
            s.push('/');
        }
        let mut empty = 0;
        for file in 0..8 {
            if let Some(c) = squares[rank * 8 + file] {
                if empty > 0 {
                    s.push(char::from(b'0' + empty));
                    empty = 0;
                }
                s.push(c);
            } else {
                empty += 1;
            }
        }
        if empty > 0 {
            s.push(char::from(b'0' + empty));
        }
    }
    s
}

enum Job {
    Track(Arc<RgbaImage>, Chess, Option<bool>),
    Read(Arc<RgbaImage>, Option<bool>, Option<Box<Recognizer>>),
}
enum WorkerResult {
    Read(Box<Result<Prediction, Error>>),
    Track(Result<Track, Error>),
}
struct Mailbox {
    job: Mutex<Option<Job>>,
    wake: Condvar,
    stop: AtomicBool,
}
/// Single replaceable job; the UI and capture never wait for inference.
pub struct Worker {
    mail: Arc<Mailbox>,
    result: Arc<Mutex<Option<WorkerResult>>>,
    pub bank: Arc<Mutex<Recognizer>>,
}
impl Worker {
    pub fn new(bank: Recognizer) -> Self {
        Self::with_update_callback(bank, || {})
    }

    pub fn with_update_callback(bank: Recognizer, on_update: impl Fn() + Send + 'static) -> Self {
        let mail = Arc::new(Mailbox {
            job: Mutex::new(None),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let result = Arc::new(Mutex::new(None));
        let bank = Arc::new(Mutex::new(bank));
        let (m, r, b) = (mail.clone(), result.clone(), bank.clone());
        std::thread::spawn(move || {
            while !m.stop.load(Ordering::Relaxed) {
                let job = {
                    let Ok(mut slot) = m.job.lock() else {
                        break;
                    };
                    while slot.is_none() && !m.stop.load(Ordering::Relaxed) {
                        let Ok(next) = m.wake.wait(slot) else {
                            return;
                        };
                        slot = next;
                    }
                    slot.take()
                };
                let Some(job) = job else {
                    continue;
                };
                let bank = b
                    .lock()
                    .map_err(|_| Error("Recognizer state unavailable".into()));
                let result = match job {
                    Job::Read(image, orientation, saved) => WorkerResult::Read(Box::new(
                        bank.and_then(|b| b.read_best(&image, orientation, saved.as_deref())),
                    )),
                    Job::Track(image, pos, orientation) => {
                        WorkerResult::Track(bank.and_then(|b| {
                            match orientation {
                                Some(o) => b.predict(&image, o),
                                None => b.predict_auto(&image, &pos),
                            }?
                            .track(&pos)
                        }))
                    }
                };
                if let Ok(mut slot) = r.lock() {
                    *slot = Some(result);
                }
                on_update();
            }
        });
        Self { mail, result, bank }
    }
    pub fn submit_tracking(&self, image: Arc<RgbaImage>, pos: Chess, orientation: Option<bool>) {
        if let Ok(mut slot) = self.mail.job.lock() {
            *slot = Some(Job::Track(image, pos, orientation));
            self.mail.wake.notify_one();
        }
    }
    pub fn take(&self) -> Option<Result<Prediction, Error>> {
        match self.result.lock().ok()?.take()? {
            WorkerResult::Read(result) => Some(*result),
            WorkerResult::Track(_) => None,
        }
    }
    pub fn take_tracking(&self) -> Option<Result<Track, Error>> {
        match self.result.lock().ok()?.take()? {
            WorkerResult::Track(result) => Some(result),
            WorkerResult::Read(_) => None,
        }
    }
    pub fn submit_read(&self, image: Arc<RgbaImage>, white_bottom: bool) {
        self.submit_board_read(image, Some(white_bottom), None);
    }
    pub fn submit_board_read(
        &self,
        image: Arc<RgbaImage>,
        orientation: Option<bool>,
        saved: Option<Recognizer>,
    ) {
        if let Ok(mut slot) = self.mail.job.lock() {
            *slot = Some(Job::Read(image, orientation, saved.map(Box::new)));
            self.mail.wake.notify_one();
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.mail.stop.store(true, Ordering::Relaxed);
        self.mail.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_move_and_reply_preserve_history() {
        let start = Chess::default();
        let mut game = analyzer_chess::Game::default();
        game.play_uci("e2e4").unwrap();
        game.play_uci("e7e5").unwrap();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&start, false), &start, true)
            .unwrap();
        let p = bank
            .predict_auto(&render(&game.position, false), &start)
            .unwrap();
        assert!(p.confidence >= 0.92);
        assert_eq!(
            p.continuation(&start)
                .unwrap()
                .into_iter()
                .map(analyzer_chess::uci)
                .collect::<Vec<_>>(),
            ["e2e4", "e7e5"]
        );
        game.play_uci("g1f3").unwrap();
        let too_far = bank.predict(&render(&game.position, false), true).unwrap();
        assert!(too_far.continuation(&start).is_err());
    }
    #[test]
    fn padded_crop_follows_a_move() {
        let start = Chess::default();
        let mut next = start.clone();
        next.play_unchecked(analyzer_chess::parse_move(&start, "e2e4").unwrap());
        let pad = |board: &RgbaImage| {
            let mut frame = RgbaImage::from_pixel(268, 270, image::Rgba([25, 31, 40, 255]));
            image::imageops::replace(&mut frame, board, 5, 6);
            frame
        };
        let mut bank = Recognizer::default();
        bank.calibrate(&pad(&render(&start, false)), &start, true)
            .unwrap();
        let p = bank.predict(&pad(&render(&next, false)), true).unwrap();
        assert_eq!(p.placement(), placement(&next));
        assert!(p.confidence >= 0.92);
    }
    #[test]
    fn ambiguous_artwork_stays_low_confidence() {
        let image = RgbaImage::from_pixel(256, 256, image::Rgba([80, 80, 80, 255]));
        let mut bank = Recognizer::default();
        bank.calibrate(&image, &Chess::default(), true).unwrap();
        assert!(bank.predict(&image, true).unwrap().confidence < 0.1);
    }
    fn render(pos: &Chess, flip: bool) -> RgbaImage {
        let mut img = RgbaImage::new(256, 256);
        for i in 0..64 {
            let sq = screen_square(i, !flip);
            let piece = pos.board().piece_at(sq).map(|p| p.char());
            for y in 0..32 {
                for x in 0..32 {
                    let bg = if (i / 8 + i % 8) % 2 == 0 { 180 } else { 80 };
                    let mut v = [bg, bg, bg, 255];
                    if let Some(c) = piece {
                        let n = "PNBRQKpnbrqk".find(c).unwrap() as u32 + 1;
                        if x > 5 && x < 26 && y > 5 && y < 26 && ((x + y * n) % 17 < n) {
                            v = [240, 20 + (n * 15) as u8, 40, 255];
                        }
                    }
                    img.put_pixel(
                        (i % 8) as u32 * 32 + x,
                        (i / 8) as u32 * 32 + y,
                        image::Rgba(v),
                    );
                }
            }
        }
        img
    }
    #[test]
    fn calibration_and_legal_transition() {
        let mut bank = Recognizer::default();
        let p = Chess::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let mut next = p.clone();
        let m = analyzer_chess::parse_move(&p, "e2e4").unwrap();
        next.play_unchecked(m);
        let prediction = bank.predict(&render(&next, false), true).unwrap();
        assert_eq!(prediction.placement(), placement(&next));
        assert_eq!(prediction.transition(&p).unwrap(), Some(m));
        assert!(prediction.confidence > 0.92);
    }
    #[test]
    fn orientation() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        assert!(
            !bank
                .predict_auto(&render(&p, true), &p)
                .unwrap()
                .white_bottom
        );
    }
    #[test]
    fn resizing_and_square_backgrounds() {
        let p = Chess::default();
        let image = render(&p, false);
        let mut bank = Recognizer::default();
        bank.calibrate(&image, &p, true).unwrap();
        let mut changed = image.clone();
        for pixel in changed.pixels_mut() {
            if pixel[0] == pixel[1] && pixel[1] == pixel[2] {
                let bg = if pixel[0] == 180 { 120 } else { 40 };
                *pixel = image::Rgba([bg, bg, bg, 255]);
            }
        }
        let resized =
            image::imageops::resize(&changed, 512, 512, image::imageops::FilterType::Nearest);
        let predicted = bank.predict(&resized, true).unwrap();
        assert_eq!(predicted.placement(), placement(&p));
        assert!(predicted.confidence > 0.92);
    }
    #[test]
    fn rejects_bad_crop_and_missing_training() {
        let bank = Recognizer::default();
        assert!(bank.predict(&RgbaImage::new(32, 100), true).is_err());
        assert!(bank.predict(&RgbaImage::new(256, 256), true).is_err());
    }
    /// Paint an opaque blob (an arrow head, cursor or overlay) over a square.
    fn occlude(img: &mut RgbaImage, screen: usize) {
        let (x0, y0) = ((screen % 8) as u32 * 32, (screen / 8) as u32 * 32);
        for y in 4..28 {
            for x in 4..28 {
                img.put_pixel(x0 + x, y0 + y, image::Rgba([30, 160, 230, 255]));
            }
        }
    }
    #[test]
    fn tracking_tolerates_occluded_squares() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let m = analyzer_chess::parse_move(&p, "g1f3").unwrap();
        let mut next = p.clone();
        next.play_unchecked(m);
        let mut frame = render(&next, false);
        // Two unrelated squares obscured: a1 rook (screen 56) and empty d5 (27).
        occlude(&mut frame, 56);
        occlude(&mut frame, 27);
        let prediction = bank.predict(&frame, true).unwrap();
        assert!(prediction.confidence < 0.5, "per-square match should drop");
        let track = prediction.track(&p).unwrap();
        assert_eq!(track.moves, vec![m]);
        assert_eq!(track.placement, placement(&next));
        assert_eq!(track.outliers, 2);
        assert!(track.confidence > 0.92, "{}", track.confidence);
    }
    #[test]
    fn tracking_move_and_reply_and_static() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let still = bank
            .predict(&render(&p, false), true)
            .unwrap()
            .track(&p)
            .unwrap();
        assert!(still.moves.is_empty());
        let a = analyzer_chess::parse_move(&p, "d2d4").unwrap();
        let mut next = p.clone();
        next.play_unchecked(a);
        let b = analyzer_chess::parse_move(&next, "g8f6").unwrap();
        next.play_unchecked(b);
        let mut frame = render(&next, false);
        occlude(&mut frame, 7);
        let track = bank.predict(&frame, true).unwrap().track(&p).unwrap();
        assert_eq!(track.moves, vec![a, b]);
        assert!(track.confidence > 0.92, "{}", track.confidence);
    }
    #[test]
    fn tracking_ignores_large_learned_variation() {
        // Themes with in-square coordinates and highlights push the learned
        // same-piece variation to its cap; tracking must still separate moves.
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        bank.variation = vec![0.08; 13];
        let a = analyzer_chess::parse_move(&p, "d2d4").unwrap();
        let mut next = p.clone();
        next.play_unchecked(a);
        let b = analyzer_chess::parse_move(&next, "c7c6").unwrap();
        next.play_unchecked(b);
        let track = bank
            .predict(&render(&next, false), true)
            .unwrap()
            .track(&p)
            .unwrap();
        assert_eq!(track.moves, vec![a, b]);
        assert!(track.confidence > 0.92, "{}", track.confidence);
    }
    #[test]
    fn tracking_does_not_guess_hidden_moves() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let m = analyzer_chess::parse_move(&p, "g1f3").unwrap();
        let mut next = p.clone();
        next.play_unchecked(m);
        let mut frame = render(&next, false);
        // g1, f3 and h3 hidden: no move, Nf3 and Nh3 are indistinguishable.
        for screen in [62, 45, 47] {
            occlude(&mut frame, screen);
        }
        let verdict = bank.predict(&frame, true).unwrap().track(&p);
        assert!(verdict.is_err() || verdict.unwrap().confidence < 0.75);
    }
    #[test]
    fn tracking_rejects_nonlegal_jump() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let other = analyzer_chess::parse_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        assert!(
            bank.predict(&render(&other, false), true)
                .unwrap()
                .track(&p)
                .is_err()
        );
    }
    #[test]
    fn rejects_nonlegal_jump() {
        let p = Chess::default();
        let mut bank = Recognizer::default();
        bank.calibrate(&render(&p, false), &p, true).unwrap();
        let other = analyzer_chess::parse_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        assert!(
            bank.predict(&render(&other, false), true)
                .unwrap()
                .transition(&p)
                .is_err()
        );
    }
}
