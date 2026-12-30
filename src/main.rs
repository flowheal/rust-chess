#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    White,
    Black,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Side::White => Side::Black,
            Side::Black => Side::White,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    King,
    Queen,
    Rook,
    Bishop,
    Knight,
    Pawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    side: Side,
    kind: Kind,
}

impl Piece {
    fn symbol(self) -> &'static str {
        match (self.side, self.kind) {
            (_, Kind::King) => "K",
            (_, Kind::Queen) => "Q",
            (_, Kind::Rook) => "R",
            (_, Kind::Bishop) => "B",
            (_, Kind::Knight) => "N",
            (_, Kind::Pawn) => "P",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    from: (i32, i32),
    to: (i32, i32),
    promote: Option<Kind>,
}

#[derive(Clone)]
struct Game {
    board: [[Option<Piece>; 8]; 8],
    turn: Side,
    en_passant: Option<(i32, i32)>,
    castle_white_k: bool,
    castle_white_q: bool,
    castle_black_k: bool,
    castle_black_q: bool,
    halfmove: u32,
}

impl Game {
    fn new() -> Self {
        let mut board = [[None; 8]; 8];
        for x in 0..8 {
            board[1][x] = Some(Piece {
                side: Side::White,
                kind: Kind::Pawn,
            });
            board[6][x] = Some(Piece {
                side: Side::Black,
                kind: Kind::Pawn,
            });
        }
        let back = [
            Kind::Rook,
            Kind::Knight,
            Kind::Bishop,
            Kind::Queen,
            Kind::King,
            Kind::Bishop,
            Kind::Knight,
            Kind::Rook,
        ];
        for x in 0..8 {
            board[0][x] = Some(Piece {
                side: Side::White,
                kind: back[x],
            });
            board[7][x] = Some(Piece {
                side: Side::Black,
                kind: back[x],
            });
        }
        Self {
            board,
            turn: Side::White,
            en_passant: None,
            castle_white_k: true,
            castle_white_q: true,
            castle_black_k: true,
            castle_black_q: true,
            halfmove: 0,
        }
    }

    fn inside(x: i32, y: i32) -> bool {
        (0..8).contains(&x) && (0..8).contains(&y)
    }

    fn piece_at(&self, x: i32, y: i32) -> Option<Piece> {
        if Self::inside(x, y) {
            self.board[y as usize][x as usize]
        } else {
            None
        }
    }

    fn king_square(&self, side: Side) -> Option<(i32, i32)> {
        for y in 0..8 {
            for x in 0..8 {
                if self.board[y][x]
                    == Some(Piece {
                        side,
                        kind: Kind::King,
                    })
                {
                    return Some((x as i32, y as i32));
                }
            }
        }
        None
    }

    fn is_attacked(&self, x: i32, y: i32, by: Side) -> bool {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                if self.piece_at(x + dx, y + dy)
                    == Some(Piece {
                        side: by,
                        kind: Kind::King,
                    })
                {
                    return true;
                }
            }
        }

        let pawn_y = y - match by {
            Side::White => 1,
            Side::Black => -1,
        };
        for pawn_x in [x - 1, x + 1] {
            if self.piece_at(pawn_x, pawn_y)
                == Some(Piece {
                    side: by,
                    kind: Kind::Pawn,
                })
            {
                return true;
            }
        }

        let knights = [
            (1, 2),
            (2, 1),
            (2, -1),
            (1, -2),
            (-1, -2),
            (-2, -1),
            (-2, 1),
            (-1, 2),
        ];
        for (dx, dy) in knights {
            if self.piece_at(x + dx, y + dy)
                == Some(Piece {
                    side: by,
                    kind: Kind::Knight,
                })
            {
                return true;
            }
        }

        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let mut nx = x + dx;
            let mut ny = y + dy;
            while Self::inside(nx, ny) {
                if let Some(piece) = self.piece_at(nx, ny) {
                    if piece.side == by {
                        let diagonal = dx != 0 && dy != 0;
                        if piece.kind == Kind::Queen
                            || (diagonal && piece.kind == Kind::Bishop)
                            || (!diagonal && piece.kind == Kind::Rook)
                        {
                            return true;
                        }
                    }
                    break;
                }
                nx += dx;
                ny += dy;
            }
        }
        false
    }

    fn in_check(&self, side: Side) -> bool {
        self.king_square(side)
            .map_or(false, |(x, y)| self.is_attacked(x, y, side.opposite()))
    }

    fn pseudo_moves(&self, from: (i32, i32)) -> Vec<Move> {
        let Some(piece) = self.piece_at(from.0, from.1) else {
            return Vec::new();
        };
        if piece.side != self.turn {
            return Vec::new();
        }
        let mut moves = Vec::new();
        let (x, y) = from;

        match piece.kind {
            Kind::Pawn => {
                let dy = if piece.side == Side::White { 1 } else { -1 };
                let start = if piece.side == Side::White { 1 } else { 6 };
                let promote_y = if piece.side == Side::White { 7 } else { 0 };
                let add = |moves: &mut Vec<Move>, tx: i32, ty: i32| {
                    if ty == promote_y {
                        for kind in [Kind::Queen, Kind::Rook, Kind::Bishop, Kind::Knight] {
                            moves.push(Move {
                                from,
                                to: (tx, ty),
                                promote: Some(kind),
                            });
                        }
                    } else {
                        moves.push(Move {
                            from,
                            to: (tx, ty),
                            promote: None,
                        });
                    }
                };
                if Self::inside(x, y + dy) && self.piece_at(x, y + dy).is_none() {
                    add(&mut moves, x, y + dy);
                    if y == start && self.piece_at(x, y + dy * 2).is_none() {
                        moves.push(Move {
                            from,
                            to: (x, y + dy * 2),
                            promote: None,
                        });
                    }
                }
                for dx in [-1, 1] {
                    let tx = x + dx;
                    let ty = y + dy;
                    if !Self::inside(tx, ty) {
                        continue;
                    }
                    if self
                        .piece_at(tx, ty)
                        .is_some_and(|target| target.side != piece.side)
                    {
                        add(&mut moves, tx, ty);
                    } else if self.en_passant == Some((tx, ty)) {
                        moves.push(Move {
                            from,
                            to: (tx, ty),
                            promote: None,
                        });
                    }
                }
            }
            Kind::Knight => {
                for (dx, dy) in [
                    (1, 2),
                    (2, 1),
                    (2, -1),
                    (1, -2),
                    (-1, -2),
                    (-2, -1),
                    (-2, 1),
                    (-1, 2),
                ] {
                    let tx = x + dx;
                    let ty = y + dy;
                    if Self::inside(tx, ty)
                        && self.piece_at(tx, ty).map_or(true, |p| p.side != piece.side)
                    {
                        if self.piece_at(tx, ty).map_or(true, |p| p.kind != Kind::King) {
                            moves.push(Move {
                                from,
                                to: (tx, ty),
                                promote: None,
                            });
                        }
                    }
                }
            }
            Kind::Bishop | Kind::Rook | Kind::Queen => {
                let diagonals = piece.kind == Kind::Bishop || piece.kind == Kind::Queen;
                let straight = piece.kind == Kind::Rook || piece.kind == Kind::Queen;
                let dirs: Vec<(i32, i32)> = if diagonals && straight {
                    vec![
                        (1, 0),
                        (-1, 0),
                        (0, 1),
                        (0, -1),
                        (1, 1),
                        (1, -1),
                        (-1, 1),
                        (-1, -1),
                    ]
                } else if diagonals {
                    vec![(1, 1), (1, -1), (-1, 1), (-1, -1)]
                } else {
                    vec![(1, 0), (-1, 0), (0, 1), (0, -1)]
                };
                for (dx, dy) in dirs {
                    let mut tx = x + dx;
                    let mut ty = y + dy;
                    while Self::inside(tx, ty) {
                        match self.piece_at(tx, ty) {
                            None => moves.push(Move {
                                from,
                                to: (tx, ty),
                                promote: None,
                            }),
                            Some(target) => {
                                if target.side != piece.side && target.kind != Kind::King {
                                    moves.push(Move {
                                        from,
                                        to: (tx, ty),
                                        promote: None,
                                    });
                                }
                                break;
                            }
                        }
                        tx += dx;
                        ty += dy;
                    }
                }
            }
            Kind::King => {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let tx = x + dx;
                        let ty = y + dy;
                        if Self::inside(tx, ty) {
                            if self
                                .piece_at(tx, ty)
                                .map_or(true, |p| p.side != piece.side && p.kind != Kind::King)
                            {
                                moves.push(Move {
                                    from,
                                    to: (tx, ty),
                                    promote: None,
                                });
                            }
                        }
                    }
                }
                if !self.in_check(piece.side) {
                    let row = if piece.side == Side::White { 0 } else { 7 };
                    if (piece.side == Side::White && self.castle_white_k
                        || piece.side == Side::Black && self.castle_black_k)
                        && x == 4
                        && y == row
                        && self.piece_at(5, row).is_none()
                        && self.piece_at(6, row).is_none()
                        && self.piece_at(7, row)
                            == Some(Piece {
                                side: piece.side,
                                kind: Kind::Rook,
                            })
                        && !self.is_attacked(5, row, piece.side.opposite())
                        && !self.is_attacked(6, row, piece.side.opposite())
                    {
                        moves.push(Move {
                            from,
                            to: (6, row),
                            promote: None,
                        });
                    }
                    if (piece.side == Side::White && self.castle_white_q
                        || piece.side == Side::Black && self.castle_black_q)
                        && x == 4
                        && y == row
                        && self.piece_at(3, row).is_none()
                        && self.piece_at(2, row).is_none()
                        && self.piece_at(1, row).is_none()
                        && self.piece_at(0, row)
                            == Some(Piece {
                                side: piece.side,
                                kind: Kind::Rook,
                            })
                        && !self.is_attacked(3, row, piece.side.opposite())
                        && !self.is_attacked(2, row, piece.side.opposite())
                    {
                        moves.push(Move {
                            from,
                            to: (2, row),
                            promote: None,
                        });
                    }
                }
            }
        }
        moves
    }

    fn apply_move(&mut self, mv: Move) {
        let piece = self.piece_at(mv.from.0, mv.from.1).unwrap();
        let captured = self.piece_at(mv.to.0, mv.to.1);
        self.board[mv.from.1 as usize][mv.from.0 as usize] = None;

        if piece.kind == Kind::Pawn && mv.to.0 != mv.from.0 && captured.is_none() {
            self.board[mv.from.1 as usize][mv.to.0 as usize] = None;
        }

        let placed = if piece.kind == Kind::Pawn && (mv.to.1 == 0 || mv.to.1 == 7) {
            Piece {
                side: piece.side,
                kind: mv.promote.unwrap_or(Kind::Queen),
            }
        } else {
            piece
        };
        self.board[mv.to.1 as usize][mv.to.0 as usize] = Some(placed);

        if piece.kind == Kind::King && (mv.to.0 - mv.from.0).abs() == 2 {
            let row = mv.from.1;
            if mv.to.0 == 6 {
                let rook = self.board[row as usize][7].take();
                self.board[row as usize][5] = rook;
            } else {
                let rook = self.board[row as usize][0].take();
                self.board[row as usize][3] = rook;
            }
        }

        match (piece.side, piece.kind, mv.from) {
            (Side::White, Kind::King, _) => {
                self.castle_white_k = false;
                self.castle_white_q = false;
            }
            (Side::Black, Kind::King, _) => {
                self.castle_black_k = false;
                self.castle_black_q = false;
            }
            (Side::White, Kind::Rook, (0, 0)) => self.castle_white_q = false,
            (Side::White, Kind::Rook, (7, 0)) => self.castle_white_k = false,
            (Side::Black, Kind::Rook, (0, 7)) => self.castle_black_q = false,
            (Side::Black, Kind::Rook, (7, 7)) => self.castle_black_k = false,
            _ => {}
        }

        self.en_passant = if piece.kind == Kind::Pawn && (mv.to.1 - mv.from.1).abs() == 2 {
            Some(((mv.from.0 + mv.to.0) / 2, (mv.from.1 + mv.to.1) / 2))
        } else {
            None
        };
        self.halfmove = if piece.kind == Kind::Pawn || captured.is_some() {
            0
        } else {
            self.halfmove + 1
        };
        self.turn = self.turn.opposite();
    }

    fn legal_moves(&self) -> Vec<Move> {
        let mut result = Vec::new();
        let side = self.turn;
        for y in 0..8 {
            for x in 0..8 {
                if self.board[y][x].is_some_and(|p| p.side == side) {
                    for mv in self.pseudo_moves((x as i32, y as i32)) {
                        let mut copy = self.clone();
                        copy.apply_move(mv);
                        if !copy.in_check(side) {
                            result.push(mv);
                        }
                    }
                }
            }
        }
        result
    }
}

const BOARD_X: f32 = 42.0;
const BOARD_Y: f32 = 100.0;
const CELL: f32 = 78.0;
const BOARD_SIZE: f32 = CELL * 8.0;

const BG: Color = Color::new(0.055, 0.075, 0.11, 1.0);
const PANEL: Color = Color::new(0.09, 0.12, 0.17, 1.0);
const TEXT: Color = Color::new(0.91, 0.93, 0.96, 1.0);
const MUTED: Color = Color::new(0.58, 0.64, 0.72, 1.0);
const LIGHT_SQUARE: Color = Color::new(0.82, 0.83, 0.76, 1.0);
const DARK_SQUARE: Color = Color::new(0.35, 0.48, 0.43, 1.0);
const ACCENT: Color = Color::new(0.31, 0.75, 0.61, 1.0);

fn draw_button(label: &str, x: f32, y: f32, width: f32, height: f32, primary: bool) -> bool {
    let (mx, my) = mouse_position();
    let hovered = mx >= x && mx <= x + width && my >= y && my <= y + height;
    let base = if primary {
        ACCENT
    } else {
        Color::new(0.15, 0.20, 0.28, 1.0)
    };
    let color = if hovered {
        Color::new(
            (base.r + 0.10).min(1.0),
            (base.g + 0.10).min(1.0),
            (base.b + 0.10).min(1.0),
            1.0,
        )
    } else {
        base
    };
    draw_rectangle(x, y, width, height, color);
    let dims = measure_text(label, None, 18, 1.0);
    draw_text(
        label,
        x + (width - dims.width) / 2.0,
        y + (height + dims.height) / 2.0 - 2.0,
        18.0,
        TEXT,
    );
    hovered && is_mouse_button_pressed(MouseButton::Left)
}

fn square_at(mouse_x: f32, mouse_y: f32, flipped: bool) -> Option<(i32, i32)> {
    let col = ((mouse_x - BOARD_X) / CELL).floor() as i32;
    let row = 7 - ((mouse_y - BOARD_Y) / CELL).floor() as i32;
    if !(0..8).contains(&col) || !(0..8).contains(&row) {
        return None;
    }
    if flipped {
        Some((7 - col, 7 - row))
    } else {
        Some((col, row))
    }
}

fn board_position(x: i32, y: i32, flipped: bool) -> (f32, f32) {
    let (col, row) = if flipped { (7 - x, 7 - y) } else { (x, y) };
    (
        BOARD_X + col as f32 * CELL,
        BOARD_Y + (7 - row) as f32 * CELL,
    )
}

fn game_status(game: &Game) -> (String, bool) {
    let moves = game.legal_moves();
    if moves.is_empty() {
        if game.in_check(game.turn) {
            let winner = match game.turn {
                Side::White => "White",
                Side::Black => "Black",
            };
            (format!("Checkmate — {winner} wins"), true)
        } else {
            ("Draw by stalemate".to_owned(), true)
        }
    } else if game.halfmove >= 100 {
        ("Draw by fifty-move rule".to_owned(), true)
    } else if game.in_check(game.turn) {
        let side = match game.turn {
            Side::White => "White",
            Side::Black => "Black",
        };
        (format!("{side} is in check"), false)
    } else {
        let side = match game.turn {
            Side::White => "White",
            Side::Black => "Black",
        };
        (format!("{side} to move"), false)
    }
}

fn draw_game(game: &Game, selected: Option<(i32, i32)>, last_move: Option<Move>, flipped: bool) {
    clear_background(BG);
    draw_text("RUST CHESS", 42.0, 52.0, 32.0, TEXT);
    draw_text("A quiet game of strategy", 235.0, 50.0, 17.0, MUTED);
    draw_line(
        42.0,
        72.0,
        1038.0,
        72.0,
        1.0,
        Color::new(0.22, 0.27, 0.34, 1.0),
    );

    let (status, _) = game_status(game);
    draw_text(
        &status,
        BOARD_X,
        91.0,
        18.0,
        if game.in_check(game.turn) {
            Color::new(0.98, 0.49, 0.39, 1.0)
        } else {
            MUTED
        },
    );

    let legal_targets: Vec<(i32, i32)> = selected
        .map(|from| {
            game.legal_moves()
                .into_iter()
                .filter(|mv| mv.from == from)
                .map(|mv| mv.to)
                .collect()
        })
        .unwrap_or_default();
    let checked_king = if game.in_check(game.turn) {
        game.king_square(game.turn)
    } else {
        None
    };

    for y in 0..8 {
        for x in 0..8 {
            let (px, py) = board_position(x, y, flipped);
            let square_color = if (x + y) % 2 == 0 {
                LIGHT_SQUARE
            } else {
                DARK_SQUARE
            };
            draw_rectangle(px, py, CELL, CELL, square_color);
            if last_move.is_some_and(|mv| mv.from == (x, y) || mv.to == (x, y)) {
                draw_rectangle(px, py, CELL, CELL, Color::new(0.86, 0.79, 0.36, 0.34));
            }
            if checked_king == Some((x, y)) {
                draw_rectangle(px, py, CELL, CELL, Color::new(0.92, 0.24, 0.22, 0.58));
            }
            if selected == Some((x, y)) {
                draw_rectangle(
                    px + 2.0,
                    py + 2.0,
                    CELL - 4.0,
                    CELL - 4.0,
                    Color::new(0.34, 0.82, 0.66, 0.52),
                );
            }
            if legal_targets.contains(&(x, y)) {
                if game.piece_at(x, y).is_some() {
                    draw_circle_lines(
                        px + CELL / 2.0,
                        py + CELL / 2.0,
                        CELL / 2.0 - 4.0,
                        4.0,
                        ACCENT,
                    );
                } else {
                    draw_circle(
                        px + CELL / 2.0,
                        py + CELL / 2.0,
                        8.0,
                        Color::new(0.09, 0.16, 0.14, 0.42),
                    );
                }
            }
            if let Some(piece) = game.piece_at(x, y) {
                let center_x = px + CELL / 2.0;
                let center_y = py + CELL / 2.0;
                let fill = if piece.side == Side::White {
                    Color::new(0.95, 0.94, 0.87, 1.0)
                } else {
                    Color::new(0.12, 0.17, 0.20, 1.0)
                };
                let ink = if piece.side == Side::White {
                    Color::new(0.16, 0.22, 0.22, 1.0)
                } else {
                    Color::new(0.91, 0.94, 0.91, 1.0)
                };
                draw_circle(center_x, center_y, 27.0, Color::new(0.04, 0.06, 0.08, 0.24));
                draw_circle(center_x, center_y - 2.0, 25.0, fill);
                let symbol = piece.symbol();
                let dims = measure_text(symbol, None, 30, 1.0);
                draw_text(
                    symbol,
                    center_x - dims.width / 2.0,
                    center_y + dims.height / 2.7,
                    30.0,
                    ink,
                );
            }
        }
    }

    for i in 0..8 {
        let (file_x, _) = board_position(i, 0, flipped);
        let file = (b'a' + if flipped { (7 - i) as u8 } else { i as u8 }) as char;
        draw_text(
            &file.to_string(),
            file_x + CELL - 16.0,
            BOARD_Y + BOARD_SIZE + 20.0,
            15.0,
            MUTED,
        );
        let (_, rank_y) = board_position(0, 7 - i, flipped);
        let rank = if flipped { i + 1 } else { 8 - i };
        draw_text(
            &rank.to_string(),
            BOARD_X - 21.0,
            rank_y + 18.0,
            15.0,
            MUTED,
        );
    }

    let side_x = BOARD_X + BOARD_SIZE + 42.0;
    draw_rectangle(side_x, BOARD_Y, 314.0, BOARD_SIZE, PANEL);
    draw_text("MATCH", side_x + 24.0, BOARD_Y + 38.0, 15.0, ACCENT);
    draw_text(&status, side_x + 24.0, BOARD_Y + 76.0, 22.0, TEXT);
    draw_text(
        "Two players · local game",
        side_x + 24.0,
        BOARD_Y + 106.0,
        16.0,
        MUTED,
    );
    draw_line(
        side_x + 24.0,
        BOARD_Y + 132.0,
        side_x + 290.0,
        BOARD_Y + 132.0,
        1.0,
        Color::new(0.22, 0.27, 0.34, 1.0),
    );
    draw_text("HOW TO PLAY", side_x + 24.0, BOARD_Y + 168.0, 15.0, ACCENT);
    draw_text(
        "Click a piece, then its",
        side_x + 24.0,
        BOARD_Y + 203.0,
        17.0,
        TEXT,
    );
    draw_text(
        "destination square.",
        side_x + 24.0,
        BOARD_Y + 228.0,
        17.0,
        TEXT,
    );
    draw_text(
        "Legal moves are highlighted.",
        side_x + 24.0,
        BOARD_Y + 265.0,
        15.0,
        MUTED,
    );
    draw_text(
        "Pawn promotion defaults to queen.",
        side_x + 24.0,
        BOARD_Y + 290.0,
        14.0,
        MUTED,
    );
    let controls_y = BOARD_Y + 330.0;
    let _ = draw_button("NEW GAME", side_x + 24.0, controls_y, 266.0, 44.0, true);
    let _ = draw_button(
        "FLIP BOARD",
        side_x + 24.0,
        controls_y + 58.0,
        126.0,
        42.0,
        false,
    );
    let _ = draw_button(
        "UNDO",
        side_x + 164.0,
        controls_y + 58.0,
        126.0,
        42.0,
        false,
    );
    draw_text(
        "Esc  Quit     R  Restart     F  Flip     U  Undo",
        42.0,
        768.0,
        14.0,
        MUTED,
    );
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut game = Game::new();
    let mut selected = None;
    let mut last_move = None;
    let mut flipped = false;
    let mut history: Vec<(Game, Option<Move>)> = Vec::new();

    loop {
        let (_, ended) = game_status(&game);
        let side_x = BOARD_X + BOARD_SIZE + 42.0;
        let controls_y = BOARD_Y + 330.0;
        let new_game_clicked = button_clicked(side_x + 24.0, controls_y, 266.0, 44.0);
        let flip_clicked = button_clicked(side_x + 24.0, controls_y + 58.0, 126.0, 42.0);
        let undo_clicked = button_clicked(side_x + 164.0, controls_y + 58.0, 126.0, 42.0);

        if new_game_clicked || is_key_pressed(KeyCode::R) {
            game = Game::new();
            selected = None;
            last_move = None;
            history.clear();
        }
        if flip_clicked || is_key_pressed(KeyCode::F) {
            flipped = !flipped;
        }
        if (undo_clicked || is_key_pressed(KeyCode::U)) && !history.is_empty() {
            (game, last_move) = history.pop().unwrap();
            selected = None;
        }

        if is_key_pressed(KeyCode::Escape) {
            break;
        }

        if !ended && is_mouse_button_pressed(MouseButton::Left) {
            let (mx, my) = mouse_position();
            if let Some(square) = square_at(mx, my, flipped) {
                if let Some(from) = selected {
                    let mv = game.legal_moves().into_iter().find(|mv| {
                        mv.from == from
                            && mv.to == square
                            && (mv.promote.is_none() || mv.promote == Some(Kind::Queen))
                    });
                    if let Some(mv) = mv {
                        history.push((game.clone(), last_move));
                        game.apply_move(mv);
                        last_move = Some(mv);
                        selected = None;
                    } else if game
                        .piece_at(square.0, square.1)
                        .is_some_and(|p| p.side == game.turn)
                    {
                        selected = Some(square);
                    } else {
                        selected = None;
                    }
                } else if game
                    .piece_at(square.0, square.1)
                    .is_some_and(|p| p.side == game.turn)
                {
                    selected = Some(square);
                }
            }
        }

        draw_game(&game, selected, last_move, flipped);
        next_frame().await;
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Rust Chess".to_owned(),
        window_width: 1060,
        window_height: 790,
        window_resizable: false,
        ..Default::default()
    }
}

fn button_clicked(x: f32, y: f32, width: f32, height: f32) -> bool {
    let (mx, my) = mouse_position();
    mx >= x
        && mx <= x + width
        && my >= y
        && my <= y + height
        && is_mouse_button_pressed(MouseButton::Left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_board_has_32_pieces() {
        let game = Game::new();
        let count = game.board.iter().flatten().filter(|p| p.is_some()).count();
        assert_eq!(count, 32);
    }

    #[test]
    fn opens_white_pawn() {
        let game = Game::new();
        assert!(game
            .legal_moves()
            .iter()
            .any(|mv| mv.from == (4, 1) && mv.to == (4, 3)));
    }

    #[test]
    fn rejects_occupied_opponent_direction() {
        let game = Game::new();
        assert!(!game
            .legal_moves()
            .iter()
            .any(|mv| mv.from == (4, 1) && mv.to == (4, 4)));
    }

    #[test]
    fn can_castle() {
        let mut game = Game::new();
        game.board[0][5] = None;
        game.board[0][6] = None;
        assert!(game
            .legal_moves()
            .iter()
            .any(|mv| mv.from == (4, 0) && mv.to == (6, 0)));
    }

    #[test]
    fn promotion_is_available() {
        let mut game = Game::new();
        game.board[1][0] = None;
        game.board[6][0] = Some(Piece {
            side: Side::White,
            kind: Kind::Pawn,
        });
        game.board[7][0] = None;
        game.turn = Side::White;
        assert!(game
            .legal_moves()
            .iter()
            .any(|mv| { mv.from == (0, 6) && mv.to == (0, 7) && mv.promote == Some(Kind::Queen) }));
    }
}
