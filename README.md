# angora
![The rabbit species, named Angora.](bunny.jpg)
## a highly flexible chess engine.
the engine is highly work in progress but
it should be able to support
custom pieces and specific rules that come with those pieces
game rules and color specific rules (e.g white can only get their pieces taken on a tuesday or smth)

things to do:
| PRIORITY | TO-DO |
|-----:|---------------|
|highest| work on the project |
|second| elo against an external engine (UCI; measured vs Stockfish) |
|next| widen match samples |

## why use us above other engines
uh you don't. maybe, idk what's your use case, maybe use fairy stockfish. idk, until the project is finished.

## so far

a rust engine whose board, armies, piece movement and special moves are all data.

```sh
cargo test                             # perft, make/unmake and rule-hook checks
cargo run --release -- variants        # list built-in variants
cargo run --release -- bench           # perft suite + search benchmark
cargo run --release -- play orthodox   # play it (e2e4, e7e8q to promote, quit to stop)
cargo run --release -- play crazyhouse # drops: capture a piece, then type Q@e4 to drop it
cargo run --release -- play predator   # Predator: immune king, forced queen captures, no queen-takes-rook, underpromotion only
cargo run --release -- play remorse    # Remorse: captures make a piece unable to capture again until a bishop absolves it
cargo run --release -- match --variant predator --opponent baseline --games 64 --nodes 8000 --openings long  # Predator evaluator A/B
# The shipped Predator evaluator is terminal wins plus the ordinary evaluator; every optional
# leaf term was cut by the strict decision rule in ROADMAP.md. The long set holds 128 distinct
# openings: --games 64 is 64 distinct games, --games 128 is 128, --games 256 uses all 128. The
# match line prints the openings and distinct games it actually plays.
cargo run --release -- match           # reference / self-play match; --movetime MS for a timed run
cargo run --release -- match --engine-tuning aggressive --opponent self --games 256 --nodes 2000 --openings long  # null/LMR A/B, 256 games
# --opening-offset 4 starts a batch at the fifth distinct opening, so a long run can be
# split into reproducible batches; sum the batch tallies through `angora stats`.
cargo run --release -- stats 246 0 10  # replay a recorded W/D/L tally through the same score/elo/interval path
# The match summary reports W/D/L, score, Elo, a 95% interval and elapsed time. A fixed seed,
# opening set and fixed node/depth limit replay the same games; --engine-tuning current is the
# default. The full long set is 128 openings played from both colours.
cargo run --release -- match --engine stockfish --openings long  # play a foreign UCI engine
# --engine-option NAME=VALUE passes a UCI option (for example UCI_Variant=greedyqueen).
cargo run --release -- match --games 32 --nodes 40000 --engine stockfish --engine-nodes 90000 --engine-elo 1320 --openings long  # fixed-node 1320 ladder
# --nodes fixes Angora's work per move and is the foreign default; --engine-nodes overrides that default.
cargo run --release -- match --save games.txt --opponent reference  # save a match record
cargo run --release -- tactics --depth 6        # known tactical/checkmate suite
cargo run --release -- tactics --replay games.txt --reference stockfish  # lost games, point of loss
# add --ref-movetime MS to set the replay reference's clock (default 100 ms).
# saved records name the variant they were played under; records without one replay as orthodox.
cargo run --release -- pgn orthodox game.pgn              # replay and print canonical PGN
cargo run --release -- pgn orthodox game.pgn --out new.pgn # write it back out
cargo run --release -- uci             # speak UCI on stdin/stdout
```

## Variant files

A board and army can be defined without Rust with a small TOML file. The piece list is mirrored
for black; use `symbol` when the first letter of a name is not the FEN symbol you want. The
remaining options are `double_push`, `en_passant`, `drops`, `promotions`, and
`max_halfmoves` under `[rules]`. Castling is declared with `[castling.NAME]` sections; each
one names its side and the king/rook origins and destinations. Use the FEN `KQkq` or
Shredder-style rook-file rights and the engine generates, validates, applies, and writes
the same castles everywhere. A file with no castling section simply has no castling.

```toml
[variant]
name = "archbishop-lite"
start_fen = "4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1"

[board]
width = 8
height = 8

[rules]
promotions = "ra"

[castling.kingside]
side = "white"
king_from = "e1"
king_to = "g1"
rook_from = "h1"
rook_to = "f1"

[castling.queenside]
side = "white"
king_from = "e1"
king_to = "c1"
rook_from = "a1"
rook_to = "d1"

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.rook]
betza = "R"
value = 500

[pieces.archbishop]
betza = "BN"
value = 750
```

Use it in the single-variant commands (`fen`, `perft`, `divide`, `play`, `move`, `pgn`, and
`uci`):

```sh
cargo run --release -- perft --variant-file archbishop.toml 2
cargo run --release -- play --variant-file archbishop.toml
```

Castling SAN follows the rook side, so Chess960 layouts where the king steps toward an
`a`-side rook still write `O-O-O`. A king or rook already standing on its final square is
allowed too (either may stay while the other moves). When a castle's king destination is
also an ordinary one-square king move, the coordinate form prints king-to-rook (for example
`b1a1`) so the move stays unambiguous; both that form and king-to-destination parse.

## PGN

`angora pgn <variant> <file> [--out FILE]` replays every game in a PGN file against the
engine's board and writes canonical PGN. Reading and writing share the same SAN
implementation, so disambiguation, captures, promotions, castling, en passant and
check/mate suffixes round-trip. Comments, variations and move numbers are accepted on
input. `--variant-file FILE` works here too.

Drops use the variant extension `Q@e4`; state-change moves have no standard SAN form and
are rejected rather than guessed.

## WebAssembly

Build the single-threaded module and its browser wrapper:

```sh
rustup target add wasm32-unknown-unknown   # once
sh web/build.sh
python3 -m http.server 8080 --directory web  # open http://localhost:8080
```

`web/angora.js` loads `web/angora.wasm` and exposes `search(fen, variant, depth)`:

```js
import { loadAngora } from "./angora.js";

const engine = await loadAngora();
console.log(engine.search("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "orthodox", 4));
// { best: "e2e4", score: 10, depth: 4, nodes: ..., pv: [...] }
engine.dispose(); // release the result buffer and disable this wrapper
```

Run the consumer smoke test with `node web/consumer-test.mjs`. The module uses a small C ABI (`angora_alloc`, `angora_search`, `angora_result_len`, `angora_free`)
and has no JavaScript or wasm-bindgen dependencies. `web/index.html` is a runnable browser demo.

In crazyhouse a promoted piece carries an optional eighth FEN field listing its square
(`... - d4`); if captured it returns to the hand as a pawn. Non-drop variants never emit
it, and reject a non-empty one.

predator's evaluator is terminal-win scoring plus the ordinary evaluator: every optional leaf
term was cut by the strict 95% rule, which keeps a term only if it clears at every node budget
(margin above twice the standard error, paired opening sign test leaning its way), measured at
2,000 and 8,000 nodes and never averaged. queen-safety scored +24 at 2,000 over 256 distinct
games, inside the ±43 band, so it was cut even though 8,000 nodes clears at +69 (signs 40–15).
the cost is recorded: the shipped evaluator gives up that +69 and sits at +55 / +112 against
baseline instead of +112 / +177. forced capture (−16 over 128 games at 8,000) and named
material (14–0–18 at 2,000) were cut the same way.
[docs/predator-plan.md](docs/predator-plan.md) has the rule, the tables and the per-opening
signs; [ROADMAP.md](ROADMAP.md) records the same result beside the other milestones.

remorse is the second custom variant: a capture makes the capturing piece unable to capture
again until a bishop absolves it, and a bishop that captures must absolve itself first.
its rules are stated once, in full, in [docs/predator-plan.md](docs/predator-plan.md). the
mechanism is generic — a per-piece state byte, `Variant::capture_state` and a
`Move::state_change` move kind — so only `src/remorse.rs` knows what "guilty" means.

pieces can be written in a little betza-style notation (`N`, `BN`, `fR`, `cH`), boards can be any
size up to 16x16, and anything a piece list cannot express is a `GameRules` hook.
see [ROADMAP.md](ROADMAP.md) for what works and what is next.

[![CI](https://github.com/weath-cpu/angora/actions/workflows/ci.yml/badge.svg)](https://github.com/weath-cpu/angora/actions/workflows/ci.yml)
