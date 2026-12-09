# Angora — Roadmap

Angora is an ultra-flexible chess engine: it does not hard-code 8×8 chess. Boards, armies,
piece movements, special moves and game rules are all data, and anything that does not fit is a
rule hook.

## Design principles

1. **Pieces are data.** A piece is a list of *movement atoms* (leapers, sliders, hoppers) plus a
   value, a symbol and a royal flag. Any piece anyone can describe with atoms can be played.
2. **Boards are data.** Width/height are per-variant (1–256 squares). Coordinates are `(x, y)` with
   `y = 0` being white's home rank.
3. **Rules are hooks.** Anything irregular (castling geometry, promotion zones, double pawn push,
   en passant, an arbitrary material limit, a capture date) lives behind a small `GameRules`
   trait, not inside the search.
4. **The search never knows the variant.** Movegen + eval + search only consume `Position` and
   `&dyn GameRules`, so every variant is equally fast and every rule is equally legal.

## Beyond Stockfish

A stockfish-shaped engine is 8×8 with two armies of the same 16 pieces and one king each. It
would have to be rebuilt, not tuned, for any of these; Angora should handle all of them:

- **More than 8 pawns** (or any number of any piece) on a side: armies are lists of piece specs,
  not counts, and nothing caps a side at one queen or eight pawns.
- Armies that are asymmetric (Maharaja: one amazon against a full orthodox army), larger or smaller
  than 16 pieces, and with **any number of royal pieces** per side.
- Boards larger or smaller than 8×8, up to 256 squares, including 10×8 (Capablanca) and 5×5 (Petit).
- Pieces with no orthodox analogue: compound leapers, hoppers (grasshopper, cannon) and any Betza
  atom mix, including pieces that only capture over a screen.
- Rules that read material, clocks or the wall clock, which a stockfish move generator cannot express;
  zugzwang-prone variants also tell the search to drop its null move.
- The search is variant-blind, so a new variant costs the same speed as orthodox (piece lists, SEE
  and ordering never scan a fixed 8×8 board).

## Phase status

| Phase | Milestone | Status |
|------|-----------|--------|
| 0 | Atoms, piece specs, Betza-style piece notation | **done** |
| 0 | Rectangular geometry for any board size | **done** |
| 0 | Move encoding (normal / promo / castle / en passant / drop) | **done** |
| 0 | FEN in/out for arbitrary variants, Zobrist hashing | **done** |
| 0 | Generic move generation + attack detection | **done** |
| 0 | Make/unmake with full undo records | **done** |
| 1 | `GameRules` hook layer (move gating, promotions, outcomes) | **done** |
| 1 | Castling declared per variant (any geometry) | **done** |
| 1 | Double pawn push / en passant as variant data | **done** |
| 2 | Alpha–beta with PVS, TT, quiescence, move ordering | **done** |
| 3 | Perft suite for orthodox chess + make/unmake invariants | **done** |
| 4 | Built-in variants: Orthodox, Capablanca, Petit (5×5), Cannons, Maharaja, Predator, King of the Hill, Atomic, Duck, Three-check, Antichess | **done** |
| 4 | Cross-variant contract tests: perft ≡ divide, perft(1) ≡ legal list, weighted random walk | **landed** |
| 4 | Rule features behind variant data: exploding captures (`Variant::explode_captures`), a duck phase (`Variant::duck_kind` + `Position::duck_pending`) | **done** |
| 4 | Atomic chess audited against Fairy-Stockfish: the capturing pawn explodes too, check applies (a capture that explodes the enemy king stays legal), kings may touch, and perft is pinned to 20 / 400 / 8,902 / 197,326 / 4,864,979 | **done** |
| 4 | Duck chess: a mating piece move ends the game before the placement, a placement may not land on an occupied square, and both variants have a full self-play game that reaches a terminal position with no illegal move | **done** |
| 4 | Evaluation weights as variant data (`EvalWeights`, `[eval]` section) | **done** |
| 4 | Play weights as variant data (`PlayWeights`, `[play]` section); seeded tests show each knob raising its own frequency, and every weight is a UCI `setoption`. Style knobs `develop` (opening), `check` (attacking) and `sacrifice` (giving material) join them, and every play key accepts `-500..=500` so a kind of move can be pushed down too | **done** |
| 4 | Antichess: compulsory captures, capturable king, promotion to a king-move piece; perft pinned to Fairy-Stockfish's own suite (153,299 / 3 / 2,557) | **done** |
| 4 | Antichess giveaway evaluator: material as a liability, a thinness table for an almost empty army, and a cost for the forced captures the side to move would have to make; +63 elo over the negated ordinary score in 1,000 equal-depth self-play games, no measurable change against Fairy-Stockfish (the gap there is search, not the score) | **done** |
| 4 | Three-check: a per-side check count in `Position` (hashed only when non-zero, in the FEN, unwound by `unmake`), `WinReason::ThreeCheck` ahead of the ordinary outcomes, orthodox move generation and perft (20 / 400 / 8 902) pinned | **done** |
| 4 | Weight files: the `[eval]`/`[play]` sections without a board, merged file over file and applied with `--weights` from `play`/`uci`/`match` (both sides of a match); `angora weights` prints or writes the combined table | **done** |
| 4 | Remaining variants from the plan: Horde (pawn army with no king, an extermination win), Chess960 (`rnbbqknr` with king-to-rook castling and X-FEN/Shredder rights), Berolina (diagonal-stepping pawns); perft against Fairy-Stockfish's published rows (horde 8/128/1 274/23 310 for the start plus four depth-4 positions, berolina 1 047/46 643/1 983 with an engine-derived 30/900/28 328 start), and 20/400/8 984 for chess960, each with a self-play game | **done** (`tests/horde.rs`, `tests/chess960.rs`, `tests/berolina.rs`) |
| 5 | Evaluation & ordering: mobility, king safety, pawn structure, SEE (pin-aware), hand-set weights | **done** |
| 5 | Search strength: null move, LMR, aspiration windows; thresholds retested, guards fixed | **done** |
| 6 | Strength harness: self-play + reference + timed matches, tactical suite, loss replay, elo estimate | **landed** |
| 6 | Drops (shogi / crazyhouse) as first-class moves | **landed** |
| 6 | JSON / TOML variant loader so new variants need no Rust | **landed** |
| 7 | Single-thread WASM build + JS glue (`wasm-bindgen`) | **done** |
| 7 | UCI adapter (server + foreign-engine matches), elo vs Stockfish measured | **landed** |
| 7 | PGN/SAN support | **landed** |

## Milestones in detail

### M1 — Rule engine (landed)
- `GameRules::move_allowed` gates any move. Gets the whole position, so rules can look at
  material, clocks, or the wall clock.
- `GameRules::promotions` returns the promotion *choices* (kind ids per side) for a landing
  square; the move generator expands one move per choice.
- `GameRules::outcome` gives checkmate/stalemate/50-move/repetition. Variants override it.
- `GameRules::allows_null_move` lets a zugzwang-prone variant forbid the search's null move.

Acceptance: a rule that gates any move (a protected piece, a material limit, a clock) is
playable by the search and both players agree which moves are legal. **Landed in
`src/rules.rs`; the Tuesday-cardinal demo and its variant were removed.**

### M2 — Search (landed)
- Iterative deepening, PVS, transposition table with mate-score adjustment, killer/history
  ordering, MVV-LVA captures, quiescence with stand-pat, repetition & 50-move draws.
- Node/time/depth limits; `search()` never panics on terminal positions.

### M3 — Correctness (landed)
- Perft: start position (20 / 400 / 8 902 / 197 281), Kiwipete (48 / 2 039 / 97 862),
  position 3 (14 / 191 / 2 812), position 4 (6 / 264 / 9 467).
- Make/unmake round-trip invariant (FEN, hash, clocks) after every leaf.
- FEN round-trip for every built-in variant.

### M4 — Variant library (landed)
- `orthodox` — standard chess, castling, double push, en passant, promotion.
- `capablanca` — 10×8, archbishop and chancellor, four castlings.
- `petit` — 5×5, no castling, no double push, promotion on the last rank.
- `cannons` — 8×8 with hopping cannons instead of knights.
- `maharaja` — one amazon against a full orthodox army (asymmetric armies).
- `predator` — orthodox board and army with an immune king, a queen only a king may capture,
  forced queen captures, no queen capture of a rook, and wins by named-piece extinction or a
  king capturing the queen. Pawns may only underpromote. Check and checkmate do not apply.
  The rule reading is fixed: while the queen has a legal capture, only the queen may move and
  it must capture (even if the opposing king can recapture it); a queen may choose among
  multiple legal captures, and a rook is not a legal queen capture (so a lone rook does not
  force the queen). Named pieces for extinction are pawns, knights and bishops. The rules are a `GameRules` wrapper;
  Predator scores terminal wins (queen capture and extinction, so the win survives deeper
  search). The external fork uses the same exclusive queen-capture lock; 256-game samples
  had no illegal foreign move: 246–0–10 (96.1%, +556, 95% 448..664) at 2,000 nodes and
  254–1–1 (99.4%, +892, 95% 637..1147) at 100 ms/move. The figures are replayed through
  the harness stats path with `angora stats 246 0 10` and `angora stats 254 1 1`; the clock
  figures come from the test fixture's recorded 254–1–1 result, not from a fresh timing run. These are
  separate paired controls, because the harness applies one limit per game. Every optional leaf weight was measured and cut by the strict 95% rule below:
  named material (14–0–18 at 2,000 and 16–0–16 at 8,000 against terminal-only), the
  forced-capture bonus, and finally queen-safety at 2,000 nodes. The shipped evaluator is
  terminal scoring plus the ordinary evaluator. `PredatorRules::baseline` keeps identical
  rules with the ordinary evaluator for A/B matches and `PredatorRules::terminal` keeps only
  the terminal score; baseline is the harness opponent (`--opponent baseline`), and terminal
  is what the shipped engine uses.
- `remorse` — orthodox board and army where a capture leaves the capturing piece guilt-ridden:
  it may still move and still gives check, but cannot capture until a guilt-free bishop
  absolves it in place, spending that side's move. A bishop that captures may not move at all
  until it absolves itself in place. The mechanism is general, not Remorse-shaped: a
  per-piece `Piece.state` byte hashed per (square, state) (FEN does not encode it; replay
  reconstructs it), `Variant::capture_state` names the state a capture gives, and
  `Move::state_change` (`MOVE_STATE`) changes any piece's state in place. `RemorseRules`
  supplies the legality rule and its state changes through `GameRules::extra_moves`; the
  `GUILTY` value and what it means live only in `src/remorse.rs`. `movegen::is_tactical`
  treats state changes as quiet, so quiescence does not see a friendly target as a capture.
  The full plan, the settled decision rule and the recorded measurements are in
  [`docs/predator-plan.md`](docs/predator-plan.md).

  The long opening set is 128 held-out, non-transposing lines with distinct pawn structures
  (open games, Sicilian, French, Caro-Kann, Pirc/Modern, Alekhine, Scandinavian, English,
  Réti, Catalan, Indian defences, Benoni/Benko, Dutch, Slav complex, London, Colle, Torre,
  Trompowsky, Ruy Lopez), generated through the engine and checked for legality and
  uniqueness by `tests/matches.rs`. `matches::distinct_openings` deduplicates by board, side
  to move, castling and en-passant target, and `matches::distinct_game_budget` — also tested —
  decides the counts the header prints: `--games 64` covers 32 openings and 64 distinct
  games, `--games 128` 64 openings and 128 games, `--games 256` all 128 openings and 256
  games. Records elsewhere in this file that say "eight openings" predate the widening.

  **Decision rule (95%).** Each comparison is measured at every node budget on its own and
  never averaged. A term is kept only if, **at every budget**, its margin clears the 95% band
  — twice the standard error, about ±86 Elo over 64 distinct games, ±61 over 128 and ±43 over
  256 — and the paired opening sign test leans its way there. A margin inside the band is not
  a pass, and a negative margin at any budget vetoes the term. This is the strict reading. An
  earlier version let one budget clear while the others only had to be non-negative; that
  allowance let a term hide behind its deeper budget while the shallower one showed no
  measurable gain, so it is withdrawn. A term must be measurable everywhere it is claimed to
  help. When a comparison cannot clear the band at the sample it was run on, that
  single comparison is rerun at the larger distinct sample before the verdict. An earlier
  one-standard-error reading (±45 at 64 games) was too lax and is also withdrawn.

  Fixed-node results, 64 distinct games per matchup, both colours (as printed by the
  harness):

  | evaluator | vs baseline 2k | vs baseline 8k | vs terminal 2k | vs terminal 8k |
  |---|---|---|---|---|
  | queen-safety (cut) | 42–0–22 (+112) | 47–0–17 (+177) | 37–0–27 (+55) | 37–0–27 (+55) |
  | terminal-only (shipped) | 37–0–27 (+55) | 42–0–22 (+112) | 32–0–32 (+0) | 32–0–32 (+0) |
  | forced-only (cut) | 37–0–27 (+55) | 38–0–26 (+66) | 32–0–32 (+0) | 33–0–31 (+11) |
  | two-term (cut) | 49–0–15 (+206) | 48–0–16 (+191) | 44–0–20 (+137) | 39–0–25 (+77) |

  Paired opening sign tests at 64 games (better–worse over 32 openings): queen-safety over
  terminal 9–4 at 2,000 and 10–5 at 8,000; terminal over baseline 5–0 and 11–1. The two cut
  rows were measured before their scoring was removed, so they are records rather than
  reproducible commands.

  The one-standard-error reading kept queen-safety at +55 on a ±45 bar. Under the 95% rule
  that margin does not clear, so only the deciding comparison — queen-safety against
  terminal-only — was rerun at both budgets over 256 distinct games (all 128 openings). It
  printed 137–0–119, +24 (signs 23–14) at 2,000 and 153–0–103, +69 (signs 40–15) at 8,000.
  The band at 256 games is ±43: the 8,000-node margin clears, the 2,000-node margin does not.
  Under the strict every-budget rule that is a failed term, not an unresolved one.

  Forced-capture had two candidate comparisons. Standalone it was 32–0–32 (0) and 33–0–31
  (+11), which clears nothing. Its only other case was the interaction margin over
  queen-only: 39–0–25 (+77; signs 13–6) at 2,000 — inside the ±86 band at 64 games — and
  34–0–30 (+22; signs 8–6–18) at 8,000. That 8,000-node comparison was the sole one able to
  keep the term, so it alone was rerun with 128 distinct games (all 64 openings): 61–0–67,
  −16 Elo, signs 13 better–16 worse. Negative at one budget vetoes it. The other interaction
  margin, full over forced-only, was 36–0–28 (+44) at both budgets — inside the band, and it
  is moot once the term fails on its own interaction comparison.

  Verdicts under the strict 95% rule:
  - **Queen-safety — cut.** At 256 distinct games it is +24 with signs 23–14 at 2,000, inside
    the ±43 band, so it fails the strict rule even though 8,000 nodes clears at +69 (signs
    40–15). Recorded cost: the shipped evaluator gives up that +69 margin at 8,000; its
    64-game margin over terminal-only (+55 at both budgets) disappears by construction; and
    against baseline it moves from +112/+177 to +55/+112 (2,000/8,000). The term, its mode,
    its constant and its CLI option are removed.
  - **Forced-capture — cut.** Standalone 0/+11, and its interaction margin was −16 over 128
    games at 8,000 — a negative margin, which vetoes the term. Removed from the evaluator,
    along with its mode and CLI option; the forcing rule itself is unchanged. Cost of the
    cut: the old two-term default was +77 at 2,000 over queen-only (signs 13–6) and +22 at
    8,000 (8–6), so the shipped default gives up that 2,000-node margin, which the larger
    8,000-node sample shows was not a durable gain. With queen-safety also cut, the shipped
    default is terminal-only at +55/+112 against baseline, down from the two-term +206/+191.
  - **Terminal scoring — kept, and not subject to the rule.** It is win recognition, not a
    tunable leaf weight: a queen capture or the last named piece must score as a win before
    the ply cap. It measures +112 at 8,000 over baseline (signs 11–1) and +55 at 2,000, and
    it is what makes a queen-capture win survive deeper search.
  - **Named material — cut** (measured 14–0–18 at 2,000 — a negative margin at that budget —
    and 16–0–16 at 8,000).

### M5 — Strength (in progress)

Landed:
- **Mobility**: the evaluator's single internal traversal walks every non-royal piece's atoms
  once, counting target squares for both sides (via the shared `movegen::for_each_target`
  traversal), scored at 2 cp per move, capped at ±40 so big boards cannot dominate. The same
  pass gathers material plus PST and the phase material, so `evaluate` never walks the board
  a second time.
- **Simple king safety**: the same traversal builds per-square attack maps; for each royal piece
  the evaluator sums enemy attacks in its 3×3 neighbourhood (4 cp each, faded out towards the
  endgame) and adds 5 cp per own pawn directly in front of it.
- **Pawn structure**: the same pass also counts each side's pawns per file and keeps the
  lowest and highest pawn rank on each file, so the term needs no board scan. It takes
  10 cp off per extra pawn on a file (doubled), 12 cp off per pawn with no friendly pawn
  on an adjacent file (isolated), and adds 10 cp per rank a passed pawn has advanced from
  its start row, capped at six ranks so a tall board cannot dominate the score (a
  seventh-rank passer is worth 60). A passed pawn has no enemy pawn ahead on this or an
  adjacent file, read from the per-file front ranks. Subtotals are white-positive and
  symmetric. Covered by `tests/eval.rs` (doubled, isolated, passed, mirror). A/B against
  the previous build: the depth-6 start tree grows 20 060 → 20 256 nodes (+1.0%) with the
  same `e2e4` and score 16 → 17, while the fixed 1.5 s run goes from depth 10 (mean
  886 760 nodes) to depth 11 in 5 of 6 interleaved rounds (mean 882 213 nodes, a wash).
  6 of 8 depth-6 suite best moves are unchanged (the QGD now prefers the passed-pawn
  push `c4c5` over `d1d3`, and a rook ending `f2f4` over `d1d4`; both are positional
  pawn pushes, not vanishing tactics). The 10/12/10 cp weights are hand-set.
- All three terms share that one variant-blind pass (royalty and pawn kinds are variant
  data), exposed as `eval::mobility`, `eval::pawn_structure` and `eval::king_safety` and
  covered by `tests/eval.rs`; the shared `Analysis`/`analyze` stay private so the public
  surface does not grow.

Also landed:
- **Static exchange evaluation** (`see::see`): the exchange is simulated on a scratch board,
  cheapest attacker first, over the shared atom attack test, so hoppers and any custom piece
  join exchanges correctly; x-ray attackers are discovered as pieces are removed and royal
  pieces never join an exchange. A candidate recapture is accepted only when the board after
  it leaves the mover's royals safe. That test runs on the scratch board through the same
  attack traversal as move generation, so pins by sliders in any direction, hopper pins, and
  screens uncovered by a capture are handled without a separate pin detector. It orders
  captures in the main search: captures that win material rank above the killers, captures
  that lose material below them, expressed with an ordered (category, score) key rather than
  fixed numeric bands, so any variant's piece values keep the categories apart. The
  simulation terminates because every step removes a piece from the scratch board (no depth
  cap needed), and the scratch board is never restored because it is thrown away when `see`
  returns. Quiescence still uses the cheaper MVV-LVA score. Covered by `tests/see.rs` (free
  capture, even trade, losing capture, x-ray attacker, slider and discovered-hopper pins,
  quiet move).
- **Hot path and data cleanup**: legal moves are generated straight into the caller's buffer and
  compacted in place (one allocation instead of two), quiescence generates only legal tactics and
  filters them *before* the make/unmake legality test, check status is computed only at nodes
  without moves, and repetition detection scans back only to the last irreversible move. The
  depth-6 tree is unchanged (87 741 nodes) and the depth-6 run is about twice as fast. Betza `G`
  and `H` now match their table: a grasshopper lands one square past its screen (`G3` up to
  three) and a cannon slides quietly to it and captures the first piece beyond (`cH` only the
  capture). Dead helpers (`eval::material`, `Position::piece_spec`, `Variant::royal_squares`,
  `movegen::legal_moves`) are gone. Covered by `tests/perft.rs` and `tests/search.rs`.
- **Piece and royal lists**: `Position` keeps board-ordered occupied-square lists per side and
  royal-square lists, maintained by make/unmake. `is_attacked`, `in_check`, move generation and
  the evaluator walk only pieces instead of scanning the whole board, and `has_royal` is O(1).
  The lists are verified against a fresh board scan after every make and unmake in the tests,
  including castling, en passant, promotions and a cannon, and the depth-6 tree is still exactly
  87 741 nodes. The insert/remove helpers are shared by `Position` and `from_fen` fills the lists
  with plain pushes in board order, and make/unmake debug-assert that a removed square was present.
- **SEE in quiescence**: quiescence orders its captures by the exchange value and skips clearly
  losing captures unless the side to move is in check (where a capture can be one of the few
  legal evasions); quiet promotions stay and go first. A capture whose victim is worth more
  than the attacker cannot lose material, so it skips SEE and keeps MVV-LVA ordering. This is
  where SEE is on the hot path: the depth-6 tree falls from 87 741 to 80 415 nodes (−8.3%).
  The check test now runs once at the top of every quiescence node (an in-check node cannot
  stand pat, so it must be known before scoring); the in-check branch neither prunes nor
  stands pat. A three-way interleaved A/B over 8 rounds picks the pruning threshold: prunes
  at `see < 0` is the fastest arm at depth 6 (1.607 s total vs 1.674 s for pre-SEE MVV-LVA
  ordering and 1.638 s for pruning only losses of a pawn or more), and the fixed 1.5 s run
  is a wash (means 823 168 vs 837 248 vs 807 040 nodes).   So the pruning stays at zero:
  tuning it down loses nodes and time, and reverting it loses the smaller tree. Covered by
  `tests/see.rs` and `tests/search.rs`.
- **Delta pruning in quiescence**: a tactic is skipped when its optimistic material gain (the
  captured piece plus any promoted piece, ignoring the attacker) plus a 200 cp margin still
  cannot reach alpha, the side to move is not in check, and alpha is below the mate window
  (`MATE − 200`). The gain is deliberately an overestimate and the margin points the same way,
  so the prune only fires when even the best case fails. The quiet path is out of check by
  construction, and quiescence now returns a mate score for a leaf checkmate, so the
  mate-window guard keeps a mating capture from being pruned. It prunes on top of the SEE
  prune, so the depth-6 tree falls from 80 415 to 79 740 nodes (−0.8%). In an
  interleaved A/B over 8 rounds, depth-6 totals 1.583 s vs 1.610 s and the fixed 1.5 s run is
  a wash (means 831 616 vs 824 576 nodes), so the prune is kept for the smaller tree at no
  measured cost. The 200 cp margin is the conventional delta margin, not swept; `victim_value`,
  `attacker_value` and `material_gain` are shared with the SEE ordering, and the per-node
  `gain_limit` (one subtraction) keeps the comparison per move to `<=`.
  The remaining risk is a capture whose follow-up capture chain wins more than victim + 200
  (rare, accepted as with other engines); no test reaches it.
- **SEE pruning at interior nodes**: a capture in the main search is skipped when its exchange
  loses at least `80 cp × remaining depth` (depth < 7), once another move is already scored
  and the side to move is not in check. The threshold is depth-dependent because a deeper
  search can spend more material on a long-term point, so a shallow move must fail harder to
  be discounted. The prune costs nothing extra: ordering already runs SEE on every capture,
  and `order` now hands back its `(category, score)` keys, so only *clearly losing* captures
  (the only ones whose key holds the exchange value) enter the test, while promotions, TT
  moves and captures of a more valuable victim are out of it. The first move searched is
  never pruned, so a node always keeps a move, and a side in check is exempt, where a
  capture can be one of the few evasions; the check test is lazy, so only a node with a
  candidate pays for it. An interleaved A/B over 8 rounds in one binary (env switch, then
  removed) shows a small win: the depth-6 tree falls from 79 740 to 79 008 nodes (−0.9%)
  with the same score and best move, and the fixed 1.5 s run is a wash (both arms reach
  depth 7 in 6 of 8 rounds; means 572 544 vs 583 168 nodes). It is kept for the smaller tree;
  the gain is small because SEE ordering already puts losing captures last, so they are rarely
  reached before a cutoff. As in other engines, the prune accepts two risks: SEE cannot see
  a hop's screen or a mating net, so a sacrifice that wins that way is dropped, and a
  dropped move is missing from the node's bound.
- **Legality-aware SEE (pins)**: before a candidate recaptures, SEE makes that capture on
  its scratch board and checks the mover's royals with `movegen::royal_attacked_on`, which
  uses the same atom attack traversal as `is_attacked`. A recapture that exposes a royal to
  a slider in any direction, a hopper, or a screen uncovered by the move is rejected; a
  pinned piece that stays on its pin line is still legal. The test is lazy: only a candidate
  recapturer pays for it. The earlier eight-line detector, its measurement and its gap for
  hoppers/exotic sliders are superseded by item 7 in the review follow-ups. Covered by
  `tests/see.rs` (slider pins, white and black discovered-hopper pins, and unpinned
  counterparts).
- **SEE square lists (tried, reverted twice)**: carrying the per-side lists into SEE's scratch
  board, so each recapture walks that side's pieces instead of scanning the board, was measured
  before quiescence called SEE (no change) and again with an interleaved A/B now that it does:
  depth-6 totals 1.010 s scan vs 1.035 s lists, fixed 1.5 s 4.073 M vs 4.072 M nodes. The two
  list clones cancel the shorter attacker walk, so the lists do not pay and SEE keeps the scan.
- **Null-move pruning, guarded for zugzwang**: after the TT probe, a node at depth ≥ 3 that is
  not in check, outside the mate window and with a non-pawn piece passes the turn and searches
  it `3 + depth/6` plies shallower on a zero window; a fail-high is returned as the score.
  Four guards keep it sound: no pass in check, none in the mate window, none in a pawn ending
  (where having to move is often the disadvantage), and none at all when the variant says so
  through `GameRules::allows_null_move` (still default-on for every built-in variant).
  `Position::make_null`/`unmake_null` push a normal undo record with an empty move, so the
  hash, clocks, en passant target and side flip are maintained like a real move.
- **Null-move soundness guards**: the pass runs only in a zero-window node
  (`alpha + 1 == beta`), so a PV score is never a bound, and a fail-high is accepted only
  when `movegen::has_legal_move` finds a real move, so a stalemate node cannot cut (the
  pass would fail high there and the parent would trust the bound as a cutoff). The check
  stops at the first legal move and only the cutoff path pays for it. The legality test
  itself (make, test the mover's royals, unmake) exists once, in one private
  `leaves_mover_safe`, and one private `retain_legal` filter serves the legal, the
  tactical and the early-exit variants. Measured on a
  fixed-depth-6 tactical suite of 8 positions (Italian, Kiwipete, positions 3 and 4, a QGD,
  WAC.001/.002 and a rook endgame), interleaved old/new over 4 rounds: all 8 best moves
  and scores are identical (203 402 vs 203 379 nodes). The depth-6 start-position tree is
  20 060 vs 20 054 nodes with the same score 16 and `e2e4`, and the fixed 1.5 s run reaches
  depth 10 in every round (means ≈670 000 vs ≈658 000 nodes).

- **Late move reductions**: a later quiet move outside check at depth ≥ 3 is searched one ply
  shallower first (one more for every extra two plies); only a move that beats alpha at that
  depth is re-searched at full depth, then with the open window. The first three moves, tactics
  and a side in check keep full width. Both share the node's single lazy check test.
  Measured with a four-arm interleaved A/B over 6 rounds in one binary (env switches, then
  removed): the depth-6 tree falls from 79 008 to 57 382 nodes with the null move (−27%), to
  36 286 with the reductions (−54%) and to 20 060 with both (−75%); the fixed 1.5 s run goes
  from depth 7 to depth 8 (mean ≈664 000 nodes) and depth 9–10 (mean ≈545 000 nodes). The
  depth-6 score moves from 10 to 2 and 16 as the tree changes; the best move stays `e2e4`.
  Both are kept.

- **Aspiration windows**: every iteration after the first searches ±25 cp around the previous
  score and doubles the width on a fail, widening only the failing side, so a stable position
  needs one search per depth. The first depth always searches the full window, so a full
  window cannot fail and the loop always terminates; a mate score widens all the way to the
  mate window and is still found. Covered by `tests/search.rs` (a mate found through repeated
  widening, and a lost position that keeps its large negative score). Measured with an
  interleaved A/B over 6 rounds in one binary (env switch, then removed): the deterministic
  depth-6 tree falls from 20 276 to 19 624 nodes (−3.2%) with the same score 17 and `e2e4`,
  and the depth-6 node rate rises ≈10–12% (452 → 496 knps and 402 → 451 knps in the two
  A/Bs). The fixed 1.5 s run is a wash: widening both sides on a fail gave mean depth
  11.5 vs 11.0, and the kept failing-side-only widening 10.5 vs 10.67, so the fixed-time
  depth does not move (≈565 000 vs ≈540 000 nodes). A review pass folded the two bound
  tests into one fail-side branch (dropping an unreachable edge case) and confirmed that the
  first depth's full window cannot fail, so the loop always ends. The 25 cp width was kept
  after an interleaved sweep against 12 and 50 cp (below), not assumed.

- **Null-move, LMR and aspiration thresholds (retested locally, constants kept)**: the
  fixed-depth suite added to `angora bench` measured the current settings against the
  aggressive alternatives. Combined aggressive null/LMR: start depth 6 34,443 → 8,164 nodes,
  Kiwipete depth 5 51,392 → 71,705, position 4 depth 5 20,849 → 20,844, knight-fork depth 6
  2,609 → 1,512, fixed 1.5 s depth 9/score 7/`d2d4` → depth 13/score 10/`d2d4`. Null-only:
  start 26,242, Kiwipete 71,375, position 4 21,884, knight-fork 1,588. LMR-only: start 11,699,
  Kiwipete 49,747, position 4 20,171, knight-fork 2,004. The start tree shrinks, but the
  Kiwipete tree grows badly with the null settings, and the earlier fixed-time match was
  −47 Elo (40–3–53 over 96 games), so the current null formula (minimum depth 3, reduction
  `2 + depth/6`) and LMR settings (minimum depth 3, three full-width moves, step 3) stay.
  A widened fixed-node match on the full long set (128 openings, 256 games) scored
  97–58–101 for the aggressive build, score 0.49, Elo −5 with a 95% interval of −43..32;
  the aggressive variant is therefore not outside the error bar and the constants stay.
  A time-control sample (100 ms/move, 128 games) was 50–25–53, score 48.8%, Elo −8 with a
  95% interval of −68..52, so the fixed-node conclusion also holds outside fixed nodes.
  `angora match --engine-tuning aggressive` reproduces that comparison, and the same seed
  and openings replayed every game line identically. Two correctness guards were fixed: checking quiet moves are
  no longer reduced, and `has_non_pawn_material` no longer counts a king, so king-and-pawns
  endings cannot take the null move. The final suite, re-measured after the single
  en-passant rule, is start 33,405/score 10/`e2e4`, pawn ending 4,603/10/`e1d1`, Kiwipete
  51,386/−6/`e2a6`, position 4 20,961/−489/`c4c5`, and knight-fork 2,241/342/`e6c7`. The fixed
  self-play baseline in `tests/matches.rs` was deliberately re-baselined. Historical measurements from the older tuning sweeps follow.

- **Null-move, LMR and aspiration thresholds (original tuning, reverted)**: three interleaved A/B
  sweeps in one binary (env switches, then removed) picked `NULL_MOVE_MIN_DEPTH = 2`,
  `NULL_MOVE_DIV = 4` (`2 + depth/4`), `LMR_MIN_DEPTH = 2`, a one-move full-width prefix and
  kept the 25 cp window; the 80 cp SEE margin was not swept. The final A/B over 6 interleaved
  rounds fell from 19 624 to 8 387 depth-6 nodes (−57%) with score 17 → 5 and the same `e2e4`,
  and the fixed 1.5 s run went from mean depth 10.5 (6 of 6 rounds ≤ 11) to depth 13 in 6 of
  6 rounds. The fixed-depth score moved because these are search-threshold changes, not eval
  changes, so it was not a strength measure. A fixed-time match on a 12-opening set was a
  worse (40–3–53 over 96 games with the corrected old build, score 0.43, elo about −47,
  roughly −115 to +20 at 95%; the earlier 92-game table's 44–1–47, score 0.48, used the
  step-2 hybrid as its old arm), and at equal fixed
  depth the tuned build was weaker (3–5–0 against depth 1 and 2–1–5 against depth 3; before:
  8–0–0 and 3–2–3). So the five thresholds were reverted. The first revert set
  `LMR_STEP = 2` and measured 18 109 depth-6 nodes, which did not match the 19 624 baseline:
  the sweep table's "kept 3" for the LMR step meant step 3 was already the existing value,
  not a change, so the pre-tuning build had step 3. The constant was corrected
  (`NULL_MOVE_MIN_DEPTH = 3`, `NULL_MOVE_DIV = 6`, `LMR_MIN_DEPTH = 3`, a three-move
  full-width prefix, `LMR_STEP = 3`; the 25 cp window stays) and the depth-6 tree is now
  19 624 nodes (score 17, `e2e4`), matching the pre-tuning column; the fixed 1.5 s run
  reached depth 10–11 in ≈436 000–643 000 nodes here. The fixed-time table was also re-run
  against this corrected old build: 21–1–26 at 100 ms (48 games), 11–0–13 at 250 ms
  (24 games) and 8–2–14 at 500 ms (24 games), 40–3–53 over 96 games (score 0.43, elo
  about −47), so the conclusion is unchanged and stronger. The original 500 ms arm
  (11–9) used the step-2 hybrid; with the corrected old build it is 8–2–14. The
  sweep table below is kept as the record that led to the decision. Covered by
  `src/search.rs`'s unit test on the two depth formulas and by `tests/search.rs`.

- **Automated eval tuning, tried and removed**: a one-sided SPSA tuner over eight eval
  weights (tempo, mobility weight/cap, king danger, shield, doubled, isolated, passed)
  was built, with a runtime `Weights` set and `Player::Weighted`, then deleted after it
  failed held-out validation. At fixed depth (`tune --rounds 25`, 200 games) the best
  training candidate scored 0.69 over the four training openings; against the defaults
  on a held-out set (8 openings, both colours, 16 games per depth) it scored 0.44 at
  depth 3 (elo −44) and 0.50 at depth 4 (elo +0). At fixed time (`tune --rounds 10
  --movetime 20`, 80 games) the best training candidate scored 0.81, but the held-out
  validation scored 0.38 (elo −89). The defaults against themselves score exactly 0.50,
  so the harness is symmetric. Neither regime beat the defaults, so the tuner, its
  commands and the runtime weights were removed rather than kept unvalidated; the
  hand-set constants are unchanged. Covered by `tests/matches.rs` (self-play replays
  identically) and the eval terms' unit checks.

Still to do:
- No automated eval tuning: SPSA was tried at fixed depth and fixed time and did not beat
  the defaults on held-out openings; a future attempt needs a held-out objective first.

### M6 — Extensibility (in progress)

Landed:
- **Drops and hands** (`Move::drop`): `Position` keeps a per-side pocket of captured
  pieces, filled by captures and spent by drops. A variant opts in with `Variant::with_drops`;
  the built-in `crazyhouse` variant is orthodox plus drops. The move generator emits a drop
  for every held kind on every empty square the rules allow, and the normal legality filter
  makes a drop that fails to answer a check illegal. The default `GameRules::drop_allowed`
  keeps royal pieces out of the pocket and forbids pawn drops on either back rank; a variant
  can override it. Hands are part of the Zobrist key, the undo record reverses captures and
  drops, and a seventh FEN field (`Q`, `Qn`, or `-`) carries the pocket. Drop moves use UCI's
  `Q@e4` form, so matches and replayed records round-trip them too. Pawn drops zero the
  halfmove clock; drops of other pieces do not. Promoted identity is tracked only for
  drop variants: a promoted queen/rook/bishop/knight that is captured goes to the hand as
  a pawn, a drop always creates an unpromoted piece, and undo restores the flag with the
  captured piece. An eighth FEN field lists promoted squares (`... - d4,e5`) only when a
  drop variant actually has one; six/seven-field FENs and all non-drop variants are
  unchanged. Covered by `tests/drops.rs` (FEN/hash round-trip, capture-to-hand, promoted
  demotion, promotion identity, exact drop/perft counts, pawn-rank restriction,
  interposition out of check, halfmove clocks and UCI text) and by the seeded self-play
  invariants for `crazyhouse` from both its start and a promoted position.
- **Tactical suite and loss replay** (`angora tactics`): five known orthodox
  positions (three mates, a knight fork, a pin). A mate needs a mate score, a tactic
  the known move; the suite prints every failure and a real count and exits nonzero if
  any fail (`tests/tactics.rs` checks a shallow run fails loudly and the CLI passes).
  `match --save FILE` writes one line per game (`fen|side|result|moves`), and
  `tactics --replay FILE [--reference CMD [--ref-movetime MS]]` replays each lost game,
  printing every move and the first engine move where the reference disagrees (the point
  of loss); the reference defaults to 100 ms per move. A saved move must be legal, so a
  bad record fails loudly. PGN/SAN is available through `angora pgn` (see M7).
- **Self-play and reference matches** (`angora match`): one game loop over the rules'
  outcome (mate, repetition, the halfmove rule) with a player per side — the engine at the
  match depth (or `--movetime MS` per move), the reference as the same search at a shallower
  depth (the built-in yardstick; the UCI adapter covers a foreign engine), and a random
  mover from a small seeded generator. At a fixed depth a run is deterministic and the same
  seed replays the same game; a timed run varies between runs. A game that reaches the ply
  cap is scored as a draw. The CLI prints per-game results, the score and the elo difference
  (`−400 log10(1/score − 1)`; exact shutouts are clamped to ±800). The 95% interval maps
  Wilson score bounds through the same curve, so a near-shutout interval can extend beyond
  the display clamp and always contains the point. Covered by `tests/matches.rs` (identical
  random replays, deterministic self-play, an engine mate against the reference, the elo
  curve, and a near-shutout interval). On the fixed 8-game set (four openings, both colours) at depth 4, with the reverted
  thresholds: the depth-1 reference is 8–0–0 (score 1.00, elo +800 clamped) and the depth-3
  reference 3–2–3 (score 0.50, elo +0); self-play is 0.50 by symmetry (four distinct games,
  all decisive; an even score prints +0, not -0). The aggressive tuning changed the same table
  to 3–5–0 (+137) and 2–1–5 (−137). At a fixed time the tuned build met the corrected
  pre-tuning thresholds directly (a temporary switch in the same binary, removed afterwards;
  a temporary 12-opening set for the run, both colours, matched by time per move): 21–1–26
  at 100 ms (48 games) and 11–0–13 at 250 ms (24 games), so 32–1–39 over 72 games (score
  0.45, elo about −34, roughly −118 to +46 at 95%). The extra depth (13 vs 10.5
  on the start position at 1.5 s) therefore did not turn into a measurable fixed-time gain,
  and the tuned thresholds were reverted (see M5). The earlier 4-opening run (28–36, −44) was
  dominated by those four games, which is why the set was enlarged. The samples are still
  small and the reference is this same search, not a foreign engine.

Landed:
- **Variant files** (`src/variant_file.rs`): a dependency-free TOML subset defines the
  board, one mirrored piece list, the start FEN, and the pawn/drop/promotion/halfmove
  options. `angora fen`, `perft`, `divide`, `play`, `move`, `pgn` and `uci` accept
  `--variant-file FILE` in place of a built-in name. Tests cover parsing, duplicate symbols,
  unknown keys, bad Betza, missing start FENs, promotion defaults, and the CLI path.
- **File-defined castling** (`[castling.NAME]`): a file names each castle's side and
  king/rook origins and destinations. Start FEN rights accept `KQkq` or Shredder rook-file
  letters; generation, make/unmake, SAN/PGN (including Chess960 king-right/rook-left
  layouts), coordinate printing/parsing, perft and the CLI all use the declared geometry.
  Tests cover the legal moves, attacked and missing-piece rejection, SAN/PGN and CLI
  round-trips, and perft.

No remaining data-only variant-file item.

### M7 — Packaging (in progress)

Landed:

- **UCI adapter** (`src/uci.rs`): `angora uci` speaks UCI on stdin/stdout (`uci`,
  `isready`, `ucinewgame`, `position startpos|fen ... moves ...`, `go movetime|depth|nodes`,
  `quit`), and `angora match --engine CMD` spawns a foreign UCI process (`Player::Uci`).
  Moves are coordinate strings including promotions. `match --nodes N` fixes Angora's
  work per move (and is the foreign default), while `--engine-nodes N` overrides that
  default, so a match can be calibrated by search work rather than wall time. Covered by `tests/uci.rs` (move
  round-trip, promotion/castling, a fake foreign engine receiving `go nodes`, and the
  server accepting a node limit).
- **Elo against Stockfish 19** on eight openings (the four defaults plus King's Indian,
  English, French and Kiwipete), both colours, 16 games per budget at fixed time: 100,
  250 and 500 ms all score 0–0–16 (score 0.00, elo at the −800 clamp); 0–0–48 over 48
  games (score 0.00), a 95% interval of roughly −800 to −450. The engine is far weaker
  than Stockfish at full strength at every fixed time, so
  the internal fixed-time conclusion (the threshold tuning was a wash or worse) is about
  changes far below the level where an external engine would notice them.
- **Calibrated Stockfish ladder**: `--engine-elo` and `--engine-skill` send `setoption`
  to a foreign engine, so a match is not stuck at the −800 clamp. At 100 ms on the
  eight openings, 32 games each: the recorded pooled row was 18–1–13 (0.58, elo +55
  relative to 1320) and 6–2–24 (0.22, −221) against 1600, a rough 1375 baseline.
  Re-run on 2026-12-06 with the same Stockfish 19, eight openings twice and
  100 ms/move: 1320 scored 25–1–6 (0.80, +237), a repeated run 22–2–8 (0.72, +163),
  and 1600 scored 4–2–26 (0.16, −293). The 1600 control is within noise, but the
  fresh 1320 score is higher, not lower, and no search/eval code changed, so the
  recorded 1320 row is stale rather than a strength regression: the current 1320
  floor sits near 1500–1600 on this scale, not 1375. A build-level A/B against an
  isolated checkout with the pre-refactor `play_game` loop (same Stockfish, time
  and openings; the shared opener-repetition fix was applied to both arms so each
  ran 32 games) scored 20–1–11 (0.64, +100) and 23–1–8 (0.73, +177), 43–2–19
  combined (0.69, +137). That is statistically consistent with the current
  47–3–14 and also above the recorded 18–1–13, so the item #2 runner is not the
  cause: the recorded row is stale. The ladder is fixed-time, so the fresh rows
  are samples, not a deterministic score; the old pooled row mixed 8- and 16-game
  samples, and the fresh rows are the comparable 32-game set to quote now. A fixed-node
  repeat (40,000 nodes/move for Angora and 90,000 for Stockfish, matching each side's
  measured 100 ms work) scored 18–2–12 (0.59, +66), reproducing the old 18–1–13 row
  without a clock. Angora's node-limited search is deterministic; Stockfish's `UCI_Elo`
  still chooses weak moves with a clock-seeded PRNG, so this removes time sampling but not
  the opponent's inherent move randomness. Covered by `tests/uci.rs` (an option must reach
  the engine before `isready`, and a node limit must reach `go`).
- **PGN/SAN** (`src/pgn.rs`): `angora pgn <variant> <file> [--out FILE]` replays every
  game against a fresh board and writes canonical PGN. One SAN formatter/parser covers
  disambiguation, captures, promotions, castling, en passant and check/mate suffixes;
  comments, nested variations, move numbers and `SetUp`/`FEN` are read. Illegal or
  ambiguous SAN fails with the position and move named. Covered by `src/pgn.rs` unit
  tests and `tests/pgn.rs`, including a CLI round-trip and an illegal-file rejection.

Later:

- `wasm32-unknown-unknown` build, `--no-default-features`, single-threaded search only.
- Tiny JS worker wrapper; keep the API surface `search(fen, variant, limits)`.

## Known gaps (deliberately not there yet)

- Long-time-control validation is **closed by a powered 500 ms/move sample**: 128 games in
  16 batches of eight, with `--opening-offset` 0, 4, …, 60 so the batches covered 64
  distinct long-set openings. The combined result was **51 wins, 37 draws, 40 losses**,
  score **54.3%**, Elo **+30** (95% **−30..90**), replayed through
  `angora stats 51 37 40`. The interval includes an even score, so the aggressive null/LMR
  settings are not measured as better; all threshold constants stay. The earlier 1 s/move,
  8-game screen (2 wins, 3 draws, 3 losses) was underpowered and is not used for the
  decision. The decision basis remains the local retest: the aggressive settings were
  rejected on nodes, the earlier fixed-time match, the widened 256-game fixed-node match
  (97–58–101, −5 Elo, 95% −43..32), and the 128-game 100 ms/move sample (50–25–53, score
  48.8%, −8 Elo, 95% −68..52). The widen-match harness reports a 95% Elo interval, elapsed
  time and an explicit seed; the default match remains a quick eight-game signal. External
  Stockfish and the patched Predator fork now cover the external-opponent side.
- Standard FEN has no promoted bit. Angora writes an eighth field (`... - d4,e5`) only for
  drop variants that actually contain promoted pieces; non-drop FENs remain byte-identical.
  A foreign tool that does not know the field will ignore or reject the extra field, so it
  cannot round-trip promoted identity (the board itself is otherwise legal).
- Variant files cover pieces, board size, start FEN, pawn/drop/promotion/halfmove options,
  and castling geometry. Each castling origin still needs the royal king and a non-royal
  rook-side piece in the start FEN; a rights flag without matching rules fails at load time
  rather than silently dropping the castle.
- Mobility, king safety and pawn structure are the positional terms; the weights are
  hand-set constants. An SPSA tuner was tried and removed: at fixed depth its best
  training candidate scored 0.69 and at fixed time 0.81, but held-out validation scored
  0.44–0.50 and 0.38, so it never beat the defaults. Pawn structure
  covers doubled, isolated
  and passed pawns only (no blocked, backward or colour-complex terms). SEE's pin handling
  uses the shared attack traversal on its scratch board, so slider, hopper and discovered
  pins are covered; the search's ordering and SEE use a reusable scratch and per-side lists
  (item 5), so the hot path neither allocates a scratch per node nor scans the board for an
  attacker.
- Null move, late move reductions and aspiration windows are on; Predator disables the pass
  through `allows_null_move`, and other built-ins keep it default-on. Their thresholds (null
  and LMR from depth 3, three full-width moves, `3 + depth/6` plies, a 25 cp window) are the
  pre-tuning values (including LMR step 3), retained after the local fixed-depth retest and
  the earlier aggressive tuning was measured: at fixed depth it was 3–5–0 against depth 1 and
  2–1–5 against depth 3 (restored: 8–0–0 and 3–2–3), and at a fixed time it was worse
  (40–3–53 over 96 games on a 12-opening set, score 0.43, elo about −47, roughly −115 to +20
  at 95%). The pass is also disabled in check, in the mate window, at shallow depth, and with
  only pawns/royals left; LMR keeps checking moves and tactics at full width. So the extra
  depth gave no measurable strength,
  and the 80 cp SEE margin is still conventional. The pass is
  limited to zero-window nodes and a fail-high now needs a legal move, so a stalemate
  cannot cut; the tactical suite is small (five known positions, one budget) and does
  not measure elo.
- The default match is deliberately tiny (four openings, eight games; work-limited by fixed
  depth or fixed nodes unless `--movetime` is given), so its elo estimate is coarse: depth 4
  vs depth 1 is a shutout (clamped at ±800) and depth 4 vs depth 3 is 50% within noise. The
  `long` set is the widened path: 128 openings from both colours, 256 distinct games, with a
  95% interval and elapsed time in the summary. The fixed-time rounds above still rest on
  20–48-game samples from a temporary 12-opening set. The external reference is now measured
  (Stockfish 19 at 100/250/500 ms, 16 games per budget on eight openings: 0–0–48, score
  0.00, elo at the −800 clamp, roughly −800 to −450 at 95%), so self-play and the internal
  reference only measure this search against itself. The recorded calibrated ladder
  was pooled at 0.58 against the 1320 limit and 0.22 against 1600 (32-game rows).
  Re-running it gave 1600 within noise (0.16) but 1320 at 0.72–0.80 over two fresh
  32-game samples, so the 1320 row is stale and about 1375 is not the current level;
  self-play is 50% by construction.
- PGN uses standard SAN for ordinary moves. Drops are written as the variant extension
  `Q@e4`; state changes have no standard SAN form. Castling SAN follows the rook side, so
  Chess960 king-right/rook-left layouts still write `O-O-O` correctly.

## Measured on this machine (release build)

Deterministic depth-6 search from the orthodox start position, plus the fixed 1.5 s run:

| | material + PST | + mobility & king safety | + SEE ordering | + hot-path pass | + piece lists | + SEE in quiescence | + interior SEE pruning | + null move | + LMR | + pawn structure | + legality-aware SEE | + aspiration windows |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| depth-6 nodes | 84 921 | 98 739 | 87 741 | 87 741 | 87 741 | 79 740 | 79 008 | 57 382 | 20 060 | 20 256 | 20 276 | 19 624 |
| depth-6 speed | 193 knps | 161 knps | 174 knps | 362–373 knps | 433–438 knps | 395–410 knps | 345–376 knps | 410–500 knps | 380–470 knps | ≈505–540 knps | ≈440–470 knps on a throttled machine | ≈450–496 knps (A/B arms) |
| depth-6 best move | `b1c3` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` | `e2e4` |
| 1.5 s run | depth 7, 506 880 nodes | depth 6, ≈243 000 nodes | depth 6, ≈247 000 nodes | depth 7, ≈707 000–720 000 nodes | depth 7, ≈849 000–859 000 nodes | depth 7, ≈815 000–845 000 nodes | depth 7 in 6 of 8 runs, mean ≈572 000 nodes | depth 8, mean ≈664 000 nodes | depth 9–10, mean ≈545 000 nodes | depth 11, ≈675 000–707 000 nodes | mean depth 10.7 over 6 A/B rounds, ≈535 000 nodes | mean depth 10.5–10.7 over 6 A/B rounds (a wash), ≈540 000 nodes |
| perft(4) orthodox start | 197 281 nodes in 0.09 s (2.2 Mnps) | unchanged | unchanged | 197 281 nodes in 0.087 s (2.26 Mnps) | 197 281 nodes in 0.072 s (2.72 Mnps) | unchanged | counts unchanged | counts unchanged | counts unchanged | unchanged | unchanged | unchanged |
| perft(5) orthodox start | not measured | not measured | not measured | not measured | 4 865 609 nodes in 1.88–1.99 s (2.45–2.59 Mnps) | unchanged | counts unchanged | counts unchanged | counts unchanged | unchanged | counts unchanged | counts unchanged |
| perft(2) start, all variants | orthodox 400, capablanca 784, petit 53, cannons 322, maharaja 264 | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged | unchanged |

After reverting the threshold tuning that build measured 19 624 depth-6 nodes (score
17, `e2e4`), exactly the table's last (aspiration-windows) column; the fixed 1.5 s run
reached depth 10–11 in ≈436 000–643 000 nodes on the runs that verified the revert.

Mobility and king safety cost about 17% nps, so less depth fits in a fixed time; they also make
the depth-6 tree larger by changing the scores. Pawn structure costs about 1% of the depth-6
tree and nothing measurable in a fixed time (the run reaches one more ply in most rounds); it
changes some endgame move choices. SEE ordering pays for itself: the depth-6 tree
shrinks from 98 739 to 87 741 nodes. Aspiration windows shrink the depth-6 tree by 3.2%
and raise the depth-6 node rate by about 10%, while the fixed 1.5 s depth does not move
(two interleaved A/Bs). Four review passes left that tree at exactly 87 741
nodes; their changes were correctness and hygiene (no depth cap, no scratch-board undo, category
ordering key), then hot-path work (in-place legal generation, tactical-only quiescence, lazy check
detection, repetition scan bounded by the halfmove clock), then the per-side piece and royal
lists, and finally the list simplification (shared helpers, board-order pushes in `from_fen`).
Putting SEE on the hot path — ordering qsearch captures by the exchange and pruning clearly
losing captures unless in check — is the fifth pass: it cuts the depth-6 tree from 87 741 to
80 415 nodes (−8.3%) with the same best move, and a three-way interleaved A/B over 8 rounds
makes it the fastest arm at depth 6 (1.607 s total vs 1.674 s for pre-SEE MVV-LVA ordering and
1.638 s for pruning only losses of a pawn or more; fixed 1.5 s means 823 168 vs 837 248 vs
807 040 nodes, a wash). Making the in-check test lazy (only a node with a losing capture pays
for it) and skipping SEE for captures whose victim is worth more than the attacker (they cannot
lose material) keep the per-node work down. Delta pruning then removes tactics whose best
material swing cannot reach alpha: the depth-6 tree falls to 79 740 nodes and the interleaved
A/B over 8 rounds gives 1.583 s vs 1.610 s with a fixed 1.5 s mean of 831 616 vs 824 576
nodes, a wash. Pruning clearly losing captures at interior nodes on a depth-scaled threshold
(80 cp × depth, depth < 7, never the first move, exempt in check) finished the sixth pass:
the depth-6 tree falls from 79 740 to 79 008 nodes (−0.9%) with an unchanged score and best
move, and the fixed 1.5 s run is a wash (both arms reach depth 7 in 6 of 8 interleaved rounds,
means 572 544 vs 583 168 nodes). The keys that ordering already computes carry the exchange
value of a losing capture, so the prune adds no SEE work. Carrying the square lists into SEE
was A/B-tested interleaved in one binary the same way: depth-6 totals 1.010 s scan vs 1.035 s lists, fixed 1.5 s 4.073 M vs 4.072 M nodes,
so the lists do not pay and SEE keeps the scan. Null move and late move reductions are
the seventh pass, measured in a four-arm interleaved A/B over 6 rounds in one binary (env
switches, then removed): the depth-6 tree falls from 79 008 to 57 382 nodes with the null
move alone (−27%), to 36 286 with the reductions alone (−54%) and to 20 060 with both
(−75%), while the fixed 1.5 s run goes from depth 7 to depth 8 (mean ≈664 000 nodes) and
depth 9–10 (mean ≈545 000 nodes). The depth-6 score moves from 10 to 2 and 16 as the tree
changes, the best move stays `e2e4`, and every perft count is unchanged. Both are kept.
Pawn structure is the eighth pass, collected in the same single board pass: the depth-6 tree
is 20 060 → 20 256 nodes with the same `e2e4`, and the fixed 1.5 s run is a wash (depth 10,
mean 886 760 nodes → depth 11 in 5 of 6 interleaved rounds, mean 882 213 nodes). The
depth-6 run dropped from
≈0.48 s to ≈0.24 s (174 → ≈365 knps), then to ≈0.20 s (≈435 knps), ≈0.045 s at the
end (20 060 nodes, ≈445 knps); the fixed 1.5 s run went from depth 6 (≈247 000 nodes) to
depth 7 (≈850 000) and then to depth 9–10, and perft(4) from 0.087 s to 0.072–0.080 s.
The 1.5 s runs stop mid-iteration, so their node counts vary. Numbers are for one development
machine and say nothing about elo against external engines; the match table below is the
strength check.

### In-check quiescence (current build)

Quiescence no longer stand-pats while the side to move is in check. An in-check node
generates every legal evasion, disables the SEE and delta prunes (a losing capture can be
the only way out), and scores a checkmate at the leaf as mate; the static score is used only
at the 80-ply horizon guard. The old path returned the static score without playing an
evasion, which also hid mate-in-one at a depth-1 leaf: the tactical suite goes 1/5 → 5/5 at
depth 1. Pinned by `quiescence_scores_a_leaf_checkmate_as_mate`,
`quiescence_searches_a_quiet_evasion_instead_of_standing_pat`,
`quiescence_searches_an_en_passant_evasion`,
`in_check_evasions_exclude_state_changes_that_do_not_resolve_the_check` and
`finds_mate_in_one_at_a_quiescence_leaf`.

The table above records the progression as it was measured at each pass; the `before` column
here is the build after the Zobrist side-to-move key fix, the immediate pre-change baseline.
On this machine, before → after item 1:

| measurement | before | after |
|---|---|---|
| depth-6 nodes | 35 088 | 34 515 (−1.6%) |
| depth-6 score / best move | 10 / `e2e4` | 10 / `e2e4` |
| depth-6 speed (best of 6 interleaved) | 537 knps | 459 knps |
| 1.5 s run | depth 9, score 6, 474 112–576 512 nodes | depth 9, score 7, 641 024–709 632 nodes |
| orthodox new vs pre-fix, 2 000 nodes, 128 games | — | 62–21–45, score 0.57, +46 |
| orthodox new vs pre-fix, 8 000 nodes, 128 games | — | 59–32–37, score 0.59, +60 |

Predator is unaffected by construction (`checks_apply()` is false, so the new branch is never
entered): its documented 64-game A/B reproduced exactly (+55 at 2 000 and +112 at 8 000), and
the requested 128-game runs measure +33 (70–0–58) at 2 000 and +100 (82–0–46) at 8 000.

The extra check test costs about 15% node rate at a fixed depth, but equal-node strength is
better at both budgets and the tactical suite improves, so the change is kept. The 1.5 s
run stops mid-iteration, so its node count is not a throughput measure.

The build after the leaf-stalemate fix (item 2 below) had the depth-6 tree at 34 515 nodes
(score 10, `e2e4`), the tactical suite at 5/5, and the fixed 1.5 s run at depth 9, score 7,
`d2d4` with 537 600–558 080 nodes at 405–413 knps. Item 3 leaves those results unchanged
within noise.

## Threshold tuning (measured, then reverted)

Three rounds in one binary (env switches, then removed), each sweep interleaved over four
rounds on this machine, the winner fixed before the next sweep; depth-6 nodes are exact per
arm, and the fixed 1.5 s depth is the mean of the rounds. The winning set was reverted after
the fixed-time strength check below:

| knob | arms | depth-6 nodes | 1.5 s mean depth | sweep winner |
|---|---|---|---|---|
| null divisor (`2 + depth/N`) | 4 / 6 / 8 | 21 314 / 19 624 / 19 624 | 11 / 11 / 10 | 6 |
| LMR minimum depth | 2 / 3 / 4 | 18 728 / 19 624 / 31 218 | 11.75 / 10.25 / 10 | 2 |
| LMR step divisor | 2 / 3 / 4 | 18 109 / 19 624 / 19 624 | 10 / 11 / 9 | 3 |
| aspiration width (cp) | 12 / 25 / 50 | 23 660 / 19 624 / 19 835 | 11 / 11 / 10 | 25 |
| LMR full-width prefix (moves) | 1 / 2 / 3 | 14 616 / 16 886 / 18 728 | 14 / 13 / 12 | 1 |
| null minimum depth | 2 / 3 / 4 | 13 089 / 18 728 / 19 023 | 13 / 12 / 11 | 2 |
| aspiration width, re-swept | 12 / 25 / 50 | 24 364 / 18 728 / 18 762 | 14.75 / 12 / 11 | 25 |
| null divisor, re-swept | 4 / 6 / 8 | 14 347 / 14 616 / 14 616 | 14.25 / 14 / 11 | 4 |
| null minimum depth, re-swept | 2 / 3 / 4 | 9 085 / 14 616 / 15 814 | 15.75 / 14 / 11 | 2 |
| aspiration width, re-swept | 12 / 25 / 50 | 15 031 / 14 616 / 14 647 | 13 / 14 / 11.75 | 25 |

Rows after the first four were re-swept with the winners already fixed (LMR min 2 and the
prefix, then the prefix 1). The first aspiration round favored 12 cp (mean 14.75) only before
the prefix was tuned; at the final base 25 cp wins the fixed-time run. The depth-6 score moved
at every step (17 → 5 finally), which these sweeps cannot settle: they measure nodes and
fixed-time depth, not strength against another engine. The LMR step row's winner 3 was
already the existing value, not a change: with it the pre-tuning build measures 19 624. The
revert first set step 2 (18 109) and was corrected back to 3.

Final A/B, six interleaved rounds: 19 624 → 8 387 depth-6 nodes (−57%), score 17 → 5, `e2e4`
both; fixed 1.5 s mean depth 10.5 → 13.0 (13 in 6 of 6 rounds), ≈476 000 → ≈874 000–942 000
nodes. At fixed depth the tuned build was weaker: the match set moved from 8–0–0 against the
depth-1 reference and 3–2–3 against depth 3 to 3–5–0 (+137) and 2–1–5 (−137), while self-play
  stayed 0.50. A direct fixed-time match on a 12-opening set was worse (40–3–53 over
96 games, score 0.43, elo about −47), and it was reverted to the pre-tuning values. The first revert used `LMR_STEP = 2` and measured 18 109 depth-6
nodes, not the 19 624 baseline: the LMR step sweep's "kept 3" was the existing value, so the
pre-tuning build had step 3. With step 3 the reverted build measures 19 624 nodes (score 17,
`e2e4`), matching the pre-tuning column. The corrected old build was re-run at fixed time:
21–1–26 at 100 ms (48 games), 11–0–13 at 250 ms (24 games) and 8–2–14 at 500 ms
(24 games), 40–3–53 over 96 games (score 0.43, elo about −47, roughly −115 to +20 at 95%),
so the conclusion is unchanged; the original 500 ms arm (11–9) used the step-2 hybrid, and
with the corrected old build it is 8–2–14. The earlier 4-opening run (28–36,
−44) was dominated by those four games; the larger set was the better estimate.

## Match results

The default 8-game set: four openings (orthodox start, Italian, QGD, a rook ending), each
with the engine as both white and black; time-free, release build, the same set and seeds every
run:

| opponent | W | D | L | score | elo |
|---|---|---|---|---|---|
| depth-1 reference | 8 | 0 | 0 | 1.00 | +800 |
| depth-3 reference | 3 | 2 | 3 | 0.50 | +0 |
| self-play | 4 | 0 | 4 | 0.50 | +0 |

Self-play's eight games are four distinct games played once per colour (black wins all four), so
they are decisive and the elo is exactly 0 by symmetry. These are the reverted (pre-tuning)
thresholds: the engine wins every game against the depth-1 reference and is even against depth
3. The aggressive tuning changed the same table to 3–5–0 (+137) and 2–1–5 (−137) before it was
reverted: it was faster at a fixed time but weaker at equal fixed depth, and the fixed-time
match below did not show a gain either.

Fixed time, the tuned thresholds against the corrected pre-tuning thresholds (temporary
switch in the same binary, removed afterwards; a temporary 12-opening set for the run, both
colours, the same time per move for both sides; the 250 ms arm covers each opening once and
the 100 ms arm twice). This comparison decided the reversion:

| time per move | games | W | D | L | score | elo |
|---|---|---|---|---|---|---|
| 100 ms | 48 | 21 | 1 | 26 | 0.45 | −36 |
| 250 ms | 24 | 11 | 0 | 13 | 0.46 | −29 |
| 500 ms | 24 | 8 | 2 | 14 | 0.38 | −89 |
| all | 96 | 40 | 3 | 53 | 0.43 | −47 |

At a fixed time the tuned build is worse with the corrected pre-tuning thresholds (score
0.43 over 96 games, elo about −47, a 95% interval of roughly −115 to +20; at 500 ms alone
8–2–14, score 0.38, elo −89), so the extra depth did not pay for the equal-depth
regression. The earlier 92-game table used the step-2 hybrid as its old arm (the pre-tuning
build has LMR step 3) and its 500 ms arm was 11–9; with the corrected old build that arm is
8–2–14, so the row is closed and the tuned build loses there too. The decision stands:
revert to the pre-tuning thresholds.
The set is still small (12 openings, two colours), the games are tactical and often short,
and the internal reference is this same search. Against an external reference (Stockfish
19, eight openings both colours, 16 games per budget, fixed time) the engine is far
weaker: all three budgets (100, 250 and 500 ms) are 0–0–16 (0–0–48 over 48 games, score
0.00, elo at the −800 clamp, roughly −800 to −450 at 95%), so the fixed-time threshold
conclusion stands as an internal one and the external check is now done with a tighter
interval than the earlier 24-game sample. A calibrated ladder (Stockfish 19 limited to
1320 and 1600, 100 ms, 32 games per rung) was recorded near 1375; a fresh re-run kept
1600 within noise (0.16) but scored 0.72–0.80 at 1320, so that recorded 1320 row is
stale and the non-saturated control to move is the 1600 row, not a confirmed 1375 one.

## Review follow-ups

1. **In-check quiescence — done, kept.** Quiescence searches evasions only while in check,
   with no stand-pat, and scores a leaf checkmate as mate (measurements above). It was kept
   because equal-node strength improved at both budgets (+46 at 2 000 and +60 at 8 000 over
   128 games) and the tactical suite went 1/5 → 5/5 at depth 1; the ~15% node-rate cost is
   recorded above.
2. **Leaf stalemate — done, kept (soundness sibling of item 1).** Quiescence used to
   stand-pat at a stalemate leaf: a side not in check with no legal move got the static score
   as if a pass were legal. The tactical generator now reports whether any legal move exists
   while it collects the tactics; a quiet move is tested only when there is no legal tactic,
   so a leaf with no legal move returns 0. The original quiet-move shortcut used
   `see::is_pinned`; item 7 removed that parallel pin model, and every quiet test now uses the
   shared make / test / unmake rule. Pinned by
   `quiescence_scores_a_leaf_stalemate_as_a_draw` (`7k/5K2/6Q1/8/8/8/8/8 b`), which fails on
   the old path with `left: -940, right: 0`; root and move-generation coverage stays in
   `tests/search.rs::handles_stalemate` and `tests/search.rs::stalemate_has_no_legal_move`.
   The depth-6 tree is unchanged (34 515 nodes, score 10, `e2e4`) and the tactical suite stays
   5/5, but the node rate drops to 405–413 knps (459 after item 1; 468–473 immediately
   before) and the 1.5 s run reaches depth 9, score 7, `d2d4` with 537 600–558 080 nodes
   (661 504 immediately before). Equal-node strength is neutral: orthodox new vs pre-fix
   over 128 games is 45–43–40 (W/L/D), +5 at 2 000 and 39–40–49 (W/L/D), −3 at 8 000, inside the ±61 band,
   and Predator's documented rows reproduce exactly (+55/+112 at 64 games, +33/+100 at 128).
   Kept: no strength regression and a sound draw instead of a pass.
3. **Per-node allocations in search — done, kept.** `negamax` and both quiescence paths now
   take per-ply `Vec<Move>` and `Vec<(OrderKey, Move)>` buffers and return them on every
   exit, so no searched node allocates after the first descent. The quiescence key now uses
   `OrderKey`, so one ordered-buffer type serves all three paths. Pinned by
   `tests/search.rs::depth_six_search_tree_is_unchanged`: 34 515 nodes at the time (now
   34 443 after item 7), score 10, `e2e4`, exactly the CLI benchmark. The node rate is neutral within noise in interleaved runs
   (depth 6: 400–412 before, 398–418 after; fixed 1.5 s: 568 320–577 536 before, 569 344–
   578 560 after, all depth 9, score 7, `d2d4`), so this is a structural cleanup rather than
   a measured speed win. Kept because the tree is unchanged and the per-node allocator
   traffic is gone.
4. **Parallel match games — done, kept.** `matches::play_games_parallel` runs games on
   scoped `std::thread` workers (no new dependency) and returns results in input order;
   `--threads N` selects the count (default: all cores, capped at 8). Each game builds its
   own players, position, history and RNG, and the search's transposition-table cache is
   thread-local, so no searcher, table or generator is shared. `--opening-offset N` starts a
   match at a later distinct opening, so a long sample can be split into batches without
   repeating the first openings. Pinned by
   `tests/matches.rs::fixed_matches_are_identical_across_thread_counts` and
   `opening_offset_starts_a_batch_after_the_requested_opening`: the exact CLI stdout for a
   fixed self-play match and a fixed-seed random match is identical at 1, 2 and 4 threads
   and matches the pre-parallel baseline. On this 2-core machine the 20-game, 5,000-node
   self-play baseline took 18.558 s serial and 10.006 s at 2 threads (1.85×), with
   byte-identical game results and aggregate score. Kept.
5. **SEE cost — done, kept.** `SeeScratch` owns a reusable square array and per-side
   board-ordered piece lists; the search reuses one scratch across all SEE calls, while
   public `see` creates one for a one-off caller. Attacker selection visits only the side's
   pieces and keeps the old board-order tie-break, so before the pin-aware change in item 7
   SEE values were unchanged: a 3,334-line dump over 98 capture-bearing positions and every
   legal move is byte-identical. Interleaved
   A/B on this 2-core machine: 707 → 599 ns per SEE call (1.18×); fixed-depth searches
   (Kiwipete 53,060 nodes, position 4 42,289, start 34,515) 1.2–1.7% faster with identical
   nodes and best moves; the fixed 1.5 s search reaches 556,032 → 583,680 nodes (about +3–5%).
   Kept.
6. **Small cleanups — done.** `DrawReason::Material` was removed as unused;
   `PredatorRules::new` now delegates to `terminal` instead of repeating it; and a malformed
   UCI `position` now prints `info string position error: ...`, keeps the previous position
   and continues serving instead of exiting. Added
   `tests/uci.rs::the_server_reports_a_bad_position_and_keeps_serving`. Fixed-depth search is
   unchanged (Kiwipete 53,060 nodes, position 4 42,289, start 34,515, with the same scores and
   best moves), and the full suite passes 107/107 in debug and release with a warning-free
   release build. Those six review follow-ups are complete; the broader M5 strength section
   remains in progress.
7. **Pin-aware SEE — done, kept.** The old `see::is_pinned` walked only eight straight lines
   with one reciprocal-slider direction check, so hopper/discovered pins and a slider outside
   those eight directions could be scored as free recaptures. `SeeScratch` now tests a
   candidate recapture by making it on the scratch board and asking
   `movegen::royal_attacked_on`, which is built on the same `atom_attacks` traversal as
   `is_attacked`; there is no second pin model. The search passes `checks_apply`, so variants
   without check rules do not filter on pins. The public `see` keeps its signature and
   assumes checks. `tests/see.rs` adds white and black discovered-hopper pins that the old
   detector scored +120 instead of +20. Search results: the depth-6 start tree changes
   deliberately from 34,515 to 34,443 nodes with the same score (10) and move (`e2e4`);
   no perft expectation changed. Kept.
8. **Null/LMR retest and guards — done, constants kept.** The new fixed-depth suite in
   `angora bench` makes the comparison repeatable: start depth 6, pawn ending depth 8,
   Kiwipete depth 5, position 4 depth 5 and knight-fork depth 6. The aggressive alternatives
   were measured (see the threshold section above); the start node count falls sharply but
   Kiwipete grows 51,392 → 71,705 with the aggressive null settings, and the prior fixed-time
   match remained −47 Elo. The widened fixed-node match (128 openings, 256 games) then scored
   the aggressive build 97–58–101, score 0.49, Elo −5 (95% −43..32), so it is not outside the
   error bar and `NULL_MOVE_MIN_DEPTH = 3`, `NULL_MOVE_DIV = 6`, `LMR_MIN_DEPTH = 3`,
   `LMR_FULL_MOVES = 3` and `LMR_STEP = 3` stand. The review did find two
   guard bugs: checking quiet moves were reduced, and the null material guard counted kings,
   so king-and-pawn endings passed. Both are fixed and tested; the depth-6 tree was 34,681
   nodes with the same score (10) and move (`e2e4`), and the fixed self-play baseline has
   been re-baselined. (The single en-passant rule later took the tree to 33,405 nodes, same
   score and move.) Kept.
