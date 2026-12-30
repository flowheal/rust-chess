#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use macroquad::prelude::*;
mod network;
mod opening_book;

use network::{Event as NetworkEvent, PeerAction, RemoteMove, Session as NetworkSession, PORT};
use opening_book::{OpeningExplorer, OpeningState};
use std::{collections::VecDeque, fs, path::PathBuf};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    from: (i32, i32),
    to: (i32, i32),
    promote: Option<Kind>,
}

impl Move {
    fn uci(self) -> String {
        let square = |(x, y): (i32, i32)| format!("{}{}", (b'a' + x as u8) as char, y + 1);
        let mut uci = format!("{}{}", square(self.from), square(self.to));
        if let Some(promotion) = self.promote {
            let symbol = match promotion {
                Kind::Queen => 'q',
                Kind::Rook => 'r',
                Kind::Bishop => 'b',
                Kind::Knight => 'n',
                _ => return uci,
            };
            uci.push(symbol);
        }
        uci
    }
}

#[derive(Clone, Copy)]
struct MoveAnimation {
    piece: Piece,
    mv: Move,
    started_at: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveQuality {
    Best,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ReviewStats {
    best: usize,
    good: usize,
    inaccuracies: usize,
    mistakes: usize,
    blunders: usize,
}

impl ReviewStats {
    fn from_reviews(reviews: &[MoveQuality]) -> Self {
        let mut stats = Self::default();
        for quality in reviews {
            match quality {
                MoveQuality::Best => stats.best += 1,
                MoveQuality::Good => stats.good += 1,
                MoveQuality::Inaccuracy => stats.inaccuracies += 1,
                MoveQuality::Mistake => stats.mistakes += 1,
                MoveQuality::Blunder => stats.blunders += 1,
            }
        }
        stats
    }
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
    fullmove: u32,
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
            fullmove: 1,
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

    fn fen(&self) -> String {
        let mut rows = Vec::with_capacity(8);
        for y in (0..8).rev() {
            let mut row = String::new();
            let mut empty = 0;
            for piece in &self.board[y] {
                if let Some(piece) = piece {
                    if empty > 0 {
                        row.push(char::from(b'0' + empty));
                        empty = 0;
                    }
                    let symbol = match piece.kind {
                        Kind::King => 'k',
                        Kind::Queen => 'q',
                        Kind::Rook => 'r',
                        Kind::Bishop => 'b',
                        Kind::Knight => 'n',
                        Kind::Pawn => 'p',
                    };
                    row.push(if piece.side == Side::White {
                        symbol.to_ascii_uppercase()
                    } else {
                        symbol
                    });
                } else {
                    empty += 1;
                }
            }
            if empty > 0 {
                row.push(char::from(b'0' + empty));
            }
            rows.push(row);
        }

        let castling = [
            (self.castle_white_k, 'K'),
            (self.castle_white_q, 'Q'),
            (self.castle_black_k, 'k'),
            (self.castle_black_q, 'q'),
        ]
        .into_iter()
        .filter_map(|(available, right)| available.then_some(right))
        .collect::<String>();
        let castling = if castling.is_empty() {
            "-".to_owned()
        } else {
            castling
        };
        let en_passant = self.en_passant.map_or_else(
            || "-".to_owned(),
            |(x, y)| format!("{}{}", (b'a' + x as u8) as char, y + 1),
        );
        format!(
            "{} {} {} {} {} {}",
            rows.join("/"),
            if self.turn == Side::White { "w" } else { "b" },
            castling,
            en_passant,
            self.halfmove,
            self.fullmove
        )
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
        if self.turn == Side::Black {
            self.fullmove = self.fullmove.saturating_add(1);
        }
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

fn piece_value(kind: Kind) -> i32 {
    match kind {
        Kind::Pawn => 100,
        Kind::Knight => 320,
        Kind::Bishop => 330,
        Kind::Rook => 500,
        Kind::Queen => 900,
        Kind::King => 0,
    }
}

fn evaluate(game: &Game, perspective: Side) -> i32 {
    let mut score = 0;
    for (y, row) in game.board.iter().enumerate() {
        for (x, piece) in row.iter().enumerate() {
            if let Some(piece) = piece {
                let center_distance = (x as i32 - 3).abs() + (y as i32 - 3).abs();
                let center_bonus = (6 - center_distance).max(0) * 3;
                let advance_bonus = if piece.kind == Kind::Pawn {
                    let progress = if piece.side == Side::White {
                        y as i32
                    } else {
                        7 - y as i32
                    };
                    progress * 5
                } else {
                    0
                };
                let value = piece_value(piece.kind) + center_bonus + advance_bonus;
                score += if piece.side == perspective {
                    value
                } else {
                    -value
                };
            }
        }
    }
    score
}

fn move_order(game: &Game, mv: Move) -> i32 {
    let attacker = game.piece_at(mv.from.0, mv.from.1).unwrap();
    let captured = game
        .piece_at(mv.to.0, mv.to.1)
        .map(|piece| piece.kind)
        .or_else(|| (attacker.kind == Kind::Pawn && mv.from.0 != mv.to.0).then_some(Kind::Pawn));
    let capture_score = captured.map_or(0, |victim| {
        piece_value(victim) * 10 - piece_value(attacker.kind)
    });
    capture_score + mv.promote.map_or(0, piece_value)
}

fn minimax(game: &Game, depth: u8, mut alpha: i32, mut beta: i32, perspective: Side) -> i32 {
    let mut moves = game.legal_moves();
    if moves.is_empty() {
        if game.in_check(game.turn) {
            return if game.turn == perspective {
                -100_000 - depth as i32
            } else {
                100_000 + depth as i32
            };
        }
        return 0;
    }
    if game.halfmove >= 100 {
        return 0;
    }
    if depth == 0 {
        return evaluate(game, perspective);
    }

    moves.sort_by_key(|mv| std::cmp::Reverse(move_order(game, *mv)));
    if game.turn == perspective {
        let mut best = i32::MIN;
        for mv in moves {
            let mut next = game.clone();
            next.apply_move(mv);
            best = best.max(minimax(&next, depth - 1, alpha, beta, perspective));
            alpha = alpha.max(best);
            if beta <= alpha {
                break;
            }
        }
        best
    } else {
        let mut best = i32::MAX;
        for mv in moves {
            let mut next = game.clone();
            next.apply_move(mv);
            best = best.min(minimax(&next, depth - 1, alpha, beta, perspective));
            beta = beta.min(best);
            if beta <= alpha {
                break;
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Difficulty {
    Easy,
    Medium,
    Hard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PlayerRating {
    elo: i32,
    wins: u32,
    draws: u32,
    losses: u32,
}

impl PlayerRating {
    fn new() -> Self {
        Self {
            elo: 1000,
            ..Self::default()
        }
    }

    fn record(&mut self, opponent_elo: i32, score: f64) {
        let expected = 1.0 / (1.0 + 10_f64.powf((opponent_elo - self.elo) as f64 / 400.0));
        self.elo = (self.elo as f64 + 32.0 * (score - expected)).round() as i32;
        match score {
            value if value > 0.5 => self.wins += 1,
            value if value < 0.5 => self.losses += 1,
            _ => self.draws += 1,
        }
    }

    fn path() -> std::io::Result<PathBuf> {
        if cfg!(target_os = "windows") {
            let root = std::env::var_os("APPDATA").ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "APPDATA is not set")
            })?;
            Ok(PathBuf::from(root).join("RustChess").join("rating.txt"))
        } else {
            let root = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
                })
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "no user data directory found",
                    )
                })?;
            Ok(root.join("rust-chess").join("rating.txt"))
        }
    }

    fn load() -> std::io::Result<Self> {
        let path = Self::path()?;
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::new()),
            Err(error) => return Err(error),
        };
        let values: Vec<_> = contents.lines().collect();
        if values.len() != 4 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "saved rating file has an invalid format",
            ));
        }
        let parse_i32 = |value: &str| {
            value.parse().map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "saved rating is invalid")
            })
        };
        let parse_count = |value: &str| {
            value.parse().map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "saved game count is invalid",
                )
            })
        };
        Ok(Self {
            elo: parse_i32(values[0])?,
            wins: parse_count(values[1])?,
            draws: parse_count(values[2])?,
            losses: parse_count(values[3])?,
        })
    }

    fn save(self) -> std::io::Result<()> {
        let path = Self::path()?;
        let parent = path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "rating path has no parent",
            )
        })?;
        fs::create_dir_all(parent)?;
        fs::write(
            path,
            format!(
                "{}\n{}\n{}\n{}\n",
                self.elo, self.wins, self.draws, self.losses
            ),
        )
    }
}

impl Difficulty {
    fn label(self) -> &'static str {
        match self {
            Self::Easy => "Beginner",
            Self::Medium => "Club player",
            Self::Hard => "Expert",
        }
    }

    fn elo(self) -> i32 {
        match self {
            Self::Easy => 650,
            Self::Medium => 1100,
            Self::Hard => 1600,
        }
    }

    fn depth(self) -> u8 {
        match self {
            Self::Easy => 0,
            Self::Medium => 2,
            Self::Hard => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    English,
    Russian,
    Japanese,
    French,
    Spanish,
}

impl Language {
    const ALL: [(Self, &'static str); 5] = [
        (Self::English, "EN"),
        (Self::Russian, "RU"),
        (Self::Japanese, "日本語"),
        (Self::French, "FR"),
        (Self::Spanish, "ES"),
    ];

    fn index(self) -> usize {
        match self {
            Self::English => 0,
            Self::Russian => 1,
            Self::Japanese => 2,
            Self::French => 3,
            Self::Spanish => 4,
        }
    }
}

fn tr<'a>(language: Language, english: &'a str) -> &'a str {
    let values = match english {
        "A little strategy goes a long way." => [
            "A little strategy goes a long way.",
            "Немного стратегии — и далеко пойдёшь.",
            "少しの戦略が大きな差を生みます。",
            "Un peu de stratégie fait toute la différence.",
            "Un poco de estrategia hace la diferencia.",
        ],
        "CHOOSE YOUR GAME" => [
            "CHOOSE YOUR GAME",
            "ВЫБЕРИТЕ РЕЖИМ",
            "ゲームモード",
            "CHOISIR LE MODE",
            "ELIGE MODO",
        ],
        "PLAY AGAINST BOT" => [
            "PLAY AGAINST BOT",
            "ИГРАТЬ С БОТОМ",
            "コンピューター対戦",
            "JOUER CONTRE L’IA",
            "JUGAR CONTRA IA",
        ],
        "Three strengths · Elo · move hints" => [
            "Three strengths · Elo · move hints",
            "Три уровня · Эло · подсказки",
            "3段階 · レート · ヒント",
            "3 niveaux · Elo · conseils",
            "3 niveles · Elo · pistas",
        ],
        "HOST WITH PORTHOLE" => [
            "HOST WITH PORTHOLE",
            "СОЗДАТЬ ИГРУ",
            "ホストとして対戦",
            "HÉBERGER AVEC PORTHOLE",
            "CREAR PARTIDA",
        ],
        "JOIN WITH PORTHOLE" => [
            "JOIN WITH PORTHOLE",
            "ПОДКЛЮЧИТЬСЯ",
            "ゲームに参加",
            "REJOINDRE AVEC PORTHOLE",
            "UNIRSE A PARTIDA",
        ],
        "Play locally with a friend or connect through Porthole." => [
            "Play locally with a friend or connect through Porthole.",
            "Играйте рядом или подключайтесь через Porthole.",
            "ローカルまたはPorthole経由で対戦。",
            "Jouez en local ou via Porthole.",
            "Juega en local o mediante Porthole.",
        ],
        "CHOOSE YOUR OPPONENT" => [
            "CHOOSE YOUR OPPONENT",
            "ВЫБЕРИТЕ СОПЕРНИКА",
            "対戦相手を選択",
            "CHOISIR UN ADVERSAIRE",
            "ELIGE RIVAL",
        ],
        "Your rating" => [
            "Your rating",
            "Ваш рейтинг",
            "あなたのレート",
            "Votre classement",
            "Tu puntuación",
        ],
        "Beginner" => [
            "Beginner",
            "Начинающий",
            "初心者",
            "Débutant",
            "Principiante",
        ],
        "Club player" => [
            "Club player",
            "Клубный игрок",
            "クラブプレイヤー",
            "Joueur de club",
            "Jugador de club",
        ],
        "Expert" => ["Expert", "Эксперт", "エキスパート", "Expert", "Experto"],
        "MATCH" => ["MATCH", "ПАРТИЯ", "対局", "PARTIE", "PARTIDA"],
        "CASUAL" => ["CASUAL", "ЛЁГКИЙ", "やさしい", "DÉBUTANT", "FÁCIL"],
        "A relaxed game to learn." => [
            "A relaxed game to learn.",
            "Спокойная партия для обучения.",
            "気軽に楽しめる対戦。",
            "Une partie tranquille pour apprendre.",
            "Una partida tranquila para aprender.",
        ],
        "CLUB" => ["CLUB", "СРЕДНИЙ", "ふつう", "CLUB", "MEDIO"],
        "Looks ahead and punishes mistakes." => [
            "Looks ahead and punishes mistakes.",
            "Просчитывает ходы и наказывает за ошибки.",
            "先を読み、ミスを見逃しません。",
            "Anticipe et punit les erreurs.",
            "Anticipa y castiga los errores.",
        ],
        "EXPERT" => ["EXPERT", "СЛОЖНЫЙ", "エキスパート", "EXPERT", "EXPERTO"],
        "Deeper search. No easy gifts." => [
            "Deeper search. No easy gifts.",
            "Глубокий расчёт. Ошибок меньше.",
            "深く読み、隙を見せません。",
            "Analyse plus profonde, peu d’erreurs.",
            "Busca más lejos y comete menos errores.",
        ],
        "Ratings are approximate bot strengths. Your ELO updates after each game." => [
            "Ratings are approximate bot strengths. Your ELO updates after each game.",
            "Рейтинг бота примерный; ваше Эло меняется после партии.",
            "レートは目安です。対局後に自分のELOが更新されます。",
            "Estimations du bot. Votre Elo évolue après chaque partie.",
            "Elo aproximado del bot. Tu Elo cambia al terminar.",
        ],
        "Choose your side. The computer will play the other color." => [
            "Choose your side. The computer will play the other color.",
            "Выберите цвет — бот сыграет другим.",
            "色を選ぶと、コンピューターは反対の色で対戦します。",
            "Choisissez votre couleur, l’IA prendra l’autre.",
            "Elige color; la IA jugará con el otro.",
        ],
        "YOUR SIDE" => [
            "YOUR SIDE",
            "ВАШ ЦВЕТ",
            "あなたの色",
            "VOTRE COULEUR",
            "TU COLOR",
        ],
        "WHITE" => ["WHITE", "БЕЛЫЕ", "白", "BLANCS", "BLANCAS"],
        "BLACK" => ["BLACK", "ЧЁРНЫЕ", "黒", "NOIRS", "NEGRAS"],
        "PLAY AS WHITE" => [
            "PLAY AS WHITE",
            "ИГРАТЬ БЕЛЫМИ",
            "白でプレイ",
            "JOUER LES BLANCS",
            "JUGAR CON BLANCAS",
        ],
        "PLAY AS BLACK" => [
            "PLAY AS BLACK",
            "ИГРАТЬ ЧЁРНЫМИ",
            "黒でプレイ",
            "JOUER LES NOIRS",
            "JUGAR CON NEGRAS",
        ],
        "The bot thinks ahead and looks for safe captures." => [
            "The bot thinks ahead and looks for safe captures.",
            "Бот просчитывает ходы и ищет выгодные взятия.",
            "先を読み、安全な駒取りを探します。",
            "Le bot anticipe et cherche les prises sûres.",
            "El bot calcula y busca capturas seguras.",
        ],
        "JOIN A PORTHOLE GAME" => [
            "JOIN A PORTHOLE GAME",
            "ПОДКЛЮЧЕНИЕ К ИГРЕ",
            "PORTHOLE対戦に参加",
            "REJOINDRE UNE PARTIE",
            "UNIRSE A PORTHOLE",
        ],
        "Join the host's Porthole lobby first, then enter its TCP address." => [
            "Join the host's Porthole lobby first, then enter its TCP address.",
            "Сначала войдите в лобби Porthole, затем введите TCP-адрес.",
            "先にPortholeロビーへ参加し、TCPアドレスを入力してください。",
            "Rejoignez d’abord le salon Porthole, puis saisissez l’adresse TCP.",
            "Entra primero al lobby de Porthole y luego escribe la dirección TCP.",
        ],
        "host:port" => [
            "host:port",
            "хост:порт",
            "ホスト:ポート",
            "hôte:port",
            "host:puerto",
        ],
        "Example: porthole-host.example:7777" => [
            "Example: porthole-host.example:7777",
            "Например: porthole-host.example:7777",
            "例: porthole-host.example:7777",
            "Exemple : porthole-host.example:7777",
            "Ejemplo: porthole-host.example:7777",
        ],
        "CONNECT" => ["CONNECT", "ПОДКЛЮЧИТЬСЯ", "接続", "CONNECTER", "CONECTAR"],
        "BACK" => ["BACK", "НАЗАД", "戻る", "RETOUR", "VOLVER"],
        "Enter a host address and port." => [
            "Enter a host address and port.",
            "Введите адрес хоста и порт.",
            "ホストのアドレスとポートを入力してください。",
            "Saisissez l’adresse et le port de l’hôte.",
            "Escribe la dirección y el puerto del anfitrión.",
        ],
        "You vs. computer" => [
            "You vs. computer",
            "Вы против бота",
            "あなた 対 コンピューター",
            "Vous contre l’ordinateur",
            "Tú contra la IA",
        ],
        "You vs. Porthole player" => [
            "You vs. Porthole player",
            "Вы против игрока",
            "あなた 対 オンライン相手",
            "Vous contre un joueur Porthole",
            "Tú contra otro jugador",
        ],
        "ONLINE MATCH" => [
            "ONLINE MATCH",
            "СЕТЕВАЯ ИГРА",
            "オンライン対戦",
            "PARTIE EN LIGNE",
            "PARTIDA EN LÍNEA",
        ],
        "Host: White  ·  Guest: Black" => [
            "Host: White  ·  Guest: Black",
            "Хост: белые · Гость: чёрные",
            "ホスト:白 · ゲスト:黒",
            "Hôte : blancs · Invité : noirs",
            "Anfitrión: blancas · Invitado: negras",
        ],
        "QUICK HELP" => [
            "QUICK HELP",
            "КАК ИГРАТЬ",
            "遊び方",
            "AIDE RAPIDE",
            "AYUDA RÁPIDA",
        ],
        "Pick a piece, then a" => [
            "Pick a piece, then a",
            "Выберите фигуру, затем",
            "駒を選び、移動先の",
            "Choisissez une pièce, puis",
            "Elige una pieza y luego",
        ],
        "highlighted destination." => [
            "highlighted destination.",
            "подсвеченную клетку.",
            "光るマスをクリック。",
            "la case de destination.",
            "la casilla resaltada.",
        ],
        "HINT suggests a strong move." => [
            "HINT suggests a strong move.",
            "ПОДСКАЗКА предложит ход.",
            "ヒントでおすすめの手を表示。",
            "CONSEIL propose un bon coup.",
            "PISTA sugiere una buena jugada.",
        ],
        "NEW GAME" => [
            "NEW GAME",
            "НОВАЯ ИГРА",
            "新しい対局",
            "NOUVELLE PARTIE",
            "NUEVA PARTIDA",
        ],
        "FLIP BOARD" => [
            "FLIP BOARD",
            "ПЕРЕВЕРНУТЬ",
            "盤面を反転",
            "TOURNER L’ÉCHIQUIER",
            "GIRAR TABLERO",
        ],
        "UNDO" => ["UNDO", "ОТМЕНИТЬ", "元に戻す", "ANNULER", "DESHACER"],
        "HINT" => ["HINT", "ПОДСКАЗКА", "ヒント", "CONSEIL", "PISTA"],
        "CLEAR HINT" => [
            "CLEAR HINT",
            "СКРЫТЬ ПОДСКАЗКУ",
            "ヒントを消す",
            "EFFACER LE CONSEIL",
            "QUITAR PISTA",
        ],
        "Esc Quit    R Restart    F Flip    U Undo    H Hint" => [
            "Esc Quit    R Restart    F Flip    U Undo    H Hint",
            "Esc выход  R новая  F переворот  U отмена  H совет",
            "Esc終了  R新規  F反転  U戻す  Hヒント",
            "Esc quitter  R nouvelle  F tourner  U annuler  H conseil",
            "Esc salir  R nueva  F girar  U deshacer  H pista",
        ],
        "Suggested" => ["Suggested", "Совет", "おすすめ", "Conseil", "Sugerencia"],
        "Your move" => [
            "Your move",
            "Ваш ход",
            "あなたの番",
            "À vous de jouer",
            "Tu turno",
        ],
        "Bot is thinking…" => [
            "Bot is thinking…",
            "Бот думает…",
            "コンピューターが考え中…",
            "L’IA réfléchit…",
            "La IA está pensando…",
        ],
        "Waiting on TCP port" => [
            "Waiting on TCP port",
            "Ожидание на TCP-порту",
            "TCPポートで待機中",
            "En attente sur le port TCP",
            "Esperando en el puerto TCP",
        ],
        "Connecting to host" => [
            "Connecting to host",
            "Подключение к хосту",
            "ホストに接続中",
            "Connexion à l’hôte",
            "Conectando al anfitrión",
        ],
        "Starting local listener..." => [
            "Starting local listener...",
            "Запуск локального сервера...",
            "ローカルサーバーを起動中...",
            "Démarrage du serveur local...",
            "Iniciando servidor local...",
        ],
        "Connecting through Porthole..." => [
            "Connecting through Porthole...",
            "Подключение через Porthole...",
            "Porthole経由で接続中...",
            "Connexion via Porthole...",
            "Conectando mediante Porthole...",
        ],
        "Porthole player connected" => [
            "Porthole player connected",
            "Игрок Porthole подключён",
            "Portholeの相手と接続しました",
            "Joueur Porthole connecté",
            "Jugador de Porthole conectado",
        ],
        "Opponent disconnected" => [
            "Opponent disconnected",
            "Соперник отключился",
            "相手が切断しました",
            "L’adversaire s’est déconnecté",
            "El rival se desconectó",
        ],
        "Opponent sent an illegal move" => [
            "Opponent sent an illegal move",
            "Соперник отправил недопустимый ход",
            "相手から不正な手が届きました",
            "L’adversaire a envoyé un coup illégal",
            "El rival envió una jugada ilegal",
        ],
        "Opponent moved out of turn" => [
            "Opponent moved out of turn",
            "Соперник сходил не в свой ход",
            "相手が順番外に指しました",
            "L’adversaire a joué hors de son tour",
            "El rival movió fuera de turno",
        ],
        "Porthole lobby: TCP" => [
            "Porthole lobby: TCP",
            "Лобби Porthole: TCP",
            "Portholeロビー: TCP",
            "Salon Porthole : TCP",
            "Lobby de Porthole: TCP",
        ],
        "Opponent's move" => [
            "Opponent's move",
            "Ход соперника",
            "相手の番",
            "Au tour de l’adversaire",
            "Turno del rival",
        ],
        "Your king is in check" => [
            "Your king is in check",
            "Ваш король под шахом",
            "あなたの王がチェックされています",
            "Votre roi est en échec",
            "Tu rey está en jaque",
        ],
        "Bot is in check" => [
            "Bot is in check",
            "Бот под шахом",
            "相手の王がチェックされています",
            "L’IA est en échec",
            "La IA está en jaque",
        ],
        "White" => ["White", "Белые", "白", "Blancs", "Blancas"],
        "Black" => ["Black", "Чёрные", "黒", "Noirs", "Negras"],
        "Bot" => ["Bot", "Бот", "コンピューター", "IA", "IA"],
        "You" => ["You", "Вы", "あなた", "Vous", "Tú"],
        "Draw" => ["Draw", "Ничья", "引き分け", "Nulle", "Tablas"],
        "wins" => ["wins", "победили", "の勝ち", "gagnent", "ganan"],
        "Checkmate" => [
            "Checkmate",
            "Мат",
            "チェックメイト",
            "Échec et mat",
            "Jaque mate",
        ],
        "Draw by stalemate" => [
            "Draw by stalemate",
            "Пат — ничья",
            "ステイルメイト — 引き分け",
            "Pat — partie nulle",
            "Ahogado — tablas",
        ],
        "Draw by fifty-move rule" => [
            "Draw by fifty-move rule",
            "Ничья по правилу 50 ходов",
            "50手ルールで引き分け",
            "Nulle par la règle des 50 coups",
            "Tablas por la regla de 50 movimientos",
        ],
        "is in check" => [
            "is in check",
            "под шахом",
            "はチェックされています",
            "est en échec",
            "está en jaque",
        ],
        "to move" => ["to move", "ходят", "の番", "jouent", "mueven"],
        "COACH REVIEW" => [
            "COACH REVIEW",
            "РАЗБОР ТРЕНЕРА",
            "コーチの振り返り",
            "BILAN DU COACH",
            "ANÁLISIS DEL ENTRENADOR",
        ],
        "Best" => ["Best", "Лучшие", "最善", "Meilleurs", "Mejores"],
        "Good" => ["Good", "Хорошие", "良い", "Bons", "Buenas"],
        "Inaccuracies" => [
            "Inaccuracies",
            "Неточности",
            "不正確",
            "Imprécisions",
            "Imprecisiones",
        ],
        "Mistakes" => ["Mistakes", "Ошибки", "ミス", "Erreurs", "Errores"],
        "Blunders" => [
            "Blunders",
            "Грубые ошибки",
            "大きなミス",
            "Gaffes",
            "Errores graves",
        ],
        "No moves to review yet." => [
            "No moves to review yet.",
            "Пока нет ходов для разбора.",
            "まだ振り返る手はありません。",
            "Aucun coup à analyser.",
            "Aún no hay jugadas para revisar.",
        ],
        "ONLINE THEORY" => [
            "ONLINE THEORY",
            "ТЕОРИЯ ИЗ ИНТЕРНЕТА",
            "オンライン定跡",
            "THÉORIE EN LIGNE",
            "TEORÍA EN LÍNEA",
        ],
        "Make a move to check theory online." => [
            "Make a move to check theory online.",
            "Сделайте ход, чтобы проверить его по базе дебютов.",
            "指すとオンライン定跡を調べます。",
            "Jouez un coup pour consulter la théorie en ligne.",
            "Haz una jugada para consultar la teoría en línea.",
        ],
        "Checking the master opening database…" => [
            "Checking the master opening database…",
            "Проверяю базу партий мастеров…",
            "マスター棋譜のデータベースを検索中…",
            "Recherche dans la base des parties de maîtres…",
            "Consultando la base de partidas de maestros…",
        ],
        "Opening theory lookup is limited to the first 20 moves." => [
            "Opening theory lookup is limited to the first 20 moves.",
            "Поиск дебютной теории выполняется только до 20-го хода.",
            "定跡検索は最初の20手までです。",
            "La recherche théorique est limitée aux 20 premiers coups.",
            "La búsqueda de teoría se limita a las primeras 20 jugadas.",
        ],
        "No master-game theory was found for this move. That does not automatically make it a bad move." => [
            "No master-game theory was found for this move. That does not automatically make it a bad move.",
            "В базе партий мастеров нет теории для этой позиции. Это не значит, что ход плохой.",
            "マスター棋譜に定跡は見つかりません。悪い手とは限りません。",
            "Aucune théorie de maîtres trouvée pour ce coup. Cela ne signifie pas qu’il soit mauvais.",
            "No se encontró teoría de maestros para esta jugada. Eso no significa que sea mala.",
        ],
        "This move reaches {opening} (ECO {eco}). Lichess records {games} master games from here; a common reply is {reply} ({reply_games} games). That established continuation is what makes it theory—not a guarantee it is best." => [
            "This move reaches {opening} (ECO {eco}). Lichess records {games} master games from here; a common reply is {reply} ({reply_games} games). That established continuation is what makes it theory—not a guarantee it is best.",
            "Этот ход приводит к позиции «{opening}» (ECO {eco}). В базе Lichess есть {games} партий мастеров из этой позиции; частый ответ — {reply} ({reply_games} партий). Это устоявшееся продолжение, но не гарантия лучшего хода.",
            "この手で{opening}（ECO {eco}）になります。Lichessにはこの局面からのマスター棋譜が{games}局あり、よくある応手は{reply}（{reply_games}局）です。定跡として研究されていますが、最善手の保証ではありません。",
            "Ce coup mène à {opening} (ECO {eco}). Lichess recense {games} parties de maîtres depuis cette position ; une réponse fréquente est {reply} ({reply_games} parties). Cette suite est théorique car elle est établie, sans garantir le meilleur coup.",
            "Esta jugada llega a {opening} (ECO {eco}). Lichess registra {games} partidas de maestros desde esta posición; una respuesta habitual es {reply} ({reply_games} partidas). Es teoría por ser una línea estudiada, no porque garantice la mejor jugada.",
        ],
        "a well-studied position" => [
            "a well-studied position",
            "изученному мастерами положению",
            "研究された局面",
            "une position très étudiée",
            "una posición muy estudiada",
        ],
        "Online opening lookup failed" => [
            "Online opening lookup failed",
            "Не удалось проверить онлайн-базу дебютов",
            "オンライン定跡の検索に失敗しました",
            "Échec de la recherche de théorie en ligne",
            "No se pudo consultar la teoría en línea",
        ],
        "Estimated rating" => [
            "Estimated rating",
            "Примерный рейтинг",
            "推定レート",
            "Classement estimé",
            "Elo aproximado",
        ],
        "Could not load saved ELO" => [
            "Could not load saved ELO",
            "Не удалось загрузить Эло",
            "保存したELOを読み込めません",
            "Impossible de charger l’Elo",
            "No se pudo cargar el Elo",
        ],
        "Could not save ELO" => [
            "Could not save ELO",
            "Не удалось сохранить Эло",
            "ELOを保存できません",
            "Impossible d’enregistrer l’Elo",
            "No se pudo guardar el Elo",
        ],
        "Last result undone · ELO restored" => [
            "Last result undone · ELO restored",
            "Результат отменён · Эло восстановлено",
            "結果を取消 · ELOを復元",
            "Résultat annulé · Elo restauré",
            "Resultado anulado · Elo restaurado",
        ],
        _ => return english,
    };
    values[language.index()]
}

fn opening_theory_text(state: &OpeningState, language: Language) -> String {
    match state {
        OpeningState::Idle => tr(language, "Make a move to check theory online.").to_owned(),
        OpeningState::Loading => tr(language, "Checking the master opening database…").to_owned(),
        OpeningState::NotInOpening => {
            tr(language, "Opening theory lookup is limited to the first 20 moves.").to_owned()
        }
        OpeningState::Failed(error) => {
            format!("{}: {error}", tr(language, "Online opening lookup failed"))
        }
        OpeningState::Ready(note) if !note.is_theoretical || note.games == 0 => {
            tr(
                language,
                "No master-game theory was found for this move. That does not automatically make it a bad move.",
            )
            .to_owned()
        }
        OpeningState::Ready(note) => {
            let opening = note
                .opening
                .as_deref()
                .unwrap_or(tr(language, "a well-studied position"));
            let eco = note.eco.as_deref().unwrap_or("—");
            let common_reply = note.common_reply.as_deref().unwrap_or("—");
            tr(
                language,
                "This move reaches {opening} (ECO {eco}). Lichess records {games} master games from here; a common reply is {reply} ({reply_games} games). That established continuation is what makes it theory—not a guarantee it is best.",
            )
            .replace("{opening}", opening)
            .replace("{eco}", eco)
            .replace("{games}", &note.games.to_string())
            .replace("{reply}", common_reply)
            .replace("{reply_games}", &note.common_reply_games.to_string())
        }
    }
}

fn wrapped_text_lines(text: &str, max_width: f32, font_size: u16, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut truncated = false;

    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure_text(&candidate, None, font_size, 1.0).width <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            if lines.len() == max_lines {
                truncated = true;
                break;
            }
        }
        for character in word.chars() {
            let candidate = format!("{current}{character}");
            if !current.is_empty()
                && measure_text(&candidate, None, font_size, 1.0).width > max_width
            {
                lines.push(std::mem::take(&mut current));
                if lines.len() == max_lines {
                    truncated = true;
                    break;
                }
            }
            current.push(character);
        }
        if truncated {
            break;
        }
    }

    if !current.is_empty() && lines.len() < max_lines {
        lines.push(current);
    } else if !current.is_empty() {
        truncated = true;
    }
    if truncated {
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

fn draw_opening_theory(
    state: &OpeningState,
    language: Language,
    x: f32,
    y: f32,
    font_size: u16,
    max_lines: usize,
) {
    let text = opening_theory_text(state, language);
    let color = match state {
        OpeningState::Ready(note) if note.is_theoretical => TEXT,
        OpeningState::Failed(_) => Color::new(0.98, 0.58, 0.43, 1.0),
        _ => MUTED,
    };
    for (index, line) in wrapped_text_lines(&text, 266.0, font_size, max_lines)
        .into_iter()
        .enumerate()
    {
        draw_text(
            &line,
            x,
            y + index as f32 * (font_size as f32 + 3.0),
            font_size as f32,
            color,
        );
    }
}

fn language_picker(language: &mut Language) {
    for (index, (candidate, label)) in Language::ALL.into_iter().enumerate() {
        let x = 710.0 + index as f32 * 64.0;
        if draw_button(label, x, 20.0, 56.0, 34.0, candidate == *language) {
            *language = candidate;
        }
    }
}

fn choose_bot_move_at(game: &Game, side: Side, depth: u8) -> Option<Move> {
    if game.turn != side {
        return None;
    }
    let mut moves = game.legal_moves();
    if moves.is_empty() {
        return None;
    }
    moves.sort_by_key(|mv| std::cmp::Reverse(move_order(game, *mv)));
    if depth == 0 {
        let board_key = game
            .board
            .iter()
            .flatten()
            .fold(game.halfmove as usize, |key, piece| {
                let piece_key = piece.map_or(0, |piece| {
                    let side_key = if piece.side == Side::White { 1 } else { 7 };
                    (piece.kind as usize + 1) * side_key
                });
                key.wrapping_mul(31).wrapping_add(piece_key)
            });
        return moves.get(board_key % moves.len()).copied();
    }

    let mut best_move = None;
    let mut best_score = i32::MIN;
    let mut alpha = i32::MIN;
    for mv in moves {
        let mut next = game.clone();
        next.apply_move(mv);
        let score = minimax(&next, depth, alpha, i32::MAX, side);
        if score > best_score {
            best_score = score;
            best_move = Some(mv);
        }
        alpha = alpha.max(best_score);
    }
    best_move
}

fn choose_hint_move(game: &Game, side: Side, difficulty: Difficulty) -> Option<Move> {
    let suggested = choose_bot_move_at(game, side, difficulty.depth())?;
    playable_hint(game, suggested)
}

fn playable_hint(game: &Game, suggested: Move) -> Option<Move> {
    if suggested.promote.is_some() && suggested.promote != Some(Kind::Queen) {
        return game.legal_moves().into_iter().find(|mv| {
            mv.from == suggested.from && mv.to == suggested.to && mv.promote == Some(Kind::Queen)
        });
    }
    Some(suggested)
}

fn review_move(game: &Game, played: Move, side: Side) -> MoveQuality {
    let mut best = i32::MIN;
    let mut played_score = i32::MIN;
    for candidate in game.legal_moves() {
        let mut next = game.clone();
        next.apply_move(candidate);
        let score = minimax(&next, 1, i32::MIN, i32::MAX, side);
        best = best.max(score);
        if candidate == played {
            played_score = score;
        }
    }
    let loss = best.saturating_sub(played_score).max(0);
    match loss {
        0..=25 => MoveQuality::Best,
        26..=100 => MoveQuality::Good,
        101..=250 => MoveQuality::Inaccuracy,
        251..=500 => MoveQuality::Mistake,
        _ => MoveQuality::Blunder,
    }
}

fn clear_opening_lookup(generation: &mut u64, state: &mut OpeningState) {
    *generation = generation.wrapping_add(1);
    *state = OpeningState::Idle;
}

fn request_opening_lookup(
    explorer: &OpeningExplorer,
    game: &Game,
    played: Move,
    generation: &mut u64,
    state: &mut OpeningState,
) {
    *generation = generation.wrapping_add(1);
    if game.fullmove > 20 {
        *state = OpeningState::NotInOpening;
        return;
    }

    *state = OpeningState::Loading;
    if let Err(error) = explorer.request(*generation, game.fen(), played.uci()) {
        *state = OpeningState::Failed(error);
    }
}

const BOARD_X: f32 = 42.0;
const BOARD_Y: f32 = 100.0;
const CELL: f32 = 78.0;
const BOARD_SIZE: f32 = CELL * 8.0;
const MOVE_ANIMATION_SECONDS: f64 = 0.24;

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

fn game_status(game: &Game, language: Language) -> (String, bool) {
    let moves = game.legal_moves();
    if moves.is_empty() {
        if game.in_check(game.turn) {
            let winner = match game.turn.opposite() {
                Side::White => "White",
                Side::Black => "Black",
            };
            (
                format!(
                    "{} — {} {}",
                    tr(language, "Checkmate"),
                    tr(language, winner),
                    tr(language, "wins")
                ),
                true,
            )
        } else {
            (tr(language, "Draw by stalemate").to_owned(), true)
        }
    } else if game.halfmove >= 100 {
        (tr(language, "Draw by fifty-move rule").to_owned(), true)
    } else if game.in_check(game.turn) {
        let side = match game.turn {
            Side::White => "White",
            Side::Black => "Black",
        };
        (
            format!("{} {}", tr(language, side), tr(language, "is in check")),
            false,
        )
    } else {
        let side = match game.turn {
            Side::White => "White",
            Side::Black => "Black",
        };
        (
            format!("{} {}", tr(language, side), tr(language, "to move")),
            false,
        )
    }
}

fn draw_piece(piece: Piece, x: f32, y: f32) {
    let (body, trim, shade, sparkle) = match piece.side {
        Side::White => (
            Color::new(0.94, 0.88, 0.72, 1.0),
            Color::new(0.48, 0.35, 0.21, 1.0),
            Color::new(0.70, 0.59, 0.42, 1.0),
            Color::new(1.0, 0.98, 0.91, 1.0),
        ),
        Side::Black => (
            Color::new(0.16, 0.22, 0.28, 1.0),
            Color::new(0.70, 0.73, 0.66, 1.0),
            Color::new(0.27, 0.34, 0.39, 1.0),
            Color::new(0.88, 0.86, 0.74, 1.0),
        ),
    };
    let outlined_triangle = |a: Vec2, b: Vec2, c: Vec2| {
        draw_triangle(a, b, c, body);
        draw_triangle_lines(a, b, c, 1.2, trim);
    };

    draw_ellipse(
        x,
        y + 22.0,
        29.0,
        8.0,
        0.0,
        Color::new(0.02, 0.03, 0.04, 0.38),
    );
    draw_ellipse(x, y + 19.0, 28.0, 7.0, 0.0, trim);
    draw_ellipse(x - 1.0, y + 17.0, 25.0, 5.5, 0.0, body);
    draw_ellipse(x, y + 15.0, 18.0, 4.0, 0.0, shade);
    draw_ellipse(x, y + 13.0, 15.0, 3.2, 0.0, body);
    draw_rectangle(x - 11.0, y + 7.0, 22.0, 7.0, body);
    draw_line(x - 11.0, y + 7.0, x + 11.0, y + 7.0, 1.2, trim);
    draw_line(x - 17.0, y + 19.0, x + 17.0, y + 19.0, 1.0, sparkle);

    match piece.kind {
        Kind::Pawn => {
            outlined_triangle(
                vec2(x - 12.0, y + 9.0),
                vec2(x + 12.0, y + 9.0),
                vec2(x, y - 6.0),
            );
            draw_ellipse(x, y + 2.0, 9.0, 3.5, 0.0, trim);
            draw_ellipse(x, y, 7.0, 2.4, 0.0, sparkle);
            draw_circle(x, y - 13.0, 8.0, trim);
            draw_circle(x - 1.0, y - 14.0, 6.5, body);
            draw_circle(x - 3.0, y - 17.0, 2.2, sparkle);
            draw_circle_lines(x, y - 13.0, 7.8, 0.8, shade);
        }
        Kind::Rook => {
            draw_rectangle(x - 12.0, y - 12.0, 24.0, 21.0, body);
            draw_rectangle_lines(x - 12.0, y - 12.0, 24.0, 21.0, 1.3, trim);
            draw_rectangle(x - 15.0, y - 16.0, 30.0, 5.0, trim);
            draw_rectangle(x - 14.0, y - 23.0, 7.0, 9.0, body);
            draw_rectangle(x - 3.5, y - 23.0, 7.0, 9.0, body);
            draw_rectangle(x + 7.0, y - 23.0, 7.0, 9.0, body);
            draw_rectangle_lines(x - 14.0, y - 23.0, 7.0, 9.0, 1.0, trim);
            draw_rectangle_lines(x - 3.5, y - 23.0, 7.0, 9.0, 1.0, trim);
            draw_rectangle_lines(x + 7.0, y - 23.0, 7.0, 9.0, 1.0, trim);
            draw_line(x - 9.0, y - 8.0, x + 9.0, y - 8.0, 1.0, sparkle);
            for slot_x in [-7.0, 0.0, 7.0] {
                draw_rectangle(slot_x + x - 1.2, y - 3.0, 2.4, 9.0, shade);
                draw_line(
                    slot_x + x - 0.5,
                    y - 2.0,
                    slot_x + x - 0.5,
                    y + 4.0,
                    0.7,
                    sparkle,
                );
            }
        }
        Kind::Knight => {
            outlined_triangle(
                vec2(x - 14.0, y + 9.0),
                vec2(x + 14.0, y + 9.0),
                vec2(x + 2.0, y - 13.0),
            );
            outlined_triangle(
                vec2(x - 5.0, y - 9.0),
                vec2(x + 11.0, y - 8.0),
                vec2(x + 7.0, y - 22.0),
            );
            outlined_triangle(
                vec2(x + 6.0, y - 15.0),
                vec2(x + 18.0, y - 8.0),
                vec2(x + 7.0, y - 6.0),
            );
            outlined_triangle(
                vec2(x - 4.0, y - 9.0),
                vec2(x + 7.0, y - 22.0),
                vec2(x - 8.0, y - 14.0),
            );
            draw_line(x - 2.0, y - 9.0, x + 7.0, y - 17.0, 2.0, shade);
            draw_circle(x + 9.0, y - 12.0, 1.7, trim);
            draw_circle(x + 9.5, y - 12.5, 0.7, sparkle);
            draw_line(x + 10.0, y - 7.0, x + 15.0, y - 7.0, 1.0, trim);
            draw_line(x - 7.0, y - 4.0, x - 1.0, y + 4.0, 1.2, sparkle);
            draw_line(x - 3.0, y - 7.0, x + 3.0, y + 3.0, 1.2, sparkle);
        }
        Kind::Bishop => {
            outlined_triangle(
                vec2(x - 13.0, y + 9.0),
                vec2(x + 13.0, y + 9.0),
                vec2(x, y - 14.0),
            );
            outlined_triangle(
                vec2(x - 10.0, y - 7.0),
                vec2(x + 10.0, y - 7.0),
                vec2(x, y - 23.0),
            );
            draw_ellipse(x, y - 10.0, 11.0, 3.0, 0.0, trim);
            draw_circle(x, y - 22.0, 3.3, trim);
            draw_circle(x - 1.0, y - 23.0, 1.6, sparkle);
            draw_line(x - 5.5, y - 7.0, x + 5.0, y + 3.0, 2.0, sparkle);
            draw_line(x - 2.5, y - 9.0, x + 4.0, y - 3.0, 1.0, trim);
            draw_line(x - 8.0, y + 2.0, x + 8.0, y + 2.0, 0.8, shade);
        }
        Kind::Queen => {
            outlined_triangle(
                vec2(x - 16.0, y + 9.0),
                vec2(x + 16.0, y + 9.0),
                vec2(x, y - 11.0),
            );
            draw_line(x - 8.0, y + 1.0, x + 8.0, y + 1.0, 1.0, sparkle);
            draw_ellipse(x, y - 11.0, 15.0, 3.5, 0.0, trim);
            draw_rectangle(x - 14.0, y - 16.0, 28.0, 4.0, trim);
            for (dx, tip_y) in [
                (-12.0, -21.0),
                (-6.0, -18.0),
                (0.0, -25.0),
                (6.0, -18.0),
                (12.0, -21.0),
            ] {
                outlined_triangle(
                    vec2(x + dx - 3.5, y - 15.0),
                    vec2(x + dx + 3.5, y - 15.0),
                    vec2(x + dx, y + tip_y),
                );
                draw_circle(x + dx, y + tip_y, 2.0, trim);
                draw_circle(x + dx - 0.5, y + tip_y - 0.5, 0.8, sparkle);
            }
        }
        Kind::King => {
            outlined_triangle(
                vec2(x - 14.0, y + 9.0),
                vec2(x + 14.0, y + 9.0),
                vec2(x, y - 12.0),
            );
            draw_line(x - 8.0, y + 1.0, x + 8.0, y + 1.0, 1.0, sparkle);
            draw_rectangle(x - 12.0, y - 16.0, 24.0, 5.0, trim);
            draw_rectangle(x - 8.0, y - 21.0, 16.0, 5.0, body);
            draw_rectangle_lines(x - 8.0, y - 21.0, 16.0, 5.0, 0.8, trim);
            draw_rectangle(x - 2.0, y - 29.0, 4.0, 17.0, body);
            draw_rectangle(x - 7.0, y - 25.0, 14.0, 4.0, body);
            draw_line(x, y - 28.0, x, y - 12.0, 1.0, sparkle);
            draw_line(x - 6.0, y - 24.0, x + 6.0, y - 24.0, 1.0, trim);
        }
    }
}

fn match_status(game: &Game, player_side: Side, language: Language) -> (String, bool) {
    let (status, ended) = game_status(game, language);
    if ended {
        if game.legal_moves().is_empty() && game.in_check(game.turn) {
            let winner = if game.turn == player_side {
                "Bot"
            } else {
                "You"
            };
            (
                format!("{} {}", tr(language, winner), tr(language, "wins")),
                true,
            )
        } else {
            (status, true)
        }
    } else if game.in_check(game.turn) {
        if game.turn == player_side {
            (tr(language, "Your king is in check").to_owned(), false)
        } else {
            (tr(language, "Bot is in check").to_owned(), false)
        }
    } else if game.turn == player_side {
        (tr(language, "Your move").to_owned(), false)
    } else {
        (tr(language, "Bot is thinking…").to_owned(), false)
    }
}

fn make_animation(game: &Game, mv: Move) -> MoveAnimation {
    let piece = game.piece_at(mv.from.0, mv.from.1).unwrap();
    let piece = if piece.kind == Kind::Pawn && (mv.to.1 == 0 || mv.to.1 == 7) {
        Piece {
            side: piece.side,
            kind: mv.promote.unwrap_or(Kind::Queen),
        }
    } else {
        piece
    };
    MoveAnimation {
        piece,
        mv,
        started_at: get_time(),
    }
}

fn animation_progress(animation: MoveAnimation) -> f64 {
    ((get_time() - animation.started_at) / MOVE_ANIMATION_SECONDS).clamp(0.0, 1.0)
}

fn remote_move(game: &Game, remote: RemoteMove) -> Option<Move> {
    let promotion = match remote.promotion {
        Some('q') => Some(Kind::Queen),
        Some('r') => Some(Kind::Rook),
        Some('b') => Some(Kind::Bishop),
        Some('n') => Some(Kind::Knight),
        _ => None,
    };
    game.legal_moves().into_iter().find(|mv| {
        mv.from == (remote.from_x as i32, remote.from_y as i32)
            && mv.to == (remote.to_x as i32, remote.to_y as i32)
            && (mv.promote == promotion || (mv.promote.is_none() && promotion.is_none()))
    })
}

fn network_move(mv: Move) -> RemoteMove {
    RemoteMove {
        from_x: mv.from.0 as u8,
        from_y: mv.from.1 as u8,
        to_x: mv.to.0 as u8,
        to_y: mv.to.1 as u8,
        promotion: mv.promote.map(|kind| match kind {
            Kind::Queen => 'q',
            Kind::Rook => 'r',
            Kind::Bishop => 'b',
            Kind::Knight => 'n',
            _ => '-',
        }),
    }
}

fn draw_side_selection(language: &mut Language) -> Option<Side> {
    clear_background(BG);
    language_picker(language);
    draw_text("RUST CHESS", 350.0, 115.0, 44.0, TEXT);
    draw_text(
        tr(
            *language,
            "Choose your side. The computer will play the other color.",
        ),
        278.0,
        154.0,
        19.0,
        MUTED,
    );
    draw_rectangle(210.0, 210.0, 640.0, 330.0, PANEL);
    draw_text(tr(*language, "YOUR SIDE"), 460.0, 253.0, 17.0, ACCENT);
    draw_piece(
        Piece {
            side: Side::White,
            kind: Kind::King,
        },
        400.0,
        337.0,
    );
    draw_piece(
        Piece {
            side: Side::Black,
            kind: Kind::King,
        },
        660.0,
        337.0,
    );
    draw_text(tr(*language, "WHITE"), 365.0, 399.0, 18.0, TEXT);
    draw_text(tr(*language, "BLACK"), 625.0, 399.0, 18.0, TEXT);
    if draw_button(
        tr(*language, "PLAY AS WHITE"),
        280.0,
        445.0,
        230.0,
        54.0,
        true,
    ) {
        return Some(Side::White);
    }
    if draw_button(
        tr(*language, "PLAY AS BLACK"),
        550.0,
        445.0,
        230.0,
        54.0,
        true,
    ) {
        return Some(Side::Black);
    }
    draw_text(
        tr(
            *language,
            "The bot thinks ahead and looks for safe captures.",
        ),
        344.0,
        600.0,
        17.0,
        MUTED,
    );
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GameMode {
    Bot,
    Host,
    Join,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Mode,
    Difficulty,
    BotSide,
    JoinAddress,
    Game,
}

fn draw_mode_selection(language: &mut Language) -> Option<GameMode> {
    clear_background(BG);
    language_picker(language);
    draw_text("RUST CHESS", 350.0, 105.0, 44.0, TEXT);
    draw_text(
        tr(*language, "A little strategy goes a long way."),
        365.0,
        145.0,
        19.0,
        MUTED,
    );
    draw_rectangle(250.0, 185.0, 560.0, 425.0, PANEL);
    draw_text(
        tr(*language, "CHOOSE YOUR GAME"),
        420.0,
        225.0,
        17.0,
        ACCENT,
    );
    if draw_button(
        tr(*language, "PLAY AGAINST BOT"),
        310.0,
        255.0,
        440.0,
        62.0,
        true,
    ) {
        return Some(GameMode::Bot);
    }
    draw_text(
        tr(*language, "Three strengths · Elo · move hints"),
        386.0,
        340.0,
        15.0,
        MUTED,
    );
    if draw_button(
        tr(*language, "HOST WITH PORTHOLE"),
        310.0,
        378.0,
        440.0,
        58.0,
        false,
    ) {
        return Some(GameMode::Host);
    }
    if draw_button(
        tr(*language, "JOIN WITH PORTHOLE"),
        310.0,
        455.0,
        440.0,
        58.0,
        false,
    ) {
        return Some(GameMode::Join);
    }
    draw_text(
        tr(
            *language,
            "Play locally with a friend or connect through Porthole.",
        ),
        340.0,
        560.0,
        16.0,
        MUTED,
    );
    None
}

fn draw_difficulty_selection(rating: PlayerRating, language: &mut Language) -> Option<Difficulty> {
    clear_background(BG);
    language_picker(language);
    draw_text(
        tr(*language, "CHOOSE YOUR OPPONENT"),
        310.0,
        117.0,
        34.0,
        TEXT,
    );
    draw_text(
        &format!("{}  {} ELO", tr(*language, "Your rating"), rating.elo),
        432.0,
        157.0,
        18.0,
        ACCENT,
    );
    draw_rectangle(235.0, 195.0, 590.0, 395.0, PANEL);
    let options = [
        (
            Difficulty::Easy,
            "CASUAL",
            "A relaxed game to learn.",
            Color::new(0.35, 0.70, 0.55, 1.0),
        ),
        (
            Difficulty::Medium,
            "CLUB",
            "Looks ahead and punishes mistakes.",
            Color::new(0.82, 0.65, 0.32, 1.0),
        ),
        (
            Difficulty::Hard,
            "EXPERT",
            "Deeper search. No easy gifts.",
            Color::new(0.80, 0.40, 0.38, 1.0),
        ),
    ];
    for (index, (difficulty, title, description, color)) in options.into_iter().enumerate() {
        let y = 225.0 + index as f32 * 112.0;
        draw_rectangle(265.0, y, 530.0, 92.0, Color::new(0.13, 0.17, 0.23, 1.0));
        draw_circle(297.0, y + 31.0, 8.0, color);
        draw_text(tr(*language, title), 319.0, y + 37.0, 20.0, TEXT);
        draw_text(tr(*language, description), 319.0, y + 64.0, 15.0, MUTED);
        draw_text(
            &format!("~{} ELO", difficulty.elo()),
            668.0,
            y + 39.0,
            18.0,
            color,
        );
        if button_clicked(265.0, y, 530.0, 92.0) {
            return Some(difficulty);
        }
    }
    draw_text(
        tr(
            *language,
            "Ratings are approximate bot strengths. Your ELO updates after each game.",
        ),
        286.0,
        632.0,
        15.0,
        MUTED,
    );
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinAction {
    Connect,
    Back,
}

fn address_character(character: char) -> Option<char> {
    if character.is_ascii_graphic() {
        return Some(character);
    }

    let uppercase = character.is_uppercase();
    let mapped = match character.to_lowercase().next()? {
        'й' => 'q',
        'ц' => 'w',
        'у' => 'e',
        'к' => 'r',
        'е' => 't',
        'н' => 'y',
        'г' => 'u',
        'ш' => 'i',
        'щ' => 'o',
        'з' => 'p',
        'х' => '[',
        'ъ' => ']',
        'ф' => 'a',
        'ы' => 's',
        'в' => 'd',
        'а' => 'f',
        'п' => 'g',
        'р' => 'h',
        'о' => 'j',
        'л' => 'k',
        'д' => 'l',
        'ж' => ';',
        'э' => '\'',
        'я' => 'z',
        'ч' => 'x',
        'с' => 'c',
        'м' => 'v',
        'и' => 'b',
        'т' => 'n',
        'ь' => 'm',
        'б' => ',',
        'ю' => '.',
        'ё' => '`',
        _ => return None,
    };
    if !uppercase {
        return Some(mapped);
    }
    Some(match mapped {
        '[' => '{',
        ']' => '}',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '`' => '~',
        letter => letter.to_ascii_uppercase(),
    })
}

fn draw_join_screen(
    address: &mut String,
    message: &str,
    focused: &mut bool,
    language: &mut Language,
) -> Option<JoinAction> {
    let input_x = 270.0;
    let input_y = 271.0;
    let input_width = 520.0;
    let input_height = 40.0;
    if is_mouse_button_pressed(MouseButton::Left) {
        let (mouse_x, mouse_y) = mouse_position();
        *focused = mouse_x >= input_x
            && mouse_x <= input_x + input_width
            && mouse_y >= input_y
            && mouse_y <= input_y + input_height;
    }
    if *focused {
        while let Some(character) = get_char_pressed() {
            if let Some(character) = address_character(character) {
                if address.len() < 253 {
                    address.push(character);
                }
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            address.pop();
        }
    }

    clear_background(BG);
    language_picker(language);
    draw_text(
        tr(*language, "JOIN A PORTHOLE GAME"),
        300.0,
        160.0,
        34.0,
        TEXT,
    );
    draw_text(
        tr(
            *language,
            "Join the host's Porthole lobby first, then enter its TCP address.",
        ),
        290.0,
        205.0,
        18.0,
        MUTED,
    );
    draw_rectangle(250.0, 255.0, 560.0, 72.0, PANEL);
    draw_rectangle_lines(
        input_x,
        input_y,
        input_width,
        input_height,
        1.5,
        if *focused { ACCENT } else { MUTED },
    );
    let display = if address.is_empty() {
        tr(*language, "host:port")
    } else {
        address.as_str()
    };
    draw_text(
        display,
        284.0,
        299.0,
        20.0,
        if address.is_empty() { MUTED } else { TEXT },
    );
    if *focused && (get_time() * 2.0) as i32 % 2 == 0 {
        let text_width = measure_text(display, None, 20, 1.0).width;
        draw_line(
            284.0 + text_width + 2.0,
            279.0,
            284.0 + text_width + 2.0,
            307.0,
            1.2,
            ACCENT,
        );
    }
    draw_text(
        tr(*language, "Example: porthole-host.example:7777"),
        280.0,
        365.0,
        16.0,
        MUTED,
    );
    draw_text(
        message,
        280.0,
        410.0,
        16.0,
        Color::new(0.98, 0.58, 0.43, 1.0),
    );
    if draw_button(tr(*language, "CONNECT"), 520.0, 470.0, 205.0, 52.0, true)
        || is_key_pressed(KeyCode::Enter)
    {
        return Some(JoinAction::Connect);
    }
    if draw_button(tr(*language, "BACK"), 285.0, 470.0, 205.0, 52.0, false) {
        return Some(JoinAction::Back);
    }
    None
}

struct GameView<'a> {
    selected: Option<(i32, i32)>,
    last_move: Option<Move>,
    flipped: bool,
    player_side: Side,
    mode: GameMode,
    difficulty: Difficulty,
    rating: PlayerRating,
    connected: bool,
    network_note: &'a str,
    rating_notice: &'a str,
    animation: Option<MoveAnimation>,
    hint: Option<Move>,
    review: ReviewStats,
    opening: &'a OpeningState,
}

fn draw_game(game: &Game, view: GameView<'_>, language: &mut Language) {
    let GameView {
        selected,
        last_move,
        flipped,
        player_side,
        mode,
        difficulty,
        rating,
        connected,
        network_note,
        rating_notice,
        animation,
        hint,
        review,
        opening,
    } = view;
    clear_background(BG);
    language_picker(language);
    let language = *language;
    draw_text("RUST CHESS", 42.0, 52.0, 32.0, TEXT);
    draw_text(
        tr(language, "A little strategy goes a long way."),
        235.0,
        50.0,
        17.0,
        MUTED,
    );
    draw_line(
        42.0,
        72.0,
        1038.0,
        72.0,
        1.0,
        Color::new(0.22, 0.27, 0.34, 1.0),
    );

    let (mut status, ended) = match_status(game, player_side, language);
    if !ended && mode != GameMode::Bot {
        if !connected {
            status = if mode == GameMode::Host {
                format!("{} {PORT}", tr(language, "Waiting on TCP port"))
            } else {
                tr(language, "Connecting to host").to_owned()
            };
        } else if game.turn != player_side {
            status = tr(language, "Opponent's move").to_owned();
        }
    }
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
            if hint.is_some_and(|mv| mv.from == (x, y) || mv.to == (x, y)) {
                draw_rectangle(
                    px + 3.0,
                    py + 3.0,
                    CELL - 6.0,
                    CELL - 6.0,
                    Color::new(0.24, 0.67, 0.94, 0.32),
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
            let is_animation_destination = animation.is_some_and(|animation| {
                animation.mv.to == (x, y) && animation_progress(animation) < 1.0
            });
            if !is_animation_destination {
                if let Some(piece) = game.piece_at(x, y) {
                    draw_piece(piece, px + CELL / 2.0, py + CELL / 2.0);
                }
            }
        }
    }

    if let Some(animation) = animation {
        let progress = animation_progress(animation);
        if progress < 1.0 {
            let eased = progress * progress * (3.0 - 2.0 * progress);
            let (from_x, from_y) =
                board_position(animation.mv.from.0, animation.mv.from.1, flipped);
            let (to_x, to_y) = board_position(animation.mv.to.0, animation.mv.to.1, flipped);
            let x = from_x + (to_x - from_x) * eased as f32 + CELL / 2.0;
            let y = from_y + (to_y - from_y) * eased as f32 + CELL / 2.0;
            draw_piece(animation.piece, x, y);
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
    draw_text(
        tr(language, "MATCH"),
        side_x + 24.0,
        BOARD_Y + 38.0,
        15.0,
        ACCENT,
    );
    draw_text(&status, side_x + 24.0, BOARD_Y + 76.0, 22.0, TEXT);
    draw_text(
        if mode == GameMode::Bot {
            tr(language, "You vs. computer")
        } else {
            tr(language, "You vs. Porthole player")
        },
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
    if mode == GameMode::Bot {
        draw_text(
            &format!(
                "{}  ·  ~{} ELO",
                tr(language, difficulty.label()),
                difficulty.elo()
            ),
            side_x + 24.0,
            BOARD_Y + 168.0,
            17.0,
            ACCENT,
        );
        draw_text(
            &format!("{}  {}", tr(language, "Your rating"), rating.elo),
            side_x + 24.0,
            BOARD_Y + 198.0,
            16.0,
            TEXT,
        );
        draw_text(
            &format!(
                "{} wins  ·  {} draws  ·  {} losses",
                rating.wins, rating.draws, rating.losses
            ),
            side_x + 24.0,
            BOARD_Y + 224.0,
            13.0,
            MUTED,
        );
        if !rating_notice.is_empty() {
            draw_text(rating_notice, side_x + 24.0, BOARD_Y + 247.0, 12.0, MUTED);
        }
    } else {
        draw_text(
            tr(language, "ONLINE MATCH"),
            side_x + 24.0,
            BOARD_Y + 168.0,
            17.0,
            ACCENT,
        );
        draw_text(
            tr(language, "Host: White  ·  Guest: Black"),
            side_x + 24.0,
            BOARD_Y + 198.0,
            14.0,
            MUTED,
        );
        draw_text(network_note, side_x + 24.0, BOARD_Y + 224.0, 13.0, MUTED);
    }
    if ended {
        draw_text(
            tr(language, "COACH REVIEW"),
            side_x + 24.0,
            BOARD_Y + 267.0,
            15.0,
            ACCENT,
        );
        if review == ReviewStats::default() {
            draw_text(
                tr(language, "No moves to review yet."),
                side_x + 24.0,
                BOARD_Y + 300.0,
                14.0,
                TEXT,
            );
        } else {
            draw_text(
                &format!("{}  {}", tr(language, "Best"), review.best),
                side_x + 24.0,
                BOARD_Y + 293.0,
                15.0,
                TEXT,
            );
            draw_text(
                &format!("{}  {}", tr(language, "Good"), review.good),
                side_x + 24.0,
                BOARD_Y + 312.0,
                15.0,
                TEXT,
            );
            draw_text(
                &format!("{}  {}", tr(language, "Inaccuracies"), review.inaccuracies),
                side_x + 24.0,
                BOARD_Y + 331.0,
                15.0,
                MUTED,
            );
            draw_text(
                &format!("{}  {}", tr(language, "Mistakes"), review.mistakes),
                side_x + 24.0,
                BOARD_Y + 350.0,
                15.0,
                MUTED,
            );
            draw_text(
                &format!("{}  {}", tr(language, "Blunders"), review.blunders),
                side_x + 24.0,
                BOARD_Y + 369.0,
                15.0,
                Color::new(0.98, 0.49, 0.39, 1.0),
            );
        }
        draw_text(
            tr(language, "ONLINE THEORY"),
            side_x + 24.0,
            BOARD_Y + 386.0,
            13.0,
            ACCENT,
        );
        draw_opening_theory(opening, language, side_x + 24.0, BOARD_Y + 406.0, 11, 4);
    } else {
        draw_text(
            tr(language, "ONLINE THEORY"),
            side_x + 24.0,
            BOARD_Y + 267.0,
            15.0,
            ACCENT,
        );
        draw_opening_theory(opening, language, side_x + 24.0, BOARD_Y + 295.0, 11, 6);
    }
    let controls_y = BOARD_Y + if ended { 470.0 } else { 395.0 };
    let _ = draw_button(
        tr(language, "NEW GAME"),
        side_x + 24.0,
        controls_y,
        266.0,
        44.0,
        true,
    );
    let _ = draw_button(
        tr(language, "FLIP BOARD"),
        side_x + 24.0,
        controls_y + 58.0,
        126.0,
        42.0,
        false,
    );
    let _ = draw_button(
        tr(language, "UNDO"),
        side_x + 164.0,
        controls_y + 58.0,
        126.0,
        42.0,
        false,
    );
    let _ = draw_button(
        if hint.is_some() {
            tr(language, "CLEAR HINT")
        } else {
            tr(language, "HINT")
        },
        side_x + 24.0,
        controls_y + 110.0,
        266.0,
        40.0,
        false,
    );
    draw_text(
        tr(
            language,
            "Esc Quit    R Restart    F Flip    U Undo    H Hint",
        ),
        42.0,
        768.0,
        14.0,
        MUTED,
    );
    if let Some(hint) = hint {
        draw_text(
            &format!(
                "{}: {}{} → {}{}",
                tr(language, "Suggested"),
                (b'a' + hint.from.0 as u8) as char,
                hint.from.1 + 1,
                (b'a' + hint.to.0 as u8) as char,
                hint.to.1 + 1
            ),
            625.0,
            768.0,
            14.0,
            ACCENT,
        );
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let font = load_ttf_font_from_bytes(include_bytes!("../assets/NotoSansJP.ttf"))
        .expect("embedded interface font must be valid");
    set_default_font(font);
    let mut game = Game::new();
    let mut selected = None;
    let mut last_move = None;
    let mut flipped = false;
    let mut screen = Screen::Mode;
    let mut language = Language::English;
    let mut mode = GameMode::Bot;
    let mut difficulty = Difficulty::Medium;
    let mut player_side = Side::White;
    let (mut rating, mut rating_notice) = match PlayerRating::load() {
        Ok(rating) => (rating, String::new()),
        Err(error) => (
            PlayerRating::new(),
            format!("{}: {error}", tr(language, "Could not load saved ELO")),
        ),
    };
    let mut rating_before_game = rating;
    let mut rating_recorded = false;
    let mut hint = None;
    let mut join_address = String::new();
    let mut join_message = String::new();
    let mut join_focused = true;
    let mut network_note = String::new();
    let mut network_connected = false;
    let mut network: Option<NetworkSession> = None;
    let mut animation = None;
    let mut pending_network_actions = VecDeque::new();
    let mut history: Vec<(Game, Option<Move>, usize)> = Vec::new();
    let mut reviews = Vec::new();
    let opening_explorer = OpeningExplorer::start();
    let mut opening_state = OpeningState::Idle;
    let mut opening_generation = 0;

    loop {
        if screen == Screen::Mode {
            if let Some(selected_mode) = draw_mode_selection(&mut language) {
                mode = selected_mode;
                game = Game::new();
                selected = None;
                last_move = None;
                history.clear();
                reviews.clear();
                clear_opening_lookup(&mut opening_generation, &mut opening_state);
                animation = None;
                pending_network_actions.clear();
                network_connected = false;
                network_note.clear();
                match mode {
                    GameMode::Bot => screen = Screen::Difficulty,
                    GameMode::Host => {
                        player_side = Side::White;
                        network = Some(NetworkSession::host());
                        network_note = tr(language, "Starting local listener...").to_owned();
                        screen = Screen::Game;
                    }
                    GameMode::Join => {
                        join_address.clear();
                        join_message.clear();
                        join_focused = true;
                        screen = Screen::JoinAddress;
                    }
                }
            }
            if is_key_pressed(KeyCode::Escape) {
                break;
            }
            next_frame().await;
            continue;
        }

        if screen == Screen::Difficulty {
            if let Some(selected_difficulty) = draw_difficulty_selection(rating, &mut language) {
                difficulty = selected_difficulty;
                screen = Screen::BotSide;
            }
            if is_key_pressed(KeyCode::Escape) {
                screen = Screen::Mode;
            }
            next_frame().await;
            continue;
        }

        if screen == Screen::BotSide {
            if let Some(side) = draw_side_selection(&mut language) {
                player_side = side;
                game = Game::new();
                selected = None;
                last_move = None;
                history.clear();
                reviews.clear();
                clear_opening_lookup(&mut opening_generation, &mut opening_state);
                animation = None;
                hint = None;
                rating_recorded = false;
                rating_before_game = rating;
                screen = Screen::Game;
            }
            if is_key_pressed(KeyCode::Escape) {
                screen = Screen::Mode;
            }
            next_frame().await;
            continue;
        }

        if screen == Screen::JoinAddress {
            if let Some(action) = draw_join_screen(
                &mut join_address,
                &join_message,
                &mut join_focused,
                &mut language,
            ) {
                match action {
                    JoinAction::Connect if !join_address.trim().is_empty() => {
                        mode = GameMode::Join;
                        player_side = Side::Black;
                        game = Game::new();
                        network = Some(NetworkSession::join(join_address.trim().to_owned()));
                        network_note = tr(language, "Connecting through Porthole...").to_owned();
                        network_connected = false;
                        history.clear();
                        reviews.clear();
                        clear_opening_lookup(&mut opening_generation, &mut opening_state);
                        last_move = None;
                        animation = None;
                        hint = None;
                        rating_recorded = false;
                        pending_network_actions.clear();
                        screen = Screen::Game;
                    }
                    JoinAction::Connect => {
                        join_message = tr(language, "Enter a host address and port.").to_owned()
                    }
                    JoinAction::Back => screen = Screen::Mode,
                }
            }
            if is_key_pressed(KeyCode::Escape) {
                screen = Screen::Mode;
            }
            next_frame().await;
            continue;
        }

        if animation
            .is_some_and(|move_animation: MoveAnimation| animation_progress(move_animation) >= 1.0)
        {
            animation = None;
        }

        loop {
            match opening_explorer.try_response() {
                Ok(response) if response.generation == opening_generation => {
                    opening_state = match response.result {
                        Ok(note) => OpeningState::Ready(note),
                        Err(error) => OpeningState::Failed(error),
                    };
                }
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if matches!(opening_state, OpeningState::Loading) {
                        opening_state = OpeningState::Failed(
                            "opening explorer worker stopped unexpectedly".to_owned(),
                        );
                    }
                    break;
                }
            }
        }

        let mut join_failed = false;
        if let Some(session) = &network {
            while let Ok(event) = session.events.try_recv() {
                match event {
                    NetworkEvent::Listening => {
                        network_note = format!("{} {PORT}", tr(language, "Porthole lobby: TCP"))
                    }
                    NetworkEvent::Connected => {
                        network_connected = true;
                        network_note = tr(language, "Porthole player connected").to_owned();
                    }
                    NetworkEvent::Action(action) => pending_network_actions.push_back(action),
                    NetworkEvent::Disconnected => {
                        network_connected = false;
                        network_note = tr(language, "Opponent disconnected").to_owned();
                    }
                    NetworkEvent::Error(message) => {
                        if mode == GameMode::Join && !network_connected {
                            join_message = message;
                            join_failed = true;
                        } else {
                            network_note = message;
                        }
                    }
                }
            }
        }
        if join_failed {
            network = None;
            network_note.clear();
            screen = Screen::JoinAddress;
            next_frame().await;
            continue;
        }

        if animation.is_none() {
            if let Some(action) = pending_network_actions.pop_front() {
                match action {
                    PeerAction::Move(remote) if network_connected && game.turn != player_side => {
                        if let Some(mv) = remote_move(&game, remote) {
                            history.push((game.clone(), last_move, reviews.len()));
                            animation = Some(make_animation(&game, mv));
                            game.apply_move(mv);
                            last_move = Some(mv);
                            selected = None;
                            hint = None;
                        } else {
                            network_note = tr(language, "Opponent sent an illegal move").to_owned();
                        }
                    }
                    PeerAction::Move(_) => {
                        network_note = tr(language, "Opponent moved out of turn").to_owned();
                    }
                    PeerAction::NewGame if network_connected => {
                        game = Game::new();
                        history.clear();
                        reviews.clear();
                        clear_opening_lookup(&mut opening_generation, &mut opening_state);
                        selected = None;
                        last_move = None;
                        animation = None;
                        hint = None;
                    }
                    PeerAction::Undo if network_connected && history.len() >= 2 => {
                        for _ in 0..2 {
                            if let Some((previous_game, previous_move, review_len)) = history.pop()
                            {
                                game = previous_game;
                                last_move = previous_move;
                                reviews.truncate(review_len);
                            }
                        }
                        clear_opening_lookup(&mut opening_generation, &mut opening_state);
                        selected = None;
                        hint = None;
                    }
                    PeerAction::NewGame | PeerAction::Undo => {}
                }
            }
        }

        let (_, ended) = game_status(&game, language);
        if mode == GameMode::Bot && animation.is_none() && !ended && game.turn != player_side {
            if let Some(mv) = choose_bot_move_at(&game, game.turn, difficulty.depth()) {
                history.push((game.clone(), last_move, reviews.len()));
                animation = Some(make_animation(&game, mv));
                game.apply_move(mv);
                last_move = Some(mv);
                selected = None;
                hint = None;
            }
        }

        if mode == GameMode::Bot && ended && !rating_recorded {
            let legal_moves = game.legal_moves();
            let is_draw = (legal_moves.is_empty() && !game.in_check(game.turn))
                || (game.halfmove >= 100 && !legal_moves.is_empty());
            let score = if is_draw {
                0.5
            } else if game.turn != player_side {
                1.0
            } else {
                0.0
            };
            let previous_elo = rating.elo;
            rating.record(difficulty.elo(), score);
            rating_recorded = true;
            rating_notice = match rating.save() {
                Ok(()) => format!("ELO {previous_elo} → {}", rating.elo),
                Err(error) => format!("{}: {error}", tr(language, "Could not save ELO")),
            };
        }

        let side_x = BOARD_X + BOARD_SIZE + 42.0;
        let controls_y = BOARD_Y + if ended { 470.0 } else { 395.0 };
        let new_game_clicked = button_clicked(side_x + 24.0, controls_y, 266.0, 44.0);
        let flip_clicked = button_clicked(side_x + 24.0, controls_y + 58.0, 126.0, 42.0);
        let undo_clicked = button_clicked(side_x + 164.0, controls_y + 58.0, 126.0, 42.0);
        let hint_clicked = button_clicked(side_x + 24.0, controls_y + 110.0, 266.0, 40.0);

        if new_game_clicked || is_key_pressed(KeyCode::R) {
            game = Game::new();
            selected = None;
            last_move = None;
            history.clear();
            reviews.clear();
            clear_opening_lookup(&mut opening_generation, &mut opening_state);
            animation = None;
            hint = None;
            rating_recorded = false;
            rating_before_game = rating;
            pending_network_actions.clear();
            if network_connected {
                send_network_action(
                    network.as_ref(),
                    PeerAction::NewGame,
                    &mut network_connected,
                    &mut network_note,
                );
            }
        }
        if flip_clicked || is_key_pressed(KeyCode::F) {
            flipped = !flipped;
        }
        if (hint_clicked || is_key_pressed(KeyCode::H))
            && animation.is_none()
            && !ended
            && game.turn == player_side
        {
            hint = if hint.is_some() {
                None
            } else {
                choose_hint_move(&game, player_side, difficulty)
            };
        }
        if animation.is_none()
            && pending_network_actions.is_empty()
            && (undo_clicked || is_key_pressed(KeyCode::U))
            && history.len() >= 2
        {
            for _ in 0..2 {
                if let Some((previous_game, previous_move, review_len)) = history.pop() {
                    game = previous_game;
                    last_move = previous_move;
                    reviews.truncate(review_len);
                }
            }
            clear_opening_lookup(&mut opening_generation, &mut opening_state);
            selected = None;
            hint = None;
            if rating_recorded {
                rating = rating_before_game;
                rating_recorded = false;
                rating_notice = match rating.save() {
                    Ok(()) => tr(language, "Last result undone · ELO restored").to_owned(),
                    Err(error) => format!("Could not restore saved ELO: {error}"),
                };
            }
            if network_connected {
                send_network_action(
                    network.as_ref(),
                    PeerAction::Undo,
                    &mut network_connected,
                    &mut network_note,
                );
            }
        }

        if is_key_pressed(KeyCode::Escape) {
            break;
        }

        if animation.is_none()
            && pending_network_actions.is_empty()
            && (mode == GameMode::Bot || network_connected)
            && !ended
            && game.turn == player_side
            && is_mouse_button_pressed(MouseButton::Left)
        {
            let (mx, my) = mouse_position();
            if let Some(square) = square_at(mx, my, flipped) {
                if let Some(from) = selected {
                    let mv = game.legal_moves().into_iter().find(|mv| {
                        mv.from == from
                            && mv.to == square
                            && (mv.promote.is_none() || mv.promote == Some(Kind::Queen))
                    });
                    if let Some(mv) = mv {
                        history.push((game.clone(), last_move, reviews.len()));
                        reviews.push(review_move(&game, mv, player_side));
                        request_opening_lookup(
                            &opening_explorer,
                            &game,
                            mv,
                            &mut opening_generation,
                            &mut opening_state,
                        );
                        animation = Some(make_animation(&game, mv));
                        game.apply_move(mv);
                        last_move = Some(mv);
                        selected = None;
                        hint = None;
                        if network_connected {
                            send_network_action(
                                network.as_ref(),
                                PeerAction::Move(network_move(mv)),
                                &mut network_connected,
                                &mut network_note,
                            );
                        }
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

        draw_game(
            &game,
            GameView {
                selected,
                last_move,
                flipped,
                player_side,
                mode,
                difficulty,
                rating,
                connected: network_connected,
                network_note: &network_note,
                rating_notice: &rating_notice,
                animation,
                hint,
                review: ReviewStats::from_reviews(&reviews),
                opening: &opening_state,
            },
            &mut language,
        );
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

fn send_network_action(
    session: Option<&NetworkSession>,
    action: PeerAction,
    connected: &mut bool,
    note: &mut String,
) {
    if let Some(session) = session {
        if let Err(error) = session.send(action) {
            *note = error;
            *connected = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opening_book::OpeningNote;

    #[test]
    fn initial_board_has_32_pieces() {
        let game = Game::new();
        let count = game.board.iter().flatten().filter(|p| p.is_some()).count();
        assert_eq!(count, 32);
    }

    #[test]
    fn fen_tracks_the_position_for_online_theory_lookups() {
        let mut game = Game::new();
        assert_eq!(
            game.fen(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        game.apply_move(Move {
            from: (4, 1),
            to: (4, 3),
            promote: None,
        });
        assert_eq!(
            game.fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1"
        );
        game.apply_move(Move {
            from: (0, 6),
            to: (0, 5),
            promote: None,
        });
        assert_eq!(
            game.fen(),
            "rnbqkbnr/1ppppppp/p7/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2"
        );
    }

    #[test]
    fn move_uses_uci_coordinate_notation_for_opening_explorer() {
        let movement = Move {
            from: (4, 6),
            to: (4, 7),
            promote: Some(Kind::Knight),
        };
        assert_eq!(movement.uci(), "e7e8n");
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

    #[test]
    fn bot_chooses_a_legal_move_for_either_color() {
        let mut game = Game::new();
        let white_move =
            choose_bot_move_at(&game, Side::White, Difficulty::Medium.depth()).unwrap();
        assert!(game.legal_moves().contains(&white_move));

        game.apply_move(white_move);
        let black_move =
            choose_bot_move_at(&game, Side::Black, Difficulty::Medium.depth()).unwrap();
        assert!(game.legal_moves().contains(&black_move));
    }

    #[test]
    fn difficulty_levels_have_distinct_strengths_and_choose_legal_moves() {
        assert!(Difficulty::Easy.elo() < Difficulty::Medium.elo());
        assert!(Difficulty::Medium.elo() < Difficulty::Hard.elo());
        assert!(Difficulty::Easy.depth() < Difficulty::Medium.depth());
        assert!(Difficulty::Medium.depth() < Difficulty::Hard.depth());

        let game = Game::new();
        let move_ = choose_bot_move_at(&game, Side::White, Difficulty::Hard.depth()).unwrap();
        assert!(game.legal_moves().contains(&move_));
    }

    #[test]
    fn rating_moves_up_for_win_and_down_for_loss() {
        let mut rating = PlayerRating::new();
        rating.record(1000, 1.0);
        assert_eq!(rating.elo, 1016);
        assert_eq!(rating.wins, 1);
        rating.record(1000, 0.0);
        assert_eq!(rating.elo, 999);
        assert_eq!(rating.losses, 1);
        rating.record(1000, 0.5);
        assert_eq!(rating.elo, 999);
        assert_eq!(rating.draws, 1);
    }

    #[test]
    fn hint_promotion_is_playable_by_the_board_controls() {
        let mut game = Game::new();
        game.board[1][0] = None;
        game.board[6][0] = Some(Piece {
            side: Side::White,
            kind: Kind::Pawn,
        });
        game.board[7][0] = None;
        game.turn = Side::White;
        let underpromotion = Move {
            from: (0, 6),
            to: (0, 7),
            promote: Some(Kind::Knight),
        };
        assert_eq!(
            playable_hint(&game, underpromotion).unwrap().promote,
            Some(Kind::Queen)
        );
    }

    #[test]
    fn remote_move_is_checked_against_legal_moves() {
        let game = Game::new();
        let valid = RemoteMove {
            from_x: 4,
            from_y: 1,
            to_x: 4,
            to_y: 3,
            promotion: None,
        };
        assert!(remote_move(&game, valid).is_some());

        let blocked = RemoteMove { to_y: 4, ..valid };
        assert!(remote_move(&game, blocked).is_none());
    }

    #[test]
    fn join_address_accepts_russian_keyboard_layout() {
        assert_eq!(address_character('ф'), Some('a'));
        assert_eq!(address_character('Ж'), Some(':'));
        assert_eq!(address_character('ю'), Some('.'));
        assert_eq!(address_character('R'), Some('R'));
        assert_eq!(address_character('中'), None);
    }

    #[test]
    fn coach_review_counts_player_move_categories() {
        let reviews = [
            MoveQuality::Best,
            MoveQuality::Good,
            MoveQuality::Good,
            MoveQuality::Inaccuracy,
            MoveQuality::Mistake,
            MoveQuality::Blunder,
        ];
        assert_eq!(
            ReviewStats::from_reviews(&reviews),
            ReviewStats {
                best: 1,
                good: 2,
                inaccuracies: 1,
                mistakes: 1,
                blunders: 1,
            }
        );
    }

    #[test]
    fn online_theory_explanation_uses_opening_data_and_caveat() {
        let state = OpeningState::Ready(OpeningNote {
            opening: Some("Sicilian Defense".to_owned()),
            eco: Some("B20".to_owned()),
            games: 300,
            common_reply: Some("Nf3".to_owned()),
            common_reply_games: 100,
            is_theoretical: true,
        });
        let explanation = opening_theory_text(&state, Language::English);
        assert!(explanation.contains("Sicilian Defense"));
        assert!(explanation.contains("300 master games"));
        assert!(explanation.contains("Nf3 (100 games)"));
        assert!(explanation.contains("not a guarantee"));
    }

    #[test]
    fn fifty_move_draw_during_check_is_not_reported_as_checkmate() {
        let mut game = Game::new();
        game.board = [[None; 8]; 8];
        game.board[0][4] = Some(Piece {
            side: Side::White,
            kind: Kind::King,
        });
        game.board[7][0] = Some(Piece {
            side: Side::Black,
            kind: Kind::King,
        });
        game.board[7][4] = Some(Piece {
            side: Side::Black,
            kind: Kind::Rook,
        });
        game.halfmove = 100;
        game.turn = Side::White;

        assert!(game.in_check(Side::White));
        assert!(!game.legal_moves().is_empty());
        assert_eq!(
            match_status(&game, Side::White, Language::English),
            ("Draw by fifty-move rule".to_owned(), true)
        );
    }
}
