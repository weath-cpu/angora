# Predator & Custom-Variant Strength Plan

This is the working plan for **Predator**, the first serious stress test of Angora's
custom-variant support, plus the second stress test, **Remorse**, and the measurement that
decided which Predator evaluation terms ship. It replaces the earlier artifact of the same
name.

## Status

- Predator rules, terminal scoring, the baseline/terminal A/B and the 128-opening set are
  landed. Under the strict 95% rule (below) every optional Predator leaf term was cut, so the
  shipped Predator evaluator is **terminal scoring plus the ordinary evaluator**.
- Remorse is implemented as the second custom variant on general hooks: `Piece.state`, a
  `Variant::capture_state`, the `Move::state_change` move kind and `GameRules::extra_moves`.
  `search.rs` still knows no variant by name, and nothing in `board.rs`, `movegen.rs` or
  `variant.rs` mentions Remorse, guilt or bishops.

## Goal

Use Predator as the first serious stress test for Angora's custom-variant support, not just as
a rules demo. The plan has two tracks:

1. Make the rules expressible without special cases leaking into move generation or search.
2. Give the engine enough variant-aware terminal awareness to play those rules well, then
   measure that strength rather than assuming it.

The architecture is a good starting point: `GameRules` already gates moves, supplies
promotions, decides outcomes, adds rule-specific moves, and can disable the null move. The
search is variant-blind. Predator and Remorse preserve that separation.

## Predator rules, as shipped

The request contained four rules:

1. The king cannot be checked, checkmated, or captured.
2. The queen cannot be captured by any piece except the opposing king.
3. The queen must capture a piece if it can; while it has a legal capture, no other piece may
   move. A queen may never capture a rook. If several legal captures exist, the queen may
   choose between them.
4. A side wins when the opposing side has no knights, pawns, or bishops left. A side also wins
   if its king captures the opposing queen.

Pawns may only underpromote: rook, bishop or knight, never queen.

The interpretation that shipped:

- **King immunity** means royal safety is not part of move legality. A king may stand on an
  attacked square and may move to one. It cannot be captured. Checks do not exist as a
  terminal condition. The search does not use check-based pruning as though checks were
  forcing in this variant.
- **Queen protection** is a move-legality rule: a non-king move whose destination contains the
  opposing queen is illegal. A king capture of the queen is legal and immediately wins for
  the capturing side.
- **Forced queen capture** means: if the side to move's queen has at least one legal capture,
  every non-capturing move is illegal, including moves by the king and every other piece.
  Only the queen may move, and only by choosing one of its legal captures. A capture that
  lets the opposing king recapture the queen is still mandatory. A queen capture of a rook
  is never legal, so a rook is not counted as an available capture and a lone rook does not
  force the queen. If several non-rook captures exist, the queen may choose between them
  and every one of those captures remains legal.
- **Underpromotion** is a promotion rule, not an evaluator preference: Predator's pawns
  generate rook, bishop and knight promotions only, and a move that promotes to queen is
  rejected at generation and parsing time.
- **Extinction win** checks only the three named kinds (knight, pawn, bishop). Rooks, queens
  and kings do not count toward the loss condition.
- **Priority:** king-captures-queen and named-piece extinction are terminal and are checked
  before ordinary repetition/halfmove outcomes.
- **Both sides** use exactly the same rules; there is no side-specific asymmetry.

## Hooks the work needed

- `GameRules::checks_apply()` — the single royal-immunity switch. `true` preserves every other
  variant; Predator returns `false`. Used by legality filtering, check tests, check-dependent
  pruning and outcome generation. No "king is a special object" branch elsewhere.
- Last-move context — no new trait method: `PredatorRules` reads `Position::last_moved()`
  and `Position::last_captured()` from the undo record, so "the king just captured the queen"
  is recognized instead of being inferred from a board that no longer holds the queen. A
  position loaded from a FEN has no undo record and falls back to the extinction check, which
  is right: a queen taken before the position is not a win in it.
- Terminal awareness in search — the terminal result becomes a mate-like score with ply
  adjustment, so winning now beats winning later.
- `GameRules::allows_null_move()` — Predator returns `false`; forced queen captures make a
  pass misleading.
- `GameRules::extra_moves()` (added for Remorse) — moves the piece atoms cannot express.

## The 95% decision rule, as settled

Each comparison is measured at every node budget on its own and never averaged. A term is
kept **only if it clears at every budget**: margin non-negative, above twice the standard
error (about ±86 Elo over 64 distinct games, ±61 over 128, ±43 over 256), and with the paired
opening sign test leaning its way. A budget that is merely inside the band is not a pass.

This is the strict reading. Earlier, a term could survive on the one budget that cleared
while the other only had to be non-negative; that let it hide behind its deeper budget when
the shallower one showed no measurable gain. The strict rule removes the allowance: a term
must be measurable everywhere it is claimed to help.

Measurement uses the fixed-node match harness with the 128-opening, non-transposing long set
(`--openings long`); `--games 256` is all 128 openings with both colours. The header prints
the distinct openings and distinct games actually played.

## Measured results

Queen-safety against terminal-only, 256 distinct games:

| nodes | result | margin | paired signs | ±43 band | strict verdict |
|---|---|---|---|---|---|
| 2,000 | 137–0–119 | +24 | 23–14 | inside | fails |
| 8,000 | 153–0–103 | +69 | 40–15 | clears | passes |

64-game matrix (as printed by the harness, both colours):

| evaluator | vs baseline 2k | vs baseline 8k | vs terminal 2k | vs terminal 8k |
|---|---|---|---|---|
| queen-safety (cut) | 42–0–22 (+112) | 47–0–17 (+177) | 37–0–27 (+55) | 37–0–27 (+55) |
| terminal-only (shipped) | 37–0–27 (+55) | 42–0–22 (+112) | 32–0–32 (+0) | 32–0–32 (+0) |
| forced-only (cut) | 37–0–27 (+55) | 38–0–26 (+66) | 32–0–32 (+0) | 33–0–31 (+11) |
| two-term (cut) | 49–0–15 (+206) | 48–0–16 (+191) | 44–0–20 (+137) | 39–0–25 (+77) |

Paired opening signs at 64 games: queen-safety over terminal 9–4 at 2,000 and 10–5 at 8,000;
terminal over baseline 5–0 and 11–1.

## Verdicts and what the cut cost

- **Queen-safety — cut.** At 2,000 nodes it is +24 over 256 games, inside the ±43 band, so the
  strict rule fails it even though 8,000 nodes clears at +69. The cost is a real, measured
  give-up at deeper search: the shipped evaluator loses the +69 margin at 8,000 nodes with
  signs 40–15, and its 64-game margin over terminal-only (+55 at both budgets) disappears by
  construction. Against the baseline evaluator the shipped default moves from +112/+177 to
  +55/+112 (2,000/8,000). The term, its mode, its constant and its CLI option are removed;
  terminal scoring is unchanged.
- **Forced-capture — cut.** Standalone 0/+11 (64 games); its interaction margin was −16 over
  128 games at 8,000 (signs 13 better–16 worse), and a negative margin vetoes it at any budget.
- **Named material — cut.** 14–0–18 at 2,000 (negative) and 16–0–16 at 8,000.
- **Terminal scoring — kept, and not subject to the rule.** This is win recognition, not a
  tunable leaf weight: a queen capture or the last named piece must score as a win before the
  ply cap. It needs no A/B to justify.

The cut evaluators remain available to tests and the harness as records
(`PredatorRules::baseline`), but the queen/forced/named scoring code is gone, so those rows
are historical measurements rather than reproducible commands.

## Remorse (second custom-variant stress test)

The request: every capture leaves the capturing piece guilt-ridden; it cannot capture (checks
still count) until a bishop absolves it, which costs one turn while the rest of the army may
still move. A bishop that captures must spend its next turn absolving itself.

Rules as implemented:

- A capture sets the capturing piece's rule state to guilty. The guilty piece may still move
  quietly and still attacks the king normally; any capture it would make is illegal.
- A guilt-free bishop absolves **one adjacent guilty friendly piece** by spending its move in
  place. The bishop does not move, and it is the whole of that side's move for the turn.
- A guilty bishop may not move at all. Its only move is to absolve itself in place, spending
  the turn like any other bless.
- Guilt is per piece, not per kind, and is cleared only by absolution. A piece that captures
  again becomes guilty again.
- The rest of the army is never frozen: only the blessing bishop uses the turn.

Rule-focused tests now cover the shipped reading: `tests/predator.rs` has a queen that
cannot take a rook (and is not forced by one), two pawn captures where either is legal, and
a pawn that generates only rook/bishop/knight promotions. The same tests fail if any of
these restrictions is removed.

Implementation shape, all of it general:

- `Piece.state` is one rule-defined byte per piece (`STATE_CLEAN` = 0). Its Zobrist key is
  derived from (square, state) rather than from a table, so any state value a variant picks is
  hashed distinctly. FEN does not encode state; replay rebuilds it because captures are
  replayed.
- Match records name their variant in a `# variant` comment, so a saved Remorse or Predator
  game replays under its own rules; a record without one (an older file) replays as orthodox.
- `Variant::capture_state: Option<u8>` tells `Position::make` which state a capturing piece
  takes. The board stores and hashes the byte and never interprets it.
- `Move::state_change(from, to, new_state)` (`MOVE_STATE`) is a generic move kind: the acting
  piece stays on `from`, the piece on `to` takes the new state, `make`/`unmake` restore the
  exact hash, and any state value is allowed. `RemorseRules` uses `from == to` for
  self-absolution.
- `GameRules::extra_moves` is where a rule layer generates those moves. `RemorseRules` is a
  `GameRules` wrapper around orthodox that decides adjacency, guilt and the guilty-bishop
  movement ban in `move_allowed`/`extra_moves`.
- `movegen::is_tactical` treats every state change as quiet, so quiescence does not mistake a
  friendly target for a capture.

`GUILTY` and all of the above semantics live in `src/remorse.rs`; another variant can use the
same pieces with a different state value, a different capture state, or no capture marking at
all.

A captured king is impossible here; the variant is otherwise orthodox, so castling, en passant
and promotion all apply. Guilt applies to every piece, including the king and a promoted pawn.

## Where the plan stands

- **Phase A — rules and invariant tests.** Landed for Predator; landed for Remorse
  (`tests/remorse.rs` covers capture guilt, quiet-move freedom, blocked recaptures, bless
  range, bishop self-absolution, checks from guilty pieces and make/unmake round trips).
- **Phase B — search correctness.** Landed: terminal scores, outcome context, royal immunity,
  null-move switch, and bless moves generated and filtered like any other move.
- **Phase C — evaluation and strength.** Terminal scoring kept; every leaf term cut by the
  strict rule. No further Predator tuning is planned without a term that clears both budgets.
- **Phase D — custom-variant hardening.** Two variants with different rule shapes now exercise
  the hooks (an immunity/legality variant and a state-carrying variant). Both run through the
  CLI, UCI, save/replay, matches and perft.

## External fork

The supplied `salmon` fork at `e2165d5e` now has a matching `greedyqueen`:
`docs/salmon-greedyqueen.patch` adds `kingImmune` (kings cannot be captured and check/king
safety is not part of legality), `queenNoCaptureTypes` (queen cannot capture a rook), and
`exclusiveCapturePieceTypes` (while the queen has a legal capture, only the queen may
move), then sets `greedyqueen` to those rules with `promotionPieceTypes = rbn`. Apply it
from the fork root with `patch -p1 < docs/salmon-greedyqueen.patch`. Its perft matches
Angora on the start position, queen-vs-rook, multiple queen captures, the mandatory queen
capture that allows a king recapture, underpromotion and a king under attack. Two
256-game Predator result sets completed with no illegal foreign move: **246–0–10**, score 96.1%, Elo +556 (95% 448..664) with an identical
2,000-node cap; and **254–1–1**, score 99.4%, Elo +892 (95% 637..1147) with an identical
100 ms/move clock. The figures are replayed through the harness stats path with
`angora stats 246 0 10` and `angora stats 254 1 1`; the clock figures come from the
test fixture's recorded 254–1–1 result, not from a fresh timing run. The harness applies one limit
per game, so these are two paired controls rather than a single dual-cap game: the node
sample matches search work, while the clock sample matches thinking time.

An agent working from the fork alone can start from `docs/salmon-implementation-prompt.md`,
which restates the six rules with the edge cases that bite (the queen-capture lock and its
recursion trap, `kingImmune` ordering), the acceptance move set per FEN, and Angora's
reference predator perft for the start position and every rule position at depths 1–3 —
including why the start count is 8844 rather than orthodox 8902.

## Acceptance criteria

- Predator and Remorse are playable from the CLI and through UCI without `search.rs` knowing
  either variant by name.
- Every Predator and Remorse rule has a focused test that fails if the rule is removed.
- Fixed-node self-play is byte-identical across repeats.
- A/B evidence shows the shipped Predator evaluator does not regress the tactical suite.
- Existing orthodox perft, tactics, matches and UCI tests remain green.
- No format drift: game records keep `fen|side|result|moves` and old records still load.

## Deliberately not in this plan

- A general scripting language for arbitrary rules.
- A new search just for a variant.
- Re-tuning the existing orthodox evaluation.
- Treating a single noisy Stockfish sample as a strength baseline.
- Keeping a term that clears on only one of its budgets, or reopening the strict rule after
  the run.
