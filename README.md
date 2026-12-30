# Rust Chess

A chess game with a graphical desktop interface and an opponent bot, built in Rust for Windows and Linux.

## Features

- Choose to play as White or Black against the computer
- Bot searches ahead and evaluates captures, material, and board position
- Detailed hand-drawn 2D piece models (no letter symbols)
- Smooth animated moves
- Click-to-move board with legal-move highlights
- Online two-player games through Porthole TCP tunneling
- New game, board flip, and undo controls
- Legal move validation
- Check and checkmate detection
- Castling
- En passant
- Pawn promotion
- Stalemate and fifty-move rule

## Controls

In bot mode, choose your color when the game starts. Online games use White for the host and Black for the joining player. Click one of your pieces, then a highlighted destination. Use the buttons to start a new game, flip the board, or undo a turn. Keyboard shortcuts: `R` restart, `F` flip, `U` undo, `Esc` quit. Pawns promote to a queen.

## Play through Porthole

1. On the host, choose **Host with Porthole**. Rust Chess listens for one opponent on TCP port `7777`.
2. In Porthole, create a lobby that shares TCP port `7777` and send its lobby code to the other player.
3. The other player joins the Porthole lobby, chooses **Join with Porthole** in Rust Chess, and enters the host address and port made reachable by Porthole (for example, `host.example:7777`).

The host plays White and the joining player plays Black. You can also use a LAN address such as `192.168.1.20:7777`. Moves are checked locally on both computers; new game and undo are synchronized.

## Download

Run `dist/rust-chess.exe` on 64-bit Windows. The Linux binary is `dist/rust-chess-linux`.

## Build

```bash
cargo run --release
```

Create a release executable with `cargo build --release`.
