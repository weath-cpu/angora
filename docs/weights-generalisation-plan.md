# General weights for custom pieces and variants

Status: **landed.** The fixed tables keep the ten `[eval]` keys and eight `[play]` keys; this
change adds the three file-only weight surfaces below. Style presets and a measurement grid
were in an earlier draft and are **not** part of this change (see "Deliberately not built").

## What was built

1. **`[eval.pieces] NAME = DELTA`** — adds a per-piece delta to that piece's material value
   while the evaluator sums the board, on both sides. A custom compound can be tuned without
   editing the variant file.
2. **`[play.pieces] NAME = BONUS`** — adds a bonus when that piece makes the root move: a
   positive value favours the piece, a negative value keeps it home. A capture by the piece
   still earns `capture`; the two terms add.
3. **`[play] trade = N`** — a bonus on a capture whose static exchange value (SEE) is
   non-negative: positive seeks even trades, negative avoids them. `sacrifice` keeps its
   separate negative-SEE meaning, so one capture never earns both.

Both kinds of piece row work in a variant file and in a weight file. The keys are file-only:
the UCI handshake keeps its fixed `Eval <key>` / `Play <key>` table.

## Design rules

1. **Names come from the variant, not from a list in code.** A key names a piece exactly as
   its `[pieces.NAME]` section does (case-insensitive). A custom piece is usable the moment
   the variant declares it; no `match` arm or hard-coded table is added.
2. **No silent ignores.** A per-piece key whose name the variant does not have is an error
   that names the variant and the section. A variant file also names the line.
3. **Defaults stay inert.** Every new key defaults to 0. `play_bonus` returns before any extra
   work when the fixed table is at its default and both play tables are empty; the evaluator
   checks once per side whether its delta table is empty and skips the per-piece lookup when it
   is. The pinned scores cannot move.
4. **Weights never touch legality or the hash.** They stay evaluation and root-choice data.
   No move generation, perft, FEN, PGN or replay format changes.

## Schema

| Section / key | Effect | Range |
| --- | --- | --- |
| `[eval.pieces] NAME` | Per-piece material delta, both sides | `-500..=500` |
| `[play.pieces] NAME` | Bonus when the named piece makes the root move; adds to `capture` | `-500..=500` |
| `[play] trade` | Bonus on a capture with SEE >= 0; `sacrifice` keeps SEE < 0 | `-500..=500` |

## Semantics

- **Matching.** Case-insensitive against `PieceSpec::name` for the variant in use. Both sides
  share a name, so one row covers White and Black.
- **One resolver.** `Variant::resolve_piece_rows` is the only code that turns `(name, value)`
  rows into a per-side, per-kind table. It returns `UnknownPiece { row, name }` for a name the
  variant lacks; each caller adds its own context. `weights.rs` names the section and variant;
  `variant_file.rs` names the line, the section and the variant.
- **Resolution timing.** A variant file resolves its rows during `variant_file::parse`, so a
  typo is a load error. A weight file cannot resolve names until it is applied: `WeightSet::apply`
  reports `unknown piece "griffin" in [play.pieces] for variant "orthodox"` (no line, because a
  merged set does not keep each file's line).
- **Duplicates.** One entry per piece per section. A variant file rejects a repeated name in
  any case with the line; a weight file rejects the same with `duplicate key`.
- **Ranges.** Variant-file rows and weight-file rows are both checked against `-500..=500`
  before the resolver runs, so `WeightSet` errors stay exactly as they were.
- **Arithmetic.** The evaluator adds the delta in `eval::analyze`'s material walk, so
  `evaluate` changes by exactly the delta on the board. `play_bonus` adds the move bonus after
  the existing arms and splits captures at the SEE sign for `trade`/`sacrifice`.
- **Order and precedence.** `WeightSet` stores rows in file order; `merge` appends, and
  `apply` resolves in that order, so a later file wins where rows repeat. A weight set
  **overlays** the variant's own rows: a section the set does not name keeps the variant's
  table, and a section it names keeps every row the set does not mention. `angora weights`
  starts from the variant's own rows and upserts the CLI rows through the same
  case-insensitive helper, `variant::push_named`.
- **Fast path.** `play_bonus` checks `PlayWeights::default()` plus both empty vectors once and
  returns 0. `eval::analyze` computes `has_delta` once per side; an empty table means no
  per-piece lookup, so a built-in pays only that check. A non-empty table is a bounds-checked
  read of the side's vector.

## Surfaces

- **Files.** Variant files accept `[eval.pieces]` and `[play.pieces]`; weight files accept those
  plus `[eval]` and `[play]`. Any other section is an error that lists the four.
- **CLI.** `--weights FILE` merges through `take_weights`. `angora weights` validates the piece
  rows against the selected variant before printing, then prints `[eval]`, `[eval.pieces]`,
  `[play]` and `[play.pieces]` through `weights::to_toml_with_pieces`; the output reloads.
- **UCI.** The handshake lists the fixed keys and no piece-named option; a test pins that. A
  per-piece row is therefore file-only, because the handshake is fixed before a variant is
  known.
- **Match.** `--weights` tunes the built-in rules, so both colours of a built-in match play
  the weighted game. A foreign engine cannot receive a piece-named key, so `angora match
  --engine ... --weights FILE` rejects a set that carries per-piece rows, naming the rows,
  instead of running a half-tuned match. The rejection hint points at a built-in opponent. A
  built-in match reports the row counts it applied to both sides.

## Tests

| Test | What it pins |
| --- | --- |
| `tests/weights_files.rs::per_piece_rows_resolve_by_name_and_round_trip` | parse, apply by name, print through `to_toml_with_pieces`, reload equal |
| `tests/weights_files.rs::an_unknown_piece_weight_names_the_variant_and_the_section` | missing name fails and names the piece, section and variant |
| `tests/weights_files.rs::a_piece_weight_must_be_in_range_and_named_once` | out-of-range and case-insensitive duplicate rows fail with the line |
| `tests/weights_files.rs::merging_piece_rows_keeps_the_later_value` | later file wins; a row only the base names survives |
| `tests/weights_files.rs::a_weight_set_patches_a_variant_files_piece_rows` | an eval-only set keeps the variant file's play row; a play set overrides one row and keeps the other table |
| `tests/weights_files.rs::the_cli_rejects_a_piece_row_the_variant_lacks` | `angora weights` cannot print a table the variant will refuse |
| `tests/weights_files.rs::match_rejects_per_piece_weights_with_a_foreign_engine` | no silent half-tune; the error names the row |
| `tests/play_weights.rs::a_favourite_piece_weight_moves_the_root_choice` | a positive row moves the piece, `-500` avoids it |
| `tests/play_weights.rs::a_file_without_piece_rows_keeps_the_default_search` | no row leaves empty tables and the same best move, score, depth, nodes and PV as explicit defaults |
| `tests/play_weights.rs::variant_file_piece_rows_validate_like_play_keys` | out-of-range, duplicate and unknown piece rows fail at load with the line |
| `tests/play_weights.rs::a_piece_bonus_is_added_to_the_capture_bonus` | capture plus piece add exactly; an unweighted piece pays nothing |
| `tests/play_weights.rs::trade_seeks_even_captures_and_still_allows_winning_ones` | even trade kept at `+400`, refused at `-400`; a free rook still taken |
| `tests/play_weights.rs::trade_and_sacrifice_pay_different_see_signs` | one capture pays `trade` or `sacrifice`, never both |
| `tests/eval_weights.rs::per_piece_deltas_follow_the_sign_of_the_side_that_owns_them` | score changes by the delta; plus for White, minus for Black |
| `tests/eval_weights.rs::a_piece_delta_reaches_the_search_score` | the search reports the weighted score |
| `tests/variants.rs::a_custom_piece_carries_its_own_weights` | a piece declared only in a file is weighted by that name end to end |
| `tests/uci.rs::the_handshake_has_no_per_piece_option` | per-piece keys stay file-only |
| `tests/piece_weight_match.rs::the_documented_piece_weight_match_replays` | the README's 128-game check replays 43/34/51 at the same seed and limits |

Guard checks: zeroing the piece bonus makes the move test fail (`e2e4` instead of `b1c3`);
zeroing the eval delta makes the score test fail (339 instead of 439). Trade tests assert exact
`300`/`200` values, so removing that arm fails them.

## Deliberately not built

- `[profile]` sections, `--profile`, and the `aggressive` / `solid` / `positional` presets.
- An automated tuning grid or per-piece defaults. A one-off 128-game check on a custom 8x8
  variant with `[play.pieces] archbishop = 120` scored 46.9% at 1,500 nodes/move
  (−22 Elo, 95% −82..+38). The interval includes 0, so the shipped defaults stay.
- UCI options for piece names.
- Per-square weight tables, automatic tuning, a neural evaluator, or a scripting language in
  the variant file.
- Re-tuning atomic, duck or any variant's rules to make a weight look good.
