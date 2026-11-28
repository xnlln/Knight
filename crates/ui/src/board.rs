use crate::AnalyzerApp;
use analyzer_chess::{Color, Piece, Position, Role, Square, destination};
use egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};

impl AnalyzerApp {
    pub(crate) fn board_ui(&mut self, ui: &mut egui::Ui, size: f32) {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click_and_drag());
        let unit = size / 8.0;
        let painter = ui.painter();
        let legal = self
            .selected
            .map(|s| {
                self.game
                    .position
                    .legal_moves()
                    .into_iter()
                    .filter(|m| m.from() == Some(s))
                    .map(destination)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let last = self.game.moves.last().and_then(|e| {
            analyzer_chess::parse_fen(&e.before)
                .ok()
                .and_then(|p| analyzer_chess::parse_move(&p, &e.uci).ok())
        });
        let dragged = response.dragged() && self.selected.is_some();
        let hint = if self.settings.show_best_move && !dragged {
            crate::hints::best_hint(
                &self.game.position,
                &self.engine_state,
                self.evaluations
                    .get(&analyzer_chess::fen(&self.game.position)),
            )
        } else {
            None
        };
        for row in 0..8 {
            for col in 0..8 {
                let screen = row * 8 + col;
                let sq = analyzer_recognition::screen_square(screen, !self.flipped);
                let cell = Rect::from_min_size(
                    rect.min + egui::vec2(col as f32 * unit, row as f32 * unit),
                    Vec2::splat(unit),
                );
                let mut color = if (row + col) % 2 == 0 {
                    Color32::from_rgb(218, 226, 222)
                } else {
                    Color32::from_rgb(112, 139, 133)
                };
                if last.is_some_and(|m| m.from() == Some(sq) || destination(m) == sq) {
                    color = if (row + col) % 2 == 0 {
                        Color32::from_rgb(205, 205, 139)
                    } else {
                        Color32::from_rgb(155, 170, 104)
                    };
                }
                if self.selected == Some(sq) {
                    color = Color32::from_rgb(99, 173, 147);
                }
                painter.rect_filled(
                    cell,
                    egui::CornerRadius {
                        nw: if row == 0 && col == 0 { 10 } else { 0 },
                        ne: if row == 0 && col == 7 { 10 } else { 0 },
                        sw: if row == 7 && col == 0 { 10 } else { 0 },
                        se: if row == 7 && col == 7 { 10 } else { 0 },
                    },
                    color,
                );
                if let Some(piece) = self.game.position.board().piece_at(sq) {
                    if piece.role == Role::King
                        && piece.color == self.game.position.turn()
                        && self.game.position.is_check()
                    {
                        painter.rect_filled(cell.shrink(2.0), 4.0, Color32::from_rgb(182, 76, 76));
                    }
                    if !(dragged && self.selected == Some(sq)) {
                        if hint.as_ref().is_some_and(|h| h.to == sq) {
                            let mut faded = painter.clone();
                            faded.multiply_opacity(0.20);
                            draw_piece(&faded, cell, piece);
                        } else {
                            draw_piece(painter, cell, piece);
                        }
                    }
                }
                if legal.contains(&sq) {
                    painter.circle_filled(
                        cell.center(),
                        unit * 0.10,
                        Color32::from_black_alpha(85),
                    );
                }
                let coordinate = if (row + col) % 2 == 0 {
                    Color32::from_rgb(65, 91, 85)
                } else {
                    Color32::from_rgb(238, 244, 240)
                };
                if row == 7 {
                    painter.text(
                        cell.right_bottom() - egui::vec2(5.0, 4.0),
                        egui::Align2::RIGHT_BOTTOM,
                        sq.file().char(),
                        egui::FontId::monospace(10.0),
                        coordinate,
                    );
                }
                if col == 0 {
                    painter.text(
                        cell.left_top() + egui::vec2(5.0, 4.0),
                        egui::Align2::LEFT_TOP,
                        sq.rank().char(),
                        egui::FontId::monospace(10.0),
                        coordinate,
                    );
                }
            }
        }
        if let Some(hint) = hint {
            let red = Color32::from_rgb(238, 75, 85);
            let from = crate::hints::square_rect(rect, hint.from, self.flipped);
            let to = crate::hints::square_rect(rect, hint.to, self.flipped);
            for cell in [from, to] {
                painter.rect_stroke(
                    cell.shrink(3.0),
                    3.0,
                    Stroke::new((unit * 0.045).max(2.0), red),
                    egui::StrokeKind::Inside,
                );
            }
            let mut path = crate::hints::arrow_path(from.center(), to.center(), hint.knight);
            let first = (path[1] - path[0]).normalized();
            let n = path.len();
            let last = (path[n - 1] - path[n - 2]).normalized();
            path[0] += first * unit * 0.28;
            path[n - 1] -= last * unit * 0.30;
            // A light border keeps the red guide readable on either square color.
            painter.line(
                path.clone(),
                Stroke::new(unit * 0.105, Color32::from_white_alpha(185)),
            );
            painter.line(path.clone(), Stroke::new(unit * 0.065, red));
            let tip = path[n - 1];
            let base = tip - last * unit * 0.18;
            let side = Vec2::new(-last.y, last.x) * unit * 0.10;
            painter.add(Shape::convex_polygon(
                vec![tip, base + side, base - side],
                red,
                Stroke::NONE,
            ));
            paint_piece(painter, to.shrink(unit * 0.06), hint.arrival, true);
        }
        if dragged
            && let (Some(pointer), Some(sq)) = (response.interact_pointer_pos(), self.selected)
            && let Some(piece) = self.game.position.board().piece_at(sq)
        {
            draw_piece(
                painter,
                Rect::from_center_size(pointer, Vec2::splat(unit)),
                piece,
            );
        }
        let flipped = self.flipped;
        let pointer_square = |p: Pos2| -> Option<Square> {
            if !rect.contains(p) {
                return None;
            }
            let col = ((p.x - rect.left()) / unit).floor().clamp(0.0, 7.0) as usize;
            let row = ((p.y - rect.top()) / unit).floor().clamp(0.0, 7.0) as usize;
            Some(analyzer_recognition::screen_square(row * 8 + col, !flipped))
        };
        if self.guest() {
            return;
        }
        if response.drag_started()
            && let Some(sq) = ui
                .input(|i| i.pointer.press_origin())
                .and_then(pointer_square)
            && self
                .game
                .position
                .board()
                .piece_at(sq)
                .is_some_and(|p| p.color == self.game.position.turn())
        {
            self.selected = Some(sq);
        }
        if response.drag_stopped() {
            if let Some(sq) = response.interact_pointer_pos().and_then(pointer_square) {
                self.target_square(sq);
            }
        } else if response.clicked()
            && let Some(sq) = response.interact_pointer_pos().and_then(pointer_square)
        {
            if self.selected == Some(sq) {
                self.selected = None;
            } else if self.selected.is_some() {
                self.target_square(sq);
            } else if self
                .game
                .position
                .board()
                .piece_at(sq)
                .is_some_and(|p| p.color == self.game.position.turn())
            {
                self.selected = Some(sq);
            }
        }
    }
    fn target_square(&mut self, to: Square) {
        if let Some(from) = self.selected {
            let candidates: Vec<_> = self
                .game
                .position
                .legal_moves()
                .into_iter()
                .filter(|m| m.from() == Some(from) && destination(*m) == to)
                .collect();
            if candidates.len() == 1 {
                self.make_move(candidates[0]);
                return;
            }
            if candidates.len() > 1 {
                self.promotion = candidates;
                return;
            }
        }
        self.selected = if self
            .game
            .position
            .board()
            .piece_at(to)
            .is_some_and(|p| p.color == self.game.position.turn())
        {
            Some(to)
        } else {
            None
        };
    }
}
/// Scalable native vector pieces; no platform font or artwork dependency.
pub fn draw_piece(p: &egui::Painter, r: Rect, piece: Piece) {
    paint_piece(p, r, piece, false);
}
fn paint_piece(p: &egui::Painter, r: Rect, piece: Piece, ghost: bool) {
    let fill = if ghost {
        Color32::TRANSPARENT
    } else if piece.color == Color::White {
        Color32::from_rgb(246, 245, 231)
    } else {
        Color32::from_rgb(31, 38, 43)
    };
    let outline = if ghost {
        Color32::from_rgb(238, 75, 85)
    } else if piece.color == Color::White {
        Color32::from_rgb(45, 56, 58)
    } else {
        Color32::from_rgb(188, 201, 198)
    };
    let stroke = Stroke::new((r.width() * 0.022).max(1.0), outline);
    let point = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    let polygon = |coords: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            coords.iter().map(|(x, y)| point(*x, *y)).collect(),
            fill,
            stroke,
        ));
    };
    let circle = |x: f32, y: f32, radius: f32| {
        p.circle(point(x, y), r.width() * radius, fill, stroke);
    };
    polygon(&[(0.24, 0.79), (0.76, 0.79), (0.80, 0.87), (0.20, 0.87)]);
    if piece.role != Role::Knight {
        polygon(&[
            (0.38, 0.44),
            (0.62, 0.44),
            (0.60, 0.63),
            (0.70, 0.76),
            (0.30, 0.76),
            (0.40, 0.63),
        ]);
    }
    match piece.role {
        Role::Pawn => {
            circle(0.5, 0.32, 0.135);
            p.line_segment([point(0.34, 0.49), point(0.66, 0.49)], stroke);
        }
        Role::Rook => {
            polygon(&[
                (0.29, 0.24),
                (0.40, 0.24),
                (0.40, 0.33),
                (0.46, 0.33),
                (0.46, 0.24),
                (0.55, 0.24),
                (0.55, 0.33),
                (0.61, 0.33),
                (0.61, 0.24),
                (0.72, 0.24),
                (0.68, 0.47),
                (0.33, 0.47),
            ]);
        }
        Role::Bishop => {
            polygon(&[
                (0.50, 0.17),
                (0.67, 0.36),
                (0.59, 0.47),
                (0.40, 0.47),
                (0.33, 0.36),
            ]);
            p.line_segment([point(0.53, 0.28), point(0.61, 0.36)], stroke);
            circle(0.50, 0.16, 0.035);
        }
        Role::King => {
            polygon(&[(0.32, 0.32), (0.68, 0.32), (0.62, 0.49), (0.38, 0.49)]);
            p.line_segment(
                [point(0.5, 0.12), point(0.5, 0.31)],
                Stroke::new(
                    r.width() * if ghost { 0.024 } else { 0.065 },
                    if ghost { outline } else { fill },
                ),
            );
            p.line_segment(
                [point(0.40, 0.20), point(0.60, 0.20)],
                Stroke::new(
                    r.width() * if ghost { 0.024 } else { 0.065 },
                    if ghost { outline } else { fill },
                ),
            );
        }
        Role::Queen => {
            polygon(&[
                (0.25, 0.24),
                (0.40, 0.38),
                (0.50, 0.19),
                (0.60, 0.38),
                (0.75, 0.24),
                (0.64, 0.50),
                (0.36, 0.50),
            ]);
            for (x, y) in [(0.25, 0.22), (0.5, 0.17), (0.75, 0.22)] {
                circle(x, y, 0.04);
            }
        }
        Role::Knight => {
            polygon(&[
                (0.46, 0.30),
                (0.64, 0.29),
                (0.73, 0.52),
                (0.70, 0.76),
                (0.30, 0.76),
                (0.37, 0.56),
                (0.50, 0.46),
            ]);
            polygon(&[
                (0.45, 0.20),
                (0.56, 0.28),
                (0.57, 0.42),
                (0.30, 0.54),
                (0.23, 0.45),
                (0.38, 0.28),
            ]);
            p.circle_filled(point(0.43, 0.34), r.width() * 0.024, outline);
        }
    }
}
