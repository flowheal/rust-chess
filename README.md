# Rust Chess

A chess game with a graphical desktop interface and an opponent bot, built in Rust for Windows and Linux.

## Features

- Choose to play as White or Black against the computer
- Bot searches ahead and evaluates captures, material, and board position
- Detailed hand-drawn 2D piece models (no letter symbols)
- Click-to-move board with legal-move highlights
- New game, board flip, and undo controls
- Legal move validation
- Check and checkmate detection
- Castling
- En passant
- Pawn promotion
- Stalemate and fifty-move rule

## Controls

Choose your color when the game starts. Click one of your pieces, then a highlighted destination. Use the buttons to start a new game, flip the board, or undo a turn. Keyboard shortcuts: `R` restart, `F` flip, `U` undo, `Esc` quit. Pawns promote to a queen.

## Download

Run `dist/rust-chess.exe` on 64-bit Windows. The Linux binary is `dist/rust-chess-linux`.

## Build

```bash
cargo run --release
```

Create a release executable with `cargo build --release`.
A complete dependency-free terminal chess game written in Rust.
