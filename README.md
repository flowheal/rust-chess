# Rust Chess

A complete dependency-free chess game for Windows and Linux, playable in a terminal.

## Features

- Full two-player board
- Legal move validation
- Check and checkmate detection
- Castling
- En passant
- Pawn promotion
- Stalemate and fifty-move rule

## Controls

Use algebraic coordinate notation:

- `e2e4` - move a piece
- `a7a8q` - promote a pawn to queen
- `a7a8r` - promote to rook
- `a7a8b` - promote to bishop
- `a7a8n` - promote to knight
- `q` - quit

## Download

Run `dist/rust-chess.exe` on 64-bit Windows.

## Build

```bash
cargo run --release
```
A complete dependency-free terminal chess game written in Rust.
