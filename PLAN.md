# Project review plan

Fresh-eyes review of the whole repository. Items are ordered by expected user impact, with
correctness and interoperability ahead of strength tuning and measurement polish. The WASM
wrapper, C ABI, demo, and consumer test are already complete and are listed at the bottom so
they are not reopened.

## Open work, greatest to least

1. **Retest null/LMR thresholds** — the aggressive tuning was reverted because it did not
   beat the defaults on held-out games; the remaining question needs longer controls and an
   external opponent, not another local tuning pass.
2. **Widen match samples** — the default match is eight games. Keep the small default for a
   quick signal, but use the long opening set and more games before making strength claims.

No new item from the review outranks these two. The SEE correctness gap below was the
highest-ranked open item and is now closed.

## Completed in this review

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
