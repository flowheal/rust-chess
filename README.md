# Rust Chess

A chess game with a graphical desktop interface and an opponent bot, built in Rust for Windows and Linux.

## Features

- Three bot strengths, from a casual opponent to a deeper-search expert
- Approximate bot ELO ratings and a personal rating that updates and saves after each finished bot game (a local estimate, not an official online rating)
- Optional move hints highlighted on the board
- Interface localization in English, Russian, Japanese, French, and Spanish
- End-of-game coach summary counting best, good, inaccurate, mistaken, and blundered player moves
- Online opening-theory lookup with named openings, master-game counts, and common continuations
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

In bot mode, choose a strength and your color when the game starts. The personal Elo starts at 1000 and is saved in your user data folder. Click one of your pieces, then a highlighted destination. Choose **HINT** or press `H` to show a suggested move. Use the buttons to start a new game, flip the board, or undo a turn. Keyboard shortcuts: `R` restart, `F` flip, `U` undo, `H` hint, `Esc` quit. Pawns promote to a queen.

Choose a language using the buttons at the top of any screen. At the end of a game, the coach summary counts your moves by quality; the lightweight local evaluation is intended as a learning aid, not a tournament engine.

After each of your moves in the first 20 moves, the coach checks the public Lichess Masters Opening Explorer over HTTPS. It displays the recognized opening/ECO, how many master games continue from the resulting position, and a common reply to explain why the line is established theory. Only the board position and move are sent; no account or sign-in is used. Internet access is optional: lookup errors are shown in the game and do not interrupt play. Database popularity is historical evidence, not an engine verdict or a guarantee that a move is best.

Source: [Lichess Opening Explorer API](https://github.com/lichess-org/api).

## Play through Porthole

1. On the host, choose **Host with Porthole**. Rust Chess listens for one opponent on TCP port `7777`.
2. In Porthole, create a lobby that shares TCP port `7777` and send its lobby code to the other player.
3. The other player joins the Porthole lobby, chooses **Join with Porthole** in Rust Chess, and enters the host address and port made reachable by Porthole (for example, `host.example:7777`).

The host plays White and the joining player plays Black. You can also use a LAN address such as `192.168.1.20:7777`. Moves are checked locally on both computers; new game and undo are synchronized.

## Download

Run `dist/rust-chess-setup.exe` to install on 64-bit Windows, or run `dist/rust-chess.exe` directly. The Linux binary is `dist/rust-chess-linux`.

## Build

```bash
cargo run --release
```

Create a release executable with `cargo build --release`.

Build the Windows installer with NSIS after building the Windows executable:

```bash
cargo build --release --target x86_64-pc-windows-gnu
cp target/x86_64-pc-windows-gnu/release/rust-chess.exe dist/rust-chess.exe
makensis packaging/rust-chess.nsi
```
