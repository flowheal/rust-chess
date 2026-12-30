# Rust Chess

A two-player chess game with a graphical desktop interface, built in Rust for Windows and Linux.

## Features

- Click-to-move graphical board with legal-move highlights
- New game, board flip, and undo controls
- Legal move validation
- Check and checkmate detection
- Castling
- En passant
- Pawn promotion
- Stalemate and fifty-move rule

## Controls

Click a piece, then click a highlighted destination. Use the buttons to start a new game, flip the board, or undo a move. Keyboard shortcuts: `R` restart, `F` flip, `U` undo, `Esc` quit. Pawns promote to a queen.

## Download

Run `dist/rust-chess.exe` on 64-bit Windows. The Linux binary is `dist/rust-chess-linux`.

## Build

```bash
cargo run --release
```

Create a release executable with `cargo build --release`.
A complete dependency-free terminal chess game written in Rust.
