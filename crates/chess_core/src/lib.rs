//! Validated standard-chess positions. Every external FEN passes through here.
pub use shakmaty::{
    Board, CastlingMode, Chess, Color, EnPassantMode, Move, Piece, Position, Role, Square,
};
use shakmaty::{fen::Fen, san::SanPlus, uci::UciMove};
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
        Square::from_coords(
            if rook.file() > king.file() {
                shakmaty::File::G
            } else {
                shakmaty::File::C
            },
            king.rank(),
        )
    } else {
        m.to()
    }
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
        }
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
        self.moves.push(Entry {
            san,
            uci: uci(m),
            before,
            after: fen(&self.position),
        });
        self.keys.push(repetition_key(&self.position));
        Ok(())
    }
    pub fn undo(&mut self) -> Result<(), Error> {
        if let Some(e) = self.moves.pop() {
            self.position = parse_fen(&e.before)?;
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
