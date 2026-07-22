# Occam Chess

A compact native chess engine: Rust does the bitboard move generation, evaluation,
search, transposition table, time control, and UCI protocol. Python is only the thin
GUI, PGN, and match-runner layer.

## Why Occam?

Occam's Razor means preferring the simplest solution that fully solves the problem.
This engine applies it by keeping Python as a thin interface, moving only the
performance-critical chess core to Rust, and choosing a small set of proven search
techniques that deliver the most playing strength for the least complexity.

The engine uses iterative deepening, aspiration windows, fail-soft PVS, quiescence
search, a lock-free transposition table, null-move pruning, razoring, futility pruning,
late-move reductions, killer/history ordering, SEE, tapered evaluation, a small opening
book, true threefold detection, and optional parallel search.

## Setup

```bash
cd /Users/shubhdotai/Desktop/workspace/Games
brew install rust                 # already installed on this Mac
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
cargo build --release
```

The Python entry points automatically rebuild a missing or stale release binary.
Release builds use native Apple Silicon instructions, fat LTO, and one codegen unit.

## Play and watch

```bash
# You as White against Occam
.venv/bin/python play.py --time 1

# Watch Occam play Stockfish
.venv/bin/python play.py --white ai --black stockfish --time 1

# Give both engines two search threads for a single game
.venv/bin/python play.py --white ai --black stockfish --time 1 --threads 2
```

Click a piece and then its destination. White pieces are white, black pieces are black,
legal destinations are marked, and promotion defaults to a queen.

## Run rated-strength games

```bash
# A complete six-opening paired match
.venv/bin/python arena.py --games 12 --elo 2800 --time 1

# Run all 40 games concurrently, as requested
.venv/bin/python arena.py --games 40 --elo 2800 --time 1 --parallel
```

The arena reverses colors for every opening pair, prints every result plus the final
W/D/L score and rough Elo estimate, and writes PGN to `games.pgn`. Keep `--threads 1`
when running many games in parallel. Parallel runs finish sooner but CPU contention
makes them less reliable for rating; sequential games are the cleaner measurement.

## Use it in a chess GUI

Build once, then add this UCI executable to Banksia, Cute Chess, Arena, or another GUI:

```text
/Users/shubhdotai/Desktop/workspace/Games/target/release/occam-chess
```

The compatibility entry point below launches the same Rust engine:

```bash
.venv/bin/python engine.py
```

UCI options include `Hash`, `Threads`, `Move Overhead`, `OwnBook`, and `Clear Hash`.

## Verification and measured results

```bash
cargo test --release
.venv/bin/python -m unittest -v
cargo clippy --release -- -D warnings
```

On this M3 Pro, all four deep perft cases match their exact reference totals
(36,814,587 nodes combined). With a fresh process for every position, the native
depth-6 tactical suite retains 9/12 exact Stockfish-reference moves while taking about
0.16–0.21 seconds instead of the Python engine's roughly 5.6 seconds: about 27–35 times
faster.

Local development smoke tests during this rewrite scored:

- 8.5/12 against Stockfish 2400 at 100 ms per move (rough estimate: 2554).
- 11/12 against Stockfish 2500 at one second per move (rough estimate: 2917).
- 7/12 against Stockfish 2800 at one second per move (rough estimate: 2858).

Those are small parallel samples, not verified Elo ratings. A defensible rating needs
many more equal-time games—preferably sequential or an SPRT match—and results will vary
with hardware and settings. The code therefore does not claim a proven 2500 or 2900 Elo.
