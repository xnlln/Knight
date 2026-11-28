use super::*;
/// Import a single game's SAN mainline, including FEN starts, comments and RAVs.
/// Variations are deliberately ignored. Invalid or truncated input is rejected.
pub fn import_pgn(input: &str) -> Result<Game, Error> {
    if input.len() > 1_000_000 {
        return Err(Error("PGN exceeds 1 MB".into()));
    }
    let mut start = Chess::default();
    let mut body = String::new();
    for line in input.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if !line.ends_with(']') {
                return Err(Error("Unclosed PGN tag".into()));
            }
            if line.starts_with("[FEN ") {
                let first = line
                    .find('"')
                    .ok_or_else(|| Error("Invalid FEN tag".into()))?;
                let last = line
                    .rfind('"')
                    .ok_or_else(|| Error("Invalid FEN tag".into()))?;
                if last <= first {
                    return Err(Error("Invalid FEN tag".into()));
                }
                start = parse_fen(&line[first + 1..last])?;
            }
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    let mut main = String::new();
    let mut comment = false;
    let mut semicolon = false;
    let mut variation = 0u32;
    for c in body.chars() {
        if semicolon {
            if c == '\n' {
                semicolon = false;
                main.push(' ');
            }
            continue;
        }
        if comment {
            if c == '}' {
                comment = false;
                main.push(' ');
            }
            continue;
        }
        match c {
            '{' => {
                comment = true;
                main.push(' ');
            }
            ';' => semicolon = true,
            '(' => {
                variation = variation
                    .checked_add(1)
                    .ok_or_else(|| Error("PGN nesting overflow".into()))?;
                main.push(' ');
            }
            ')' => {
                variation = variation
                    .checked_sub(1)
                    .ok_or_else(|| Error("Unmatched PGN variation".into()))?;
                main.push(' ');
            }
            _ if variation == 0 => main.push(c),
            _ => {}
        }
    }
    if comment || variation > 0 {
        return Err(Error("Unclosed PGN comment or variation".into()));
    }
    let mut game = Game::from_position(start);
    let mut ended = false;
    for token in main.split_whitespace() {
        let token = token
            .rsplit('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(['!', '?']);
        if token.is_empty() || token.starts_with('$') || token == "e.p." {
            continue;
        }
        if ["1-0", "0-1", "1/2-1/2", "*"].contains(&token) {
            ended = true;
            continue;
        }
        if ended {
            return Err(Error(
                "Multiple games or moves after result are not supported".into(),
            ));
        }
        if game.moves.len() >= 2048 {
            return Err(Error("PGN exceeds 2048 plies".into()));
        }
        let san = token.replace('0', "O");
        let parsed = san
            .parse::<shakmaty::san::San>()
            .map_err(|e| Error(format!("SAN {token}: {e}")))?;
        let m = parsed
            .to_move(&game.position)
            .map_err(|e| Error(format!("SAN {token}: {e}")))?;
        game.play(m)?;
    }
    Ok(game)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotated_mainline() {
        let g = import_pgn(
            "[Event \"Test\"]\n\n1.e4 {hello} e5 2. Nf3 (2. Bc4 Nc6) Nc6 $1 3. Bb5!? a6 1-0",
        )
        .unwrap();
        assert_eq!(g.moves.len(), 6);
        assert_eq!(g.moves[4].san, "Bb5");
        assert_eq!(import_pgn(&g.pgn()).unwrap().position, g.position);
    }
    #[test]
    fn fen_black_start() {
        let g = import_pgn("[FEN \"4k3/8/8/8/8/8/8/4K3 b - - 0 14\"]\n14... Kd7 *").unwrap();
        assert_eq!(g.moves[0].san, "Kd7");
    }
    #[test]
    fn reject_truncated_and_illegal() {
        for text in ["1. e4 {bad", "1. e5 *", "1. e4 (e5", "1. e4 * 1. d4"] {
            assert!(import_pgn(text).is_err());
        }
    }
}
