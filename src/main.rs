use std::io::{self, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side { White, Black }

impl Side {
    fn opposite(self) -> Self {
        match self { Side::White => Side::Black, Side::Black => Side::White }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { King, Queen, Rook, Bishop, Knight, Pawn }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece { side: Side, kind: Kind }

impl Piece {
    fn symbol(self) -> char {
        match (self.side, self.kind) {
            (Side::White, Kind::King) => 'K', (Side::White, Kind::Queen) => 'Q',
            (Side::White, Kind::Rook) => 'R', (Side::White, Kind::Bishop) => 'B',
            (Side::White, Kind::Knight) => 'N', (Side::White, Kind::Pawn) => 'P',
            (Side::Black, Kind::King) => 'k', (Side::Black, Kind::Queen) => 'q',
            (Side::Black, Kind::Rook) => 'r', (Side::Black, Kind::Bishop) => 'b',
            (Side::Black, Kind::Knight) => 'n', (Side::Black, Kind::Pawn) => 'p',
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move { from: (i32, i32), to: (i32, i32), promote: Option<Kind> }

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
            board[1][x] = Some(Piece { side: Side::White, kind: Kind::Pawn });
            board[6][x] = Some(Piece { side: Side::Black, kind: Kind::Pawn });
        }
        let back = [Kind::Rook, Kind::Knight, Kind::Bishop, Kind::Queen,
                    Kind::King, Kind::Bishop, Kind::Knight, Kind::Rook];
        for x in 0..8 {
            board[0][x] = Some(Piece { side: Side::White, kind: back[x] });
            board[7][x] = Some(Piece { side: Side::Black, kind: back[x] });
        }
        Self { board, turn: Side::White, en_passant: None, castle_white_k: true,
               castle_white_q: true, castle_black_k: true, castle_black_q: true, halfmove: 0 }
    }

    fn inside(x: i32, y: i32) -> bool { (0..8).contains(&x) && (0..8).contains(&y) }

    fn piece_at(&self, x: i32, y: i32) -> Option<Piece> {
        if Self::inside(x, y) { self.board[y as usize][x as usize] } else { None }
    }

    fn king_square(&self, side: Side) -> Option<(i32, i32)> {
        for y in 0..8 {
            for x in 0..8 {
                if self.board[y][x] == Some(Piece { side, kind: Kind::King }) {
                    return Some((x as i32, y as i32));
                }
            }
        }
        None
    }

    fn is_attacked(&self, x: i32, y: i32, by: Side) -> bool {
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 { continue; }
                if self.piece_at(x + dx, y + dy) == Some(Piece { side: by, kind: Kind::King }) {
                    return true;
                }
            }
        }

        let pawn_y = y - match by { Side::White => 1, Side::Black => -1 };
        for pawn_x in [x - 1, x + 1] {
            if self.piece_at(pawn_x, pawn_y) == Some(Piece { side: by, kind: Kind::Pawn }) {
                return true;
            }
        }

        let knights = [(1,2),(2,1),(2,-1),(1,-2),(-1,-2),(-2,-1),(-2,1),(-1,2)];
        for (dx, dy) in knights {
            if self.piece_at(x + dx, y + dy) == Some(Piece { side: by, kind: Kind::Knight }) {
                return true;
            }
        }

        for (dx, dy) in [(1,0),(-1,0),(0,1),(0,-1),(1,1),(1,-1),(-1,1),(-1,-1)] {
            let mut nx = x + dx;
            let mut ny = y + dy;
            while Self::inside(nx, ny) {
                if let Some(piece) = self.piece_at(nx, ny) {
                    if piece.side == by {
                        let diagonal = dx != 0 && dy != 0;
                        if piece.kind == Kind::Queen ||
                           (diagonal && piece.kind == Kind::Bishop) ||
                           (!diagonal && piece.kind == Kind::Rook) {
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
        self.king_square(side).map_or(false, |(x, y)| self.is_attacked(x, y, side.opposite()))
    }

    fn pseudo_moves(&self, from: (i32, i32)) -> Vec<Move> {
        let Some(piece) = self.piece_at(from.0, from.1) else { return Vec::new(); };
        if piece.side != self.turn { return Vec::new(); }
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
                            moves.push(Move { from, to: (tx, ty), promote: Some(kind) });
                        }
                    } else {
                        moves.push(Move { from, to: (tx, ty), promote: None });
                    }
                };
                if Self::inside(x, y + dy) && self.piece_at(x, y + dy).is_none() {
                    add(&mut moves, x, y + dy);
                    if y == start && self.piece_at(x, y + dy * 2).is_none() {
                        moves.push(Move { from, to: (x, y + dy * 2), promote: None });
                    }
                }
                for dx in [-1, 1] {
                    let tx = x + dx;
                    let ty = y + dy;
                    if !Self::inside(tx, ty) { continue; }
                    if self.piece_at(tx, ty).is_some_and(|target| target.side != piece.side) {
                        add(&mut moves, tx, ty);
                    } else if self.en_passant == Some((tx, ty)) {
                        moves.push(Move { from, to: (tx, ty), promote: None });
                    }
                }
            }
            Kind::Knight => {
                for (dx, dy) in [(1,2),(2,1),(2,-1),(1,-2),(-1,-2),(-2,-1),(-2,1),(-1,2)] {
                    let tx = x + dx; let ty = y + dy;
                    if Self::inside(tx, ty) && self.piece_at(tx, ty).map_or(true, |p| p.side != piece.side) {
                        if self.piece_at(tx, ty).map_or(true, |p| p.kind != Kind::King) {
                            moves.push(Move { from, to: (tx, ty), promote: None });
                        }
                    }
                }
            }
            Kind::Bishop | Kind::Rook | Kind::Queen => {
                let diagonals = piece.kind == Kind::Bishop || piece.kind == Kind::Queen;
                let straight = piece.kind == Kind::Rook || piece.kind == Kind::Queen;
                let dirs: Vec<(i32,i32)> = if diagonals && straight {
                    vec![(1,0),(-1,0),(0,1),(0,-1),(1,1),(1,-1),(-1,1),(-1,-1)]
                } else if diagonals {
                    vec![(1,1),(1,-1),(-1,1),(-1,-1)]
                } else {
                    vec![(1,0),(-1,0),(0,1),(0,-1)]
                };
                for (dx, dy) in dirs {
                    let mut tx = x + dx;
                    let mut ty = y + dy;
                    while Self::inside(tx, ty) {
                        match self.piece_at(tx, ty) {
                            None => moves.push(Move { from, to: (tx, ty), promote: None }),
                            Some(target) => {
                                if target.side != piece.side && target.kind != Kind::King {
                                    moves.push(Move { from, to: (tx, ty), promote: None });
                                }
                                break;
                            }
                        }
                        tx += dx; ty += dy;
                    }
                }
            }
            Kind::King => {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 { continue; }
                        let tx = x + dx; let ty = y + dy;
                        if Self::inside(tx, ty) {
                            if self.piece_at(tx, ty).map_or(true, |p| p.side != piece.side && p.kind != Kind::King) {
                                moves.push(Move { from, to: (tx, ty), promote: None });
                            }
                        }
                    }
                }
                if !self.in_check(piece.side) {
                    let row = if piece.side == Side::White { 0 } else { 7 };
                    if (piece.side == Side::White && self.castle_white_k ||
                        piece.side == Side::Black && self.castle_black_k) &&
                       x == 4 && y == row &&
                       self.piece_at(5,row).is_none() && self.piece_at(6,row).is_none() &&
                       self.piece_at(7,row) == Some(Piece { side: piece.side, kind: Kind::Rook }) &&
                       !self.is_attacked(5,row,piece.side.opposite()) &&
                       !self.is_attacked(6,row,piece.side.opposite()) {
                        moves.push(Move { from, to: (6,row), promote: None });
                    }
                    if (piece.side == Side::White && self.castle_white_q ||
                        piece.side == Side::Black && self.castle_black_q) &&
                       x == 4 && y == row &&
                       self.piece_at(3,row).is_none() && self.piece_at(2,row).is_none() &&
                       self.piece_at(1,row).is_none() &&
                       self.piece_at(0,row) == Some(Piece { side: piece.side, kind: Kind::Rook }) &&
                       !self.is_attacked(3,row,piece.side.opposite()) &&
                       !self.is_attacked(2,row,piece.side.opposite()) {
                        moves.push(Move { from, to: (2,row), promote: None });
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
            Piece { side: piece.side, kind: mv.promote.unwrap_or(Kind::Queen) }
        } else { piece };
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
            (Side::White, Kind::King, _) => { self.castle_white_k = false; self.castle_white_q = false; }
            (Side::Black, Kind::King, _) => { self.castle_black_k = false; self.castle_black_q = false; }
            (Side::White, Kind::Rook, (0,0)) => self.castle_white_q = false,
            (Side::White, Kind::Rook, (7,0)) => self.castle_white_k = false,
            (Side::Black, Kind::Rook, (0,7)) => self.castle_black_q = false,
            (Side::Black, Kind::Rook, (7,7)) => self.castle_black_k = false,
            _ => {}
        }

        self.en_passant = if piece.kind == Kind::Pawn && (mv.to.1 - mv.from.1).abs() == 2 {
            Some(((mv.from.0 + mv.to.0) / 2, (mv.from.1 + mv.to.1) / 2))
        } else { None };
        self.halfmove = if piece.kind == Kind::Pawn || captured.is_some() { 0 } else { self.halfmove + 1 };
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
                        if !copy.in_check(side) { result.push(mv); }
                    }
                }
            }
        }
        result
    }

    fn parse_move(input: &str) -> Option<(i32,i32,i32,i32,Option<char>)> {
        let bytes = input.as_bytes();
        if bytes.len() < 4 { return None; }
        let fx = (bytes[0] as char).to_ascii_lowercase() as i32 - 'a' as i32;
        let fy = (bytes[1] as char).to_digit(10)? as i32 - 1;
        let tx = (bytes[2] as char).to_ascii_lowercase() as i32 - 'a' as i32;
        let ty = (bytes[3] as char).to_digit(10)? as i32 - 1;
        let promotion = if bytes.len() > 4 { Some(bytes[4] as char).map(|c| c.to_ascii_lowercase()) } else { None };
        if (0..8).contains(&fx) && (0..8).contains(&fy) && (0..8).contains(&tx) && (0..8).contains(&ty) {
            Some((fx,fy,tx,ty,promotion))
        } else { None }
    }

    fn find_move(&self, input: &str) -> Option<Move> {
        let (fx,fy,tx,ty,promotion) = Self::parse_move(input)?;
        self.legal_moves().into_iter().find(|mv| {
            mv.from == (fx,fy) && mv.to == (tx,ty) &&
            match promotion {
                None => mv.promote.is_none() || mv.promote == Some(Kind::Queen),
                Some('q') => mv.promote == Some(Kind::Queen),
                Some('r') => mv.promote == Some(Kind::Rook),
                Some('b') => mv.promote == Some(Kind::Bishop),
                Some('n') => mv.promote == Some(Kind::Knight),
                _ => false,
            }
        })
    }

    fn render(&self) {
        print!("\x1b[2J\x1b[H");
        println!("RUST CHESS");
        println!("  +---+---+---+---+---+---+---+---+");
        for y in (0..8).rev() {
            print!("{} |", y + 1);
            for x in 0..8 {
                let symbol = self.board[y][x].map(Piece::symbol).unwrap_or('.');
                print!(" {} |", symbol);
            }
            println!("\n  +---+---+---+---+---+---+---+---+");
        }
        println!("    a   b   c   d   e   f   g   h");
        let name = match self.turn { Side::White => "White", Side::Black => "Black" };
        println!("Turn: {name}{}", if self.in_check(self.turn) { " - CHECK" } else { "" });
        println!("Enter move (e2e4), promotion (a7a8q), or quit");
        print!("> ");
        io::stdout().flush().ok();
    }
}

fn main() {
    let mut game = Game::new();
    loop {
        game.render();
        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() { break; }
        let input = input.trim();
        if input.eq_ignore_ascii_case("quit") || input.eq_ignore_ascii_case("q") { break; }

        if let Some(mv) = game.find_move(input) {
            game.apply_move(mv);
        } else {
            println!("Illegal move. Press Enter to continue.");
            let _ = io::stdin().read_line(&mut String::new());
            continue;
        }

        let moves = game.legal_moves();
        if moves.is_empty() {
            game.render();
            if game.in_check(game.turn) {
                let winner = match game.turn { Side::White => "Black", Side::Black => "White" };
                println!("Checkmate! {winner} wins.");
            } else {
                println!("Stalemate! The game is drawn.");
            }
            break;
        }
        if game.halfmove >= 100 {
            println!("Draw by fifty-move rule.");
            break;
        }
    }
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
        assert!(game.find_move("e2e4").is_some());
    }

    #[test]
    fn rejects_occupied_opponent_direction() {
        let game = Game::new();
        assert!(game.find_move("e2e5").is_none());
    }

    #[test]
    fn can_castle() {
        let mut game = Game::new();
        game.board[0][5] = None;
        game.board[0][6] = None;
        assert!(game.find_move("e1g1").is_some());
    }

    #[test]
    fn promotion_is_available() {
        let mut game = Game::new();
        game.board[1][0] = None;
        game.board[6][0] = Some(Piece { side: Side::White, kind: Kind::Pawn });
        game.board[7][0] = None;
        game.turn = Side::White;
        assert!(game.find_move("a7a8q").is_some());
    }
}
