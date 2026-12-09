# Project review plan

Fresh-eyes review of the whole repository. Items are ordered by expected user impact, with
correctness and interoperability ahead of strength tuning and measurement polish. The WASM
wrapper, C ABI, demo, and consumer test are listed at the bottom so they are not reopened.

## Open work, greatest to least

No reviewed item remains open. The Predator capture-lock correction and external validation
are complete below; the widen-match work was already complete.

New feature work (more variants, including atomic and duck chess, and evaluation weights as
data) is planned separately in `docs/variants-and-weights-plan.md`, ordered by impact with the
execution order at the end.

## Completed in this review

- **Default-search tuning overhead** — compared HEAD `cc080bc` against its parent `5fb165e`
  over five interleaved single-threaded 16-game fixed-node runs. The deterministic game
  lines are identical and user CPU was **7.249 s** for the parent and **7.126 s** for HEAD
  (HEAD 1.7% faster, within host noise), so the match-only tuning fields did not slow normal
  play and no hot-path refactor was needed.
- **Time-control and long-time null/LMR validation** — beyond fixed nodes, the aggressive
  tuning met the shipped search at **100 ms/move, 128 games**: **50 W, 25 D, 53 L**, score
  **48.8%**, Elo **−8** (95% **−68..52**). The aggressive variant is not better outside the
  error bar, so the null/LMR constants again stay unchanged. The powered long-time sample
  (500 ms/move, 128 games in 16 batches of eight, `--opening-offset` 0, 4, …, 60 covering
  64 long-set openings) scored **51 wins, 37 draws, 40 losses**, **54.3%**, **+30 Elo**
  (95% **−30..90**). That interval includes an even score, so the aggressive variant is
  still not measured as better and the thresholds stay. The earlier 1 s/move, 8-game
  screen (2 wins, 3 draws, 3 losses) was underpowered and is not used for the decision.
- **Predator rule corrections** — a queen may never capture a rook; while the queen has
  another legal capture, only the queen may move and it must take one (even when the king
  can recapture it), choosing among several; and Predator pawns generate only rook, bishop
  and knight promotions. Tests cover each rule and fail if it is removed;
  `docs/predator-plan.md` and `ROADMAP.md` now state the shipped reading.
- **Exact-rule external Predator validation** — added the generic `kingImmune`,
  `queenNoCaptureTypes` and `exclusiveCapturePieceTypes` rules to the supplied fork and
  configured its `greedyqueen` variant with those plus underpromotion. The tracked patch is
  `docs/salmon-greedyqueen.patch`. Fork perft now matches Angora on the start position,
  queen-vs-rook, multiple captures, the mandatory queen capture that allows a king
  recapture, underpromotion and king-under-attack positions. Two 256-game Predator
  result sets completed with no illegal foreign move: **246–0–10**, score 96.1%, Elo +556
  (95% 448..664), at an identical 2,000-node cap; and **254–1–1**, score 99.4%, Elo +892
  (95% 637..1147), at an identical 100 ms/move clock. The figures are replayed through the
  harness stats path with `angora stats 246 0 10` and `angora stats 254 1 1`. The clock
  figures come from replaying the test fixture's recorded 254–1–1 result, not from a fresh
  timing run.
  The harness applies one limit per game, so these are separate paired controls: equal
  search work and equal thinking time, not a single dual-cap game.
- **Widen match samples** — **done in this pass**. The existing `angora match` harness now
  reports a 95% Elo interval and elapsed time, accepts an explicit `--seed`, and can compare
  the shipped search against an aggressive null/LMR configuration with
  `--engine-tuning aggressive`. It plays the long set's 128 distinct openings from both
  colours, 256 distinct games, at equal fixed nodes. Full sample:
  `angora match --engine-tuning aggressive --opponent self --games 256 --nodes 2000 --openings long --threads 8 --seed 20261206`
  → **97 W, 58 D, 101 L**, score **49.2% (0.49)**, Elo **−5** (95% **−43..32**) in
  **56.62 s**. An identical rerun matched every game line and the score line, so the seed
  and opening set reproduce the sample. The aggressive variant is not measurably better; the
  current null/LMR thresholds stand and no constant changed. New tests cover the match
  statistics, fixed-seed replay, and that the aggressive tuning keeps the check/tactic
  guards; the existing null-material and check guards still pass.
- **Null/LMR threshold retest** — added a repeatable fixed-depth suite to `angora bench`
  (start position depth 6, pawn-ending depth 8, Kiwipete depth 5, position 4 depth 5,
  knight-fork depth 6) reporting nodes, time, score and best move. The aggressive alternatives
  were measured and rejected: the combined null/LMR settings cut the start tree 34,443 →
  8,164 nodes but grew Kiwipete 51,392 → 71,705, and the existing fixed-time match evidence
  is −47 Elo, so the current null formula (minimum depth 3, reduction `2 + depth/6`) and LMR
  settings (minimum depth 3, three full-width moves, step 3) stay.
  Two correctness guards changed behavior instead: a late quiet move that gives check is not
  reduced, and the null-move material guard no longer counts a king as non-pawn material
  (king-and-pawns endings were incorrectly passing). Tests cover both guards. Final suite,
  re-measured after the single en-passant rule corrected the mobility of a mark no pawn could
  use: start 33,405 nodes/score 10/`e2e4`, pawn ending 4,603/10/`e1d1`, Kiwipete
  51,386/−6/`e2a6`, position 4 20,961/−489/`c4c5`, knight-fork 2,241/342/`e6c7`. The fixed
  self-play baseline was re-baselined after the guards changed it, and again after the rule.
- **SEE pin modelling** — SEE now rejects a candidate recapture unless the scratch-board
  position after it leaves the mover's royals safe. That test uses the same attack traversal
  as move generation, so slider pins in any direction, hopper pins, and screens uncovered by
  a capture all work; the old eight-line `is_pinned` helper and the movegen quiet-move
  shortcut that depended on it are gone. `tests/see.rs` covers white and black
  discovered-hopper pins that previously scored +120 instead of +20, alongside the existing
  slider-pin cases. The depth-6 start tree is deliberately re-baselined from 34,515 to
  34,443 nodes with the same score (10) and move (`e2e4`).
- **Custom variant files** — **done in this pass**. A data-only TOML loader now defines the
  board, one mirrored piece list, the start FEN, and pawn/drop/promotion/halfmove options.
  `fen`, `perft`, `divide`, `play`, `move`, `pgn`, and `uci` accept `--variant-file FILE`. Tests
  cover the grammar, validation failures, promotion defaults, drop/halfmove options, and
  the CLI path. Castling is now file-defined too, through `[castling.NAME]` sections.
- **PGN/SAN** — **done in this pass**. `src/pgn.rs` provides one SAN formatter/parser and a
  PGN reader/writer. `angora pgn <variant> <file> [--out FILE]` replays a real file against
  the board and writes canonical PGN; tests cover disambiguation, captures, promotions,
  castling, en passant, check/mate, comments, variations, illegal/ambiguous rejection, and
  a CLI round-trip. Drops use `Q@e4`; state-change moves have no standard SAN.
- **File-defined castling** — **done in this pass**. A variant file declares each castle
  with a `[castling.NAME]` section (`side`, `king_from`, `king_to`, `rook_from`, `rook_to`).
  The loader validates the start-position king/rook and per-side direction, FEN rights
  accept `KQkq` or Shredder rook-file letters, and move generation, make/unmake, SAN/PGN
  and coordinate printing/parsing all use the declared geometry. Tests include a Chess960
  layout, illegal/attacked castles, SAN and PGN round-trips, perft, and the CLI path.
- **WASM wrapper, C ABI, demo, consumer test** — `06313d9` added `loadAngora`, repeated
  `search`, explicit `dispose`/`angora_clear`, the browser demo, the Node consumer test, and
  the wasm32 build. The wrapper no longer exposes a wall-clock field it cannot measure.
- **UCI clocks, asynchronous stop, and search info** — `c0ea85f` and `06313d9` added
  `wtime`/`btime`/increments/movestogo, `infinite`, `stop`, and standard `info` lines.
- **Strict FEN parsing** — `22bf350` rejects trailing FEN fields instead of accepting a valid
  prefix.
- **Repository quality gates** — `edb110b` added CI formatting, clippy, debug/release tests,
  the fixed depth-six node check, and the wasm build.

## Verification rule

Every change must leave these green: `cargo fmt --all -- --check`, clippy with
`-D warnings`, debug and release `cargo test`, release build, the wasm32 lib build,
`sh web/build.sh`, and `node web/consumer-test.mjs`.
