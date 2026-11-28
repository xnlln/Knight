//! Validated standard-chess positions. Every external FEN passes through here.
pub use shakmaty::{
    Board, CastlingMode, Chess, Color, EnPassantMode, Move, Piece, Position, Role, Square,
};
use shakmaty::{File, FromSetup, fen::Fen, san::SanPlus, uci::UciMove};
mod pgn;
pub use pgn::import_pgn;

#[derive(Debug, thiserror::Error)]
#[error("Invalid chess position or move: {0}")]
pub struct Error(pub String);
pub fn parse_fen(input: &str) -> Result<Chess, Error> {
    if input.len() > 256 || input.split_whitespace().count() != 6 {
        return Err(Error(
            "FEN must have exactly six fields (maximum 256 bytes)".into(),
        ));
    }
    input
        .parse::<Fen>()
        .map_err(|e| Error(e.to_string()))?
        .into_position(CastlingMode::Standard)
        .map_err(|e| Error(e.to_string()))
}
pub fn fen(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}
pub fn placement(pos: &Chess) -> String {
    fen(pos).split_whitespace().next().unwrap_or("").to_owned()
}
pub fn uci(m: Move) -> String {
    UciMove::from_move(m, CastlingMode::Standard).to_string()
}
pub fn parse_move(pos: &Chess, text: &str) -> Result<Move, Error> {
    text.parse::<UciMove>()
        .map_err(|e| Error(e.to_string()))?
        .to_move(pos)
        .map_err(|e| Error(e.to_string()))
}
pub fn pv_san(start: &Chess, moves: &[String]) -> String {
    let mut pos = start.clone();
    let mut san = Vec::new();
    for text in moves {
        let Ok(m) = parse_move(&pos, text) else {
            break;
        };
        san.push(SanPlus::from_move(pos.clone(), m).to_string());
        pos.play_unchecked(m);
    }
    san.join(" ")
}
pub fn destination(m: Move) -> Square {
    if let Move::Castle { king, rook } = m {
        castling_destinations(king, rook).0
    } else {
        m.to()
    }
}

pub fn castling_destinations(king: Square, rook: Square) -> (Square, Square) {
    let (king_file, rook_file) = if rook.file() > king.file() {
        (File::G, File::F)
    } else {
        (File::C, File::D)
    };
    let rank = king.rank();
    (
        Square::from_coords(king_file, rank),
        Square::from_coords(rook_file, rank),
    )
}

#[derive(Clone)]
pub struct Entry {
    pub san: String,
    pub uci: String,
    pub before: String,
    pub after: String,
}
#[derive(Clone)]
pub struct Game {
    pub position: Chess,
    pub initial: String,
    pub moves: Vec<Entry>,
    keys: Vec<String>,
    // Only used by capture to recognize otherwise unrecorded castling rights.
    tracking_position: Option<Chess>,
}
impl Default for Game {
    fn default() -> Self {
        Self::from_position(Chess::default())
    }
}
impl Game {
    pub fn from_position(position: Chess) -> Self {
        let initial = fen(&position);
        let key = repetition_key(&position);
        Self {
            position,
            initial,
            moves: Vec::new(),
            keys: vec![key],
            tracking_position: None,
        }
    }
    pub fn from_observed_position(position: Chess) -> Self {
        let possible = with_possible_castling(&position);
        let mut game = Self::from_position(position);
        if possible.castles().castling_rights() != game.position.castles().castling_rights() {
            game.tracking_position = Some(possible);
        }
        game
    }
    pub fn tracking_position(&self) -> &Chess {
        self.tracking_position.as_ref().unwrap_or(&self.position)
    }
    pub fn set_fen(&mut self, text: &str) -> Result<(), Error> {
        *self = Self::from_position(parse_fen(text)?);
        Ok(())
    }
    pub fn play_uci(&mut self, text: &str) -> Result<(), Error> {
        let m = parse_move(&self.position, text)?;
        self.play(m)
    }
    pub fn play(&mut self, m: Move) -> Result<(), Error> {
        if !self.position.is_legal(m) {
            return Err(Error("Illegal move".into()));
        }
        let before = fen(&self.position);
        let san = SanPlus::from_move(self.position.clone(), m).to_string();
        self.position.play_unchecked(m);
        if let Some(possible) = &mut self.tracking_position {
            possible.play_unchecked(m);
        }
        self.moves.push(Entry {
            san,
            uci: uci(m),
            before,
            after: fen(&self.position),
        });
        self.keys.push(repetition_key(&self.position));
        Ok(())
    }
    pub fn play_captured(&mut self, m: Move) -> Result<(), Error> {
        if let Move::Castle { rook, .. } = m
            && !self.position.castles().castling_rights().contains(rook)
            && self
                .tracking_position
                .as_ref()
                .is_some_and(|p| p.is_legal(m))
        {
            // The castle establishes this one historical right. Replay from
            // the corrected FEN so Undo, PGN and shared snapshots remain legal.
            let mut setup = parse_fen(&self.initial)?.to_setup(EnPassantMode::Always);
            setup.castling_rights.add(rook);
            let initial = Chess::from_setup(setup, CastlingMode::Standard)
                .map_err(|e| Error(e.to_string()))?;
            let mut replay = Self::from_observed_position(initial);
            for entry in &self.moves {
                replay.play_uci(&entry.uci)?;
            }
            replay.play(m)?;
            *self = replay;
            return Ok(());
        }
        self.play(m)
    }
    pub fn undo(&mut self) -> Result<(), Error> {
        if let Some(e) = self.moves.last() {
            let previous = parse_fen(&e.before)?;
            if self.tracking_position.is_some() {
                let mut possible = with_possible_castling(&parse_fen(&self.initial)?);
                for entry in &self.moves[..self.moves.len() - 1] {
                    let m = parse_move(&possible, &entry.uci)?;
                    possible.play_unchecked(m);
                }
                self.tracking_position = Some(possible);
            }
            self.position = previous;
            self.moves.pop();
            self.keys.pop();
        }
        Ok(())
    }
    pub fn status(&self) -> String {
        if self.position.is_checkmate() {
            return "Checkmate".into();
        }
        if self.position.is_stalemate() {
            return "Stalemate · draw".into();
        }
        if self.position.is_insufficient_material() {
            return "Draw · insufficient material".into();
        }
        let key = repetition_key(&self.position);
        let repeats = self.keys.iter().filter(|s| **s == key).count();
        if repeats >= 5 {
            return "Draw · fivefold repetition".into();
        }
        if self.position.halfmoves() >= 150 {
            return "Draw · 75-move rule".into();
        }
        if repeats >= 3 {
            return "Threefold repetition · draw claim available".into();
        }
        if self.position.halfmoves() >= 100 {
            return "50-move rule · draw claim available".into();
        }
        format!(
            "{} to move{}",
            if self.position.turn() == Color::White {
                "White"
            } else {
                "Black"
            },
            if self.position.is_check() {
                " · CHECK"
            } else {
                ""
            }
        )
    }
    pub fn pgn(&self) -> String {
        let mut text = format!(
            "[Event \"Knight local analysis\"]\n[SetUp \"1\"]\n[FEN \"{}\"]\n[Result \"*\"]\n\n",
            self.initial
        );
        for e in &self.moves {
            if let Ok(p) = parse_fen(&e.before) {
                if p.turn() == Color::White {
                    text.push_str(&format!("{}. ", p.fullmoves()));
                } else if text.ends_with("\n\n") {
                    text.push_str(&format!("{}... ", p.fullmoves()));
                }
            }
            text.push_str(&e.san);
            text.push(' ');
        }
        text.push('*');
        text
    }
}

fn with_possible_castling(position: &Chess) -> Chess {
    let mut setup = position.to_setup(EnPassantMode::Always);
    for color in [Color::White, Color::Black] {
        let rank = color.backrank();
        if setup.board.piece_at(Square::from_coords(File::E, rank)) != Some(Role::King.of(color)) {
            continue;
        }
        for file in [File::A, File::H] {
            let rook = Square::from_coords(file, rank);
            if setup.board.piece_at(rook) == Some(Role::Rook.of(color)) {
                setup.castling_rights.add(rook);
            }
        }
    }
    Chess::from_setup(setup, CastlingMode::Standard).unwrap_or_else(|_| position.clone())
}

fn repetition_key(pos: &Chess) -> String {
    fen(pos)
        .split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fen_validation() {
        assert!(parse_fen(&fen(&Chess::default())).is_ok());
        assert!(parse_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err());
        assert!(parse_fen("startpos").is_err());
    }
    #[test]
    fn legal_and_illegal() {
        let mut g = Game::default();
        assert!(g.play_uci("e2e5").is_err());
        g.play_uci("e2e4").unwrap();
        assert_eq!(g.moves[0].san, "e4");
        g.undo().unwrap();
        assert_eq!(g.position, Chess::default());
    }
    #[test]
    fn castling() {
        let mut g = Game::from_position(parse_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap());
        g.play_uci("e1g1").unwrap();
        assert_eq!(
            g.position.board().piece_at(Square::F1).unwrap().role,
            Role::Rook
        );
        assert_eq!(g.moves[0].san, "O-O");
    }
    #[test]
    fn observed_castle_repairs_only_the_confirmed_right_and_replays_history() {
        let position = parse_fen("r3k2r/ppp2ppp/8/8/8/8/PPP2PPP/R3K2R w - - 0 1").unwrap();
        for (uci, san, right) in [("e8g8", "O-O", "k"), ("e8c8", "O-O-O", "q")] {
            let mut game = Game::from_observed_position(position.clone());
            game.play_uci("b2b3").unwrap();
            assert!(parse_move(&game.position, uci).is_err());
            let castle = parse_move(game.tracking_position(), uci).unwrap();
            game.play_captured(castle).unwrap();
            assert_eq!(game.moves[1].san, san);
            assert_eq!(game.initial.split_whitespace().nth(2), Some(right));
            assert_eq!(game.moves[1].before.split_whitespace().nth(2), Some(right));
            assert_eq!(
                fen(&import_pgn(&game.pgn()).unwrap().position),
                fen(&game.position)
            );
            game.undo().unwrap();
            assert!(parse_move(&game.position, uci).is_ok());
        }
    }
    #[test]
    fn known_or_lost_castling_rights_are_not_restored() {
        let position = parse_fen("r3k2r/ppp2ppp/8/8/8/8/PPP2PPP/R3K2R b - - 0 1").unwrap();
        let mut observed = Game::from_observed_position(position.clone());
        let castle = parse_move(observed.tracking_position(), "e8g8").unwrap();
        let mut known = Game::from_position(position);
        assert!(known.play_captured(castle).is_err());
        for played in ["h8g8", "b2b3", "g8h8", "b3b4"] {
            observed.play_uci(played).unwrap();
        }
        assert!(observed.play_captured(castle).is_err());
        assert!(parse_move(observed.tracking_position(), "e8c8").is_ok());
        for _ in 0..4 {
            observed.undo().unwrap();
        }
        assert!(parse_move(observed.tracking_position(), "e8g8").is_ok());
    }
    #[test]
    fn en_passant() {
        let mut g = Game::from_position(parse_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap());
        g.play_uci("e5d6").unwrap();
        assert!(g.position.board().piece_at(Square::D5).is_none());
    }
    #[test]
    fn underpromotion() {
        let mut g = Game::from_position(parse_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap());
        assert!(g.play_uci("a7a8").is_err());
        g.play_uci("a7a8n").unwrap();
        assert_eq!(
            g.position.board().piece_at(Square::A8).unwrap().role,
            Role::Knight
        );
    }
    #[test]
    fn mate_stalemate() {
        assert!(
            parse_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1")
                .unwrap()
                .is_checkmate()
        );
        assert!(
            parse_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1")
                .unwrap()
                .is_stalemate()
        );
    }
    #[test]
    fn repetition() {
        let mut g = Game::default();
        for _ in 0..2 {
            for m in ["g1f3", "g8f6", "f3g1", "f6g8"] {
                g.play_uci(m).unwrap();
            }
        }
        assert!(g.status().contains("Threefold"));
    }
    #[test]
    fn san_pv_stops_at_invalid() {
        assert_eq!(
            pv_san(
                &Chess::default(),
                &["e2e4".into(), "e7e5".into(), "bad".into()]
            ),
            "e4 e5"
        );
    }
}
