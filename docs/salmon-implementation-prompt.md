# Prompt: make salmon's `greedyqueen` variant implement the Predator rules exactly

Copy everything below the line into an agent working in the `salmon` fork. It is written to
be self-contained: the reference perft counts come from Angora's shipped Predator rules, so
the receiving agent needs no second checkout to check its work.

---

# Task: make salmon's `greedyqueen` variant implement the Predator rules exactly

## Context

This fork's `greedyqueen` variant is meant to be the Predator variant from the Angora
engine (Rust, variant-blind search). Its rules were settled and validated against Angora
over 512 Predator games with zero illegal moves, but salmon's configuration currently
only expresses *part* of them. Your job is to close that gap inside the engine, generically,
and to prove it with tests.

A minimal reference implementation of exactly these semantics exists as a patch against
salmon at `e2165d5e`: `docs/salmon-greedyqueen.patch` in the Angora repository (touches
`src/parser.cpp`, `src/position.cpp`, `src/variant.h`, `src/variants.ini`; +48/−14). Treat
the semantics below as the specification and that patch as a cross-check. If your tree has
moved, port the semantics, do not force the patch to apply. The authoritative rule reading
in Angora is `src/predator.rs` plus `tests/predator.rs` and `docs/predator-plan.md`.

## Rules to implement

Predator is orthodox board and army plus these rule changes. Each one must be a generic
variant attribute with neutral defaults, not a check on the variant name.

1. **`kingImmune` (bool, default false)**
   - A king can never be captured: any move that captures a king is illegal.
   - Check does not exist: no `checkersBB`, `in_check()` is always false, so there is no
     mate, no stalemate-by-check and no evasion requirement.
   - King safety is not part of legality: a king may move to an attacked square, and may
     even step next to the enemy king.
   - Castling's attacked-square restrictions become vacuous; do not change castling
     geometry.
   - `pos_is_ok()` and any `checkersBB == givesCheck` assertion must tolerate this.

2. **`queenNoCaptureTypes` (PieceSet, default empty)** — with `r`: a queen may never
   capture a rook. Handle the captured square generally (en passant included) so other
   piece sets work. Such a capture is *not* an available capture for rule 3.

3. **`exclusiveCapturePieceTypes` (PieceSet, default empty)** — with `q`: while a listed
   piece has at least one legal capture, only listed pieces may move, and only by
   capturing. Details that the validation depends on:
   - Legality of the *candidate* capture is filtered by every other rule first, so with
     `queenNoCaptureTypes = r` a rook on a queen line does not force the queen.
   - If several legal captures exist, the queen may choose any of them.
   - The lock outranks king safety and applies even when the capture loses the queen to an
     immediate recapture (in Predator that recapture wins the game).
   - Drops never satisfy the lock.
   - **Recursion trap:** deciding whether "the queen has a legal capture" must not re-enter
     the lock test, or every queen capture becomes illegal because it is itself a queen
     capture. Use the existing pseudo-legal `has_capture(...)` scan (filtered by rule 2)
     for the lock, and make sure the lock check runs *before* any king-immunity or
     king-safety early return in `legal()`, otherwise `kingImmune` short-circuits it.

4. **`kingOnlyCaptureTypes = q`** (existing) — only a king may capture the queen. Keep.

5. **`promotionPieceTypes = rbn`** (existing) — pawns underpromote only. Keep.

6. **Win conditions** (already in the variant): the king capturing the queen wins
   immediately; a side with no pawns, bishops or knights loses. Keep them working — the
   queen-capture win must still fire through the king-only capture path.

## Acceptance tests

Add a test file that asserts these exactly, and keep it failing if any rule is removed.

**Move sets** (`find_move` = is this move legal in this position):

| FEN | expectation |
|---|---|
| `4k3/7p/8/8/8/8/4r3/1P2K3 w - - 0 1` | white king is attacked, but not in check and not mated |
| `4k3/7p/8/8/8/8/3r4/1P2K3 w - - 0 1` | `Ke1d1` legal (steps into the rook's attack) |
| `4k3/7p/8/8/8/8/4R3/1P2K3 w - - 0 1` | `Re2xe8` illegal (kings are never capturable) |
| `3qk3/7p/8/8/8/8/P7/3RK3 w - - 0 1` | `Rd1xd8` illegal (only a king takes the queen) |
| `4k3/7p/8/8/8/8/4q3/1P2K3 w - - 0 1` | `Ke1xe2` legal, and White wins by queen capture |
| `4k3/7p/8/3p4/8/8/P7/3QK3 w - - 0 1` | `Qd1xd5` legal; `Qd1d2`, `a2a3`, `Ke1e2` illegal |
| `4k3/7p/8/3r4/8/8/P7/3QK3 w - - 0 1` | `Qd1xd5` illegal; `Qd1d2` and `a2a3` legal (a rook forces nothing) |
| `4k3/7p/8/3p3r/8/8/P7/3QK3 w - - 0 1` | `Qd1xd5` legal; `Qd1xh5` illegal; `Qd1d2` illegal |
| `4k3/7p/8/3p3p/8/8/P7/3QK3 w - - 0 1` | both `Qd1xd5` and `Qd1xh5` legal; quiet queen move and every other piece illegal |
| `4k3/3p3p/8/8/8/8/P7/3QK3 w - - 0 1` | `Qd1xd7` mandatory although `Ke8xd7` recaptures and wins; after `Qxd7 Kxd7` Black wins by queen capture |
| `4k3/P6p/8/8/8/8/8/4K3 w - - 0 1` | legal promotions are exactly `r`, `b`, `n` |

**Perft.** These are the reference counts from Angora's shipped Predator rules, generated
with `angora perft predator <depth> "<fen>"` on a release build of the tree that also
contains `docs/salmon-greedyqueen.patch`. Match them exactly at depths 1–3; a difference
means a rule was read differently, not that Angora is wrong.

| # | FEN | d1 | d2 | d3 |
|---|---|---|---|---|
| 1 | `rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1` (start) | 20 | 400 | 8844 |
| 2 | `4k3/7p/8/8/8/8/4r3/1P2K3 w - - 0 1` | 6 | 98 | 727 |
| 3 | `4k3/7p/8/8/8/8/3r4/1P2K3 w - - 0 1` | 6 | 103 | 766 |
| 4 | `4k3/7p/8/8/8/8/4R3/1P2K3 w - - 0 1` | 17 | 119 | 2187 |
| 5 | `3qk3/7p/8/8/8/8/P7/3RK3 w - - 0 1` | 15 | 311 | 5419 |
| 6 | `4k3/7p/8/8/8/8/4q3/1P2K3 w - - 0 1` | 6 | 115 | 860 |
| 7 | `4k3/7p/8/3p4/8/8/P7/3QK3 w - - 0 1` | 1 | 7 | 194 |
| 8 | `4k3/7p/8/3r4/8/8/P7/3QK3 w - - 0 1` | 19 | 381 | 7473 |
| 9 | `4k3/7p/8/3p3r/8/8/P7/3QK3 w - - 0 1` | 1 | 14 | 441 |
| 10 | `4k3/7p/8/3p3p/8/8/P7/3QK3 w - - 0 1` | 2 | 14 | 52 |
| 11 | `4k3/3p3p/8/8/8/8/P7/3QK3 w - - 0 1` | 1 | 7 | 120 |
| 12 | `4k3/P6p/8/8/8/8/8/4K3 w - - 0 1` | 8 | 56 | 593 |

Two rows are worth understanding rather than just matching, because they are where a
plausible implementation goes wrong:

- Row 1 is **8844, not the orthodox 8902**. The 58-node gap is rule 3 working: in the two
  branches `1.e3` and `1.e4`, the reply `...h5` leaves the white queen with a capture on
  `h5`, so Black's `h7h5` node has exactly one legal White move (`Qd1xh5`) instead of 30.
  If your start count comes out at 8902, the exclusive lock is not being applied.
- Row 12 is 8, not 11: the underpromotion restriction removes the queen promotion from the
  three pawn moves, and the five king moves make up the rest.

**No regressions.** Every existing variant must be byte-identical in behaviour with the new
attributes at their defaults (`kingImmune = false`, both piece sets empty). Run the full
existing test suite and the standard perft positions before and after; if any existing
result changes, the defaults are wrong.

**No illegal move.** If Angora is available, play a 256-game Predator match with Angora as
arbiter and salmon as `--engine`, at a fixed 2,000-node cap and separately at 100 ms/move,
and confirm Angora never rejects a salmon move. Report both tallies. Angora's harness
applies one limit per game, so these are two runs, not one dual-cap run.

## Constraints

- Attributes only: no `if (variant == "greedyqueen")` in the engine, no new variant-shaped
  code path. A third-party `.ini` must be able to express the same rules.
- Document each new attribute in `variants.ini`'s attribute comment block in the existing
  style, with its default.
- Do not change search, evaluation, or the existing win conditions beyond what these rules
  require. In particular do not port Angora's Predator terminal scoring — that is an
  Angora-side evaluator choice, not a rule.
- Leave the work as a commit on a branch; do not push, merge or open a PR unless asked.

## Report back

- The diff summary and each attribute added, with its default.
- Which acceptance rows pass, and the perft table above filled in with salmon's own counts
  next to the reference ones; say plainly which checks you could not run.
- Any place where salmon's existing structure made one of the six rules awkward, and what
  you did instead.
