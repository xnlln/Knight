//! Legal, position-bound visual hints. A PV for another FEN is never painted.
use analyzer_chess::{
    Chess, Color, Move, Piece, Position, Role, Square, destination, fen, parse_move,
};
use analyzer_engine::{Info, State};
use egui::{Pos2, Rect, Vec2};

pub(crate) struct MoveHint {
    pub from: Square,
    pub to: Square,
    pub arrival: Piece,
    pub knight: bool,
    pub instruction: String,
}

pub(crate) fn primary_line(state: &State) -> Option<&Info> {
    state
        .candidates
        .iter()
        .find(|line| line.multipv == 1 && (!state.searching || (line.depth >= 6 && !line.bound)))
}

pub(crate) fn best_hint(pos: &Chess, state: &State, cached: Option<&Info>) -> Option<MoveHint> {
    let info = if state.fen == fen(pos) {
        primary_line(state).or(cached)
    } else {
        cached
    }?;
    let m = parse_move(pos, info.pv.first()?).ok()?;
    let from = m.from()?;
    let to = destination(m);
    let piece = pos.board().piece_at(from)?;
    let color = if piece.color == Color::White {
        "White"
    } else {
        "Black"
    };
    let name = role_name(piece.role);
    let mut instruction = format!("{color} {name}: {from} to {to}");
    if let Move::Castle { king, rook } = m {
        let file = if rook.file() > king.file() { 5 } else { 3 };
        let rook_to = Square::new(king.rank().to_u32() * 8 + file);
        instruction = format!("Castle: king {from} to {to}, rook {rook} to {rook_to}");
    } else if matches!(m, Move::EnPassant { .. }) {
        instruction.push_str(" · captures en passant");
    } else if m.is_capture() {
        instruction.push_str(" · capture");
    }
    if let Some(role) = m.promotion() {
        instruction.push_str(&format!(" · promote to {}", role_name(role)));
    }
    Some(MoveHint {
        from,
        to,
        arrival: Piece {
            color: piece.color,
            role: m.promotion().unwrap_or(piece.role),
        },
        knight: piece.role == Role::Knight,
        instruction,
    })
}
fn role_name(role: Role) -> &'static str {
    match role {
        Role::Pawn => "pawn",
        Role::Knight => "knight",
        Role::Bishop => "bishop",
        Role::Rook => "rook",
        Role::Queen => "queen",
        Role::King => "king",
    }
}

pub(crate) fn square_rect(board: Rect, square: Square, flipped: bool) -> Rect {
    let unit = board.width() / 8.0;
    let file = square.file().to_u32();
    let rank = square.rank().to_u32();
    let (col, row) = if flipped {
        (7 - file, rank)
    } else {
        (file, 7 - rank)
    };
    Rect::from_min_size(
        board.min + egui::vec2(col as f32 * unit, row as f32 * unit),
        Vec2::splat(unit),
    )
}
/// Knights use an L-shaped path so the picture agrees with their movement rule.
pub(crate) fn arrow_path(from: Pos2, to: Pos2, knight: bool) -> Vec<Pos2> {
    if knight {
        if (to.y - from.y).abs() > (to.x - from.x).abs() {
            vec![from, Pos2::new(from.x, to.y), to]
        } else {
            vec![from, Pos2::new(to.x, from.y), to]
        }
    } else {
        vec![from, to]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_chess::{Game, parse_fen};
    fn state(pos: &Chess, m: &str) -> State {
        State {
            fen: fen(pos),
            candidates: vec![Info {
                multipv: 1,
                pv: vec![m.into()],
                ..Info::default()
            }],
            ..State::default()
        }
    }
    #[test]
    fn black_knight_is_explained_and_drawn_on_correct_squares() {
        let mut g = Game::default();
        for m in ["e2e4", "e7e5", "f2f3"] {
            g.play_uci(m).unwrap();
        }
        let h = best_hint(&g.position, &state(&g.position, "g8f6"), None).unwrap();
        assert_eq!(h.instruction, "Black knight: g8 to f6");
        assert_eq!(h.from, Square::G8);
        assert_eq!(h.to, Square::F6);
        assert!(h.knight);
        let board = Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.0));
        assert_eq!(
            square_rect(board, h.from, false).center(),
            Pos2::new(390.0, 30.0)
        );
        assert_eq!(
            square_rect(board, h.to, false).center(),
            Pos2::new(330.0, 150.0)
        );
        assert_eq!(
            square_rect(board, h.to, true).center(),
            Pos2::new(150.0, 330.0)
        );
        assert_eq!(
            arrow_path(Pos2::new(390.0, 30.0), Pos2::new(330.0, 150.0), true),
            vec![
                Pos2::new(390.0, 30.0),
                Pos2::new(390.0, 150.0),
                Pos2::new(330.0, 150.0)
            ]
        );
    }
    #[test]
    fn stale_illegal_and_empty_lines_never_show_hints() {
        let pos = Chess::default();
        let mut s = state(&pos, "e2e4");
        s.fen = "different position".into();
        assert!(best_hint(&pos, &s, None).is_none());
        assert!(best_hint(&pos, &state(&pos, "e2e5"), None).is_none());
        assert!(best_hint(&pos, &State::default(), None).is_none());
        let mut stale = state(&pos, "e2e4");
        stale.candidates[0].pv.clear();
        assert!(best_hint(&pos, &stale, None).is_none());
    }
    #[test]
    fn castling_promotion_and_capture_are_described() {
        let p = parse_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let h = best_hint(&p, &state(&p, "e1g1"), None).unwrap();
        assert_eq!(h.to, Square::G1);
        assert!(h.instruction.contains("rook h1 to f1"));
        let p = parse_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let h = best_hint(&p, &state(&p, "a7a8n"), None).unwrap();
        assert_eq!(h.arrival.role, Role::Knight);
        assert!(h.instruction.contains("promote to knight"));
        let p = parse_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
        assert!(
            best_hint(&p, &state(&p, "e5d6"), None)
                .unwrap()
                .instruction
                .contains("en passant")
        );
    }
    #[test]
    fn primary_candidate_is_used_instead_of_weaker_training_move() {
        let p = Chess::default();
        let mut s = state(&p, "e2e4");
        s.bestmove = Some("a2a3".into());
        assert_eq!(best_hint(&p, &s, None).unwrap().from, Square::E2);
    }

    #[test]
    fn live_hint_waits_for_an_early_exact_line() {
        let pos = Chess::default();
        let mut s = state(&pos, "e2e4");
        s.searching = true;
        s.candidates[0].depth = 5;
        assert!(best_hint(&pos, &s, None).is_none());
        s.candidates[0].depth = 6;
        s.candidates[0].bound = true;
        assert!(best_hint(&pos, &s, None).is_none());
        s.candidates[0].bound = false;
        assert_eq!(best_hint(&pos, &s, None).unwrap().to, Square::E4);
        s.candidates[0].depth = 1;
        s.searching = false;
        assert!(best_hint(&pos, &s, None).is_some());
    }
}
