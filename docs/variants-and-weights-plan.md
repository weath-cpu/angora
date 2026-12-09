# Variants, tests and weights — plan

What it would take to (a) cover more variants with tests, including atomic and duck chess,
(b) add the "more" variants those tests need, and (c) make the evaluation weights data
instead of constants. Ordered by expected impact, with the execution order at the end.

## Where the project actually was when this plan was written

Nine rule sets were built in (`rules::builtins()`): orthodox, capablanca, petit, cannons,
maharaja, predator, remorse, crazyhouse. **Atomic and duck did not exist yet**, so "tests for
atomic and duck" was really "build the variant, then test it" — the plan sized that work
honestly rather than pretending it was test-only. Sixteen are built in now; the sections below
record what landed and how it was checked.

### Variant and weight status — verified 2026-12-09
Every built-in has its own rule test as well as the cross-variant contracts below. No built-in
listed here is unimplemented, and none is skipped silently; a rule set with no evidence of
its own rule would be a gap, so each row names the test that would fail if its rule broke.

| Variant | Rule-specific evidence | Status |
| --- | --- | --- |
| orthodox | reference perft 20 / 400 / 8 902 / 197 326 / 4 864 979, en passant, castling, promotion and mate in `tests/perft.rs`, `tests/tactics.rs`, `tests/pgn.rs` | tested |
| capablanca | `tests/capablanca.rs`: 10x8 start with 28 moves, archbishop bishop+knight (22 targets), chancellor rook+knight and no jumping (24, then 21 behind an own pawn), castle f1→h1 sending the rook to g1 | tested |
| petit | `tests/petit.rs`: 5x5 start with 7 moves, a pawn may not double step, promotion on the last rank gives four targets, no castling | tested |
| cannons | `tests/perft.rs::hopping_cannon_needs_one_screen` (one screen captures, two screens block) and the hopper-pin SEE tests in `tests/see.rs` | tested |
| maharaja | `tests/variants.rs::capturing_the_maharaja_ends_the_game` | tested |
| predator | `tests/predator.rs` (an attacked king is not captured, and the rest of the Predator contract) | tested |
| remorse | `tests/remorse.rs` (the capture mark travels with the piece and its rule) | tested |
| crazyhouse | `tests/drops.rs` (hand in FEN and hash, drop legality, pawn-drop ranks) | tested |
| kingofthehill | `tests/variants.rs::king_of_the_hill_wins_by_reaching_the_middle`, plus orthodox movegen and mate pinned in the same file | tested |
| atomic | `tests/atomic_duck.rs`: blast radius, a capturing pawn exploding, bystander pawns immune, kings touching, a pinned bishop, a king that may not capture, exploding the enemy king (also while in check), both illegal-capture rules, the blast-only checkmate, perft 20 / 400 / 8 902 / 197 326 / 4 864 979, and a self-play game | tested |
| duckchess | `tests/atomic_duck.rs`: the duck blocks and cannot be captured, the placement phase and whose turn it keeps, an occupied-square placement refused by the rule layer, a duck move that would expose the mover's king refused, mate reported before the placement, stalemate, the FEN phase round trip, perft 20 / 640 / 12 240 / 379 440, and a self-play game | tested |
| threecheck | `tests/threecheck.rs` (counts per giver, the third check wins, the count in the hash and FEN, referee perft) | tested |
| horde | `tests/horde.rs`, with the reference rows 8 / 128 / 1 274 / 23 310 and four published depth-four positions | tested |
| chess960 | `tests/chess960.rs` (castle geometry, X-FEN versus Shredder rights, refused castles, perft 8 984) | tested |
| berolina | `tests/berolina.rs` (diagonal pawn moves and captures, the two-square en-passant field, three reference rows) | tested |
| antichess | `tests/antichess.rs` (compulsory capture, capturable king, extinction win, referee perft rows) | tested |

| Weight knob | Status |
| --- | --- |
| `[eval]`: `tempo`, `mobility`, `mobility_cap`, `king_danger`, `shield`, `doubled`, `isolated`, `passed`, `passed_cap`, `phase_material` | tested: the shipped defaults are pinned as golden scores for every built-in, each key parses and validates with its range, a key moves the static score by exactly its arithmetic, and every key round-trips through a variant file (`tests/eval_weights.rs`, `tests/weights_files.rs`). These are score knobs, not proof that a chosen move changes |
| `[play]`: `capture`, `promotion`, `castle`, `pawn_push`, `develop`, `check`, `sacrifice` | tested one key at a time in the table below: every key is read at the root, and a nonzero value changes the chosen move in a deterministic position |

`[play]` keys, one row each. Every key is read in `eval::play_bonus`, which the root search
calls for every root move, so no key is accepted and then discarded; the exact-arithmetic test
pins each key's contribution, so deleting one arm fails it. Every value is range-checked at
`-500..=500` and rejected on the offending line by `bad_play_values_fail_at_load`, `weights_files.rs`
and the UCI `setoption` path, and `zero_weights_leave_the_search_alone` plus
`every_builtin_starts_neutral_and_honours_new_weights` pin the neutral default.

| `[play]` key | Wired into the search as | Guarding tests (each fails if the wiring goes away) |
| --- | --- | --- |
| `capture` | a bonus on a capture, including a capture that promotes | `every_play_weight_is_read_by_the_search` (the declined defended pawn becomes the move), `a_capture_weight_shifts_capture_frequency_in_every_built_in` (seeded frequency, 16 built-ins), `the_bonus_matches_the_configured_weight_exactly` (40 and −40), `a_negative_play_weight_pushes_its_kind_of_move_down` (the negative direction) |
| `promotion` | a bonus on a promotion, instead of `pawn_push`; a capture-promotion earns `capture` too | `a_promotion_weight_changes_which_move_the_search_picks` (a hanging promotion the default declines becomes the move), `the_promotion_castle_and_pawn_push_knobs_shift_their_frequency`, `the_bonus_matches_the_configured_weight_exactly` (60, and 40+60+70 with capture and check; all negated too), `a_negative_play_weight_pushes_its_kind_of_move_down` (−500 lowers the promotion's score by exactly 500) |
| `castle` | a bonus on a castle | `every_play_weight_is_read_by_the_search` (the rook move becomes the castle), `the_promotion_castle_and_pawn_push_knobs_shift_their_frequency`, `the_bonus_matches_the_configured_weight_exactly` (30 and −30), `a_negative_play_weight_pushes_its_kind_of_move_down` (+500 castles, −500 refuses) |
| `pawn_push` | a bonus on a pawn move that is not a promotion | `every_play_weight_is_read_by_the_search` (the rook move becomes the pawn push), `a_variant_file_sets_play_weights_and_the_engine_follows_them` (a file's weight reaches the search), `the_promotion_castle_and_pawn_push_knobs_shift_their_frequency`, `the_bonus_matches_the_configured_weight_exactly` (20, −20, and −40−20 on a pawn capture), `a_negative_play_weight_pushes_its_kind_of_move_down` (the default pushes, −500 holds back) |
| `develop` | a bonus for a non-pawn, non-royal piece leaving its own back rank, not on a capture or promotion | `style_weights_change_the_opening_the_checks_and_the_sacrifices` (the pawn push becomes a piece move), `play_weights_shape_the_opening_at_depth_four`, `the_bonus_matches_the_configured_weight_exactly` (50 and −50), `a_negative_play_weight_pushes_its_kind_of_move_down` (the default develops, −500 keeps the piece home) |
| `check` | a bonus when the made move leaves the enemy in check; inert where `checks_apply()` is false | `style_weights_change_the_opening_the_checks_and_the_sacrifices` (a capture becomes the knight check), `a_sacrifice_and_check_profile_play_the_sharp_move_at_depth_three`, `the_bonus_matches_the_configured_weight_exactly` (70 and −70), `a_negative_play_weight_pushes_its_kind_of_move_down` (the default checks, −500 avoids it) |
| `sacrifice` | a bonus on a capture whose static exchange value is negative, so a good exchange never collects it | `style_weights_change_the_opening_the_checks_and_the_sacrifices` (the declined defended pawn becomes the move), `a_sacrifice_and_check_profile_play_the_sharp_move_at_depth_three`, `the_bonus_matches_the_configured_weight_exactly` (90 and −90), `a_negative_play_weight_pushes_its_kind_of_move_down` (a capture bonus takes the losing pawn, −400 sacrifice refuses it) |
| `trade` | a bonus on a capture whose static exchange value is non-negative; `sacrifice` keeps the negative-SEE capture, so the two never pay the same move | `trade_seeks_even_captures_and_still_allows_winning_ones` (the default takes an even pawn trade, `-400` declines it, a free rook is still taken), `trade_and_sacrifice_pay_different_see_signs` (300 and 200 on an even and a losing capture) |

The style knobs are also measured in a match, not only in unit tests: the `develop`/`check`/
`sacrifice` sample and its interval are in 4f. Both directions are pinned for all eight keys.
`a_negative_play_weight_pushes_its_kind_of_move_down` shows that the default plays the pawn
push, the development, the check and the promotion, and that the matching negative value moves
the first three to a different move and drops the promotion's reported score by exactly 500
(the promotion stays best in that position, so the score is the measurement); the losing
capture is reached with a `capture` bonus and refused with a negative `sacrifice`; and the
castle, which the unweighted search does not choose here, is played at `castle = 500` and
refused at `castle = -500`. The negated block of
`the_bonus_matches_the_configured_weight_exactly` pins every arm's sign arithmetically, so a
clamp to zero or an absolute value fails without needing a search.

Existing coverage that already generalises:

- `tests/perft.rs::all_variants_start_positions_are_legal` sweeps every built-in: FEN round
  trip, perft(2) > 0, make/unmake restoring the exact FEN and hash, piece/royal list checks.
- `tests/search.rs::plays_every_builtin_variant` searches 100 ms in every variant.
- `tests/invariants.rs` runs seeded random games per variant, checking the incremental
  Zobrist hash, the piece/royal lists and unmake at every ply — but each variant needs its
  own hand-written test.
- Reference perft exists for orthodox only. That is the gap atomic and duck will fall into.

## Impact order, greatest to least

### 1. A cross-variant contract test (no engine risk) — *landed with this plan*
`tests/variants.rs`. For every built-in, without naming it individually:

- perft(0) == 1, perft(1) == the legal-move count, and perft(n) == the sum of
  `perft_divide(n)` for n in 1..=3;
- the built-in is reachable through `rules::find(name)` and its name is unique;
- its start FEN round-trips through `Position::from_fen` with the same hash.

This is the item that makes every later item safe: a new variant is covered the moment it is
registered, and a make/unmake or movegen regression in *any* variant fails here rather than
surfacing in a match sample. It also replaces the per-variant duplication: a variant only
needs its own test for the rules that are specific to it.

### 2. Atomic chess — *landed, audited against the reference*
Shipped as built-in `atomic`: `Variant::explode_captures` makes `Position::make` remove the
captured piece, the capturing piece and every non-pawn piece around the capture, with `Undo`
carrying the removed squares so unmake restores them. An audit against a locally built
Fairy-Stockfish found three rule errors, all fixed and pinned by the perft numbers since:
- A capturing pawn used to survive its own blast. Pawns are immune only as bystanders; a pawn
  that captures explodes with its victim.
- Checks used to be off for the variant. Atomic chess has check: a king may not be left in
  check, and it may not explode itself. The exception is a capture that explodes the enemy
  king, which is legal even while the mover's own king is attacked — a lost king cannot answer
  a check. `movegen::leaves_mover_safe` now lets such a move stand (a move that removes the
  enemy's last royal is safe by definition).
- Kings could not stand next to each other, because check detection counted the enemy king as
  an attacker. It is not one (it can never capture), so `Variant::kings_may_touch` leaves
  royal attackers out of `in_check` and touching kings are not in check.
`AtomicRules` also enforces "kings never capture" and "no capture may explode your own king" in
`move_allowed`, and `perft_stops_without_royal()` stops node counting at an exploded king, the
way the reference does. Perft is the referee's: 20 / 400 / 8 902 / 197 326 / 4 864 979
(Fairy-Stockfish git master, `UCI_Variant=atomic`, `go perft N` from the start position), and
450 positions drawn from atomic self-play matched the referee move for move at perft 2 and 3.
`tests/atomic_duck.rs` covers that table, a hand-built explosion, a capturing pawn exploding,
bystander immunity, kings touching (8 moves there, 5 in orthodox), a pinned bishop, a king in
check that may not capture its attacker, a winning explosion while in check, both
illegal-capture rules, a checkmate that only the blast rule makes a mate (the rook could take
the checking queen in orthodox chess, but the blast on g7 would explode its own king on h8),
and a whole self-play game that reaches a terminal position without ever playing an illegal
move. The design notes that follow are what it was built from.
The real Predator-shaped rules (kings are never captured, no check) are already expressible
(`checks_apply() == false`, `move_allowed`), but the defining rule is not: an explosion.

- New hook `GameRules::capture_effect(&self, pos, to) -> CaptureEffect` returning the squares
  a capture removes (the 3×3 neighbourhood of `to`). Default: none, so nothing changes.
- `Position::make/unmake` gains multi-piece removal. `Undo` currently records one
  `captured`/`captured_sq`; atomic needs up to eight. Store a fixed `[(Sq, Piece); 8]` plus a
  length, update the Zobrist key and both piece lists per removal, and unwind them in
  reverse. This is the risky part: every other variant keeps a length of zero, and the
  existing make/unmake tests must stay byte-identical.
- Legality: a capture that would remove your own royal is illegal (`move_allowed`). The enemy
  royal *is* a legal target: capturing it, or capturing next to it so that the blast takes it,
  is how the game is won.
- Outcome: `default_outcome` already awards a win when a side's royal disappears. This note
  originally turned checks off for the variant (`checks_apply() == false`); the audit above
  reversed that, and the stalemate rule (a draw) was confirmed against the reference.
- Known interaction: `see` and quiescence assume a single capture. Add a rules flag that
  makes SEE return the simple value (or skip SEE) when `capture_effect` is non-empty, or the
  ordering will be confidently wrong.
- Reference perft: source counts for two or three atomic positions from a reference engine
  and commit them with a comment naming the source and version. If no trustworthy table is
  available offline, ship self-consistency plus the rule move-set tests and say so.

### 3. Duck chess — *landed*
Shipped as built-in `duckchess`. The duck is an ordinary immobile piece kind (`Variant::with_duck`),
so blocking, FEN, hashing and attack detection needed no special cases. `Position::duck_pending`
marks the half-turn after a piece move, `DuckRules::extra_moves` generates the placement (a drop
the first time, a move of the duck afterwards), `move_allowed` refuses everything else while the
phase is owed and refuses any capture of the duck, and `make` keeps the turn with the mover until
the duck is placed. The FEN gains a trailing `+` while the phase is pending, and placements read
and write as `X@e5`. Two simplifications: the placement is its own ply (the search does not
collapse the pair into one node) and null move is disabled for the variant, so depth is roughly
halved. Because the duck keeps the colour of whoever placed it last, a placement looks for it
in both armies rather than only in the mover's; missing that made a side drop a second duck
instead of moving the one on the board. Two gaps were found later and closed: `move_allowed`
accepted a hand-built placement onto an occupied square (only the generator refused it), and a
piece move that delivered mate did not end the game, because the pending phase still offered
placements — `DuckRules::outcome` now looks at the defender's piece moves while the phase is
pending and reports checkmate before the duck is placed. Tests cover a duck blocking a file and
refusing capture, the full placement phase, an occupied-square placement being refused by the
rule layer, a mating move ending the game with the phase still open, stalemate, the FEN phase
round-trip, move-text round-trip, a PGN save and replay that lands on the same board, duck
square and phase, a duck move that would open the file onto the mover's own king being refused
while the placement that keeps shielding it is legal, perft 20 / 640 / 12 240 / 379 440, and a
whole self-play game that runs to a terminal position (the fifty-move rule here) without an
illegal move. The design notes that
follow are what it was built from.
The duck is not a piece of either side and it is placed *after* every move, so this touches
more than `rules.rs`:

- A duck is board state, not an army member: `Variant::duck: Option<u8>` (the kind placed)
  plus `Position::duck: Option<Sq>`. Movegen must treat the duck square as occupied for both
  sides' sliding and leaping, and never as a capturable or movable piece.
- A new move kind `MOVE_DUCK` (`kind` has three bits and ids 0–4 are used, so there is
  room). The mover places the duck on any empty square; the turn does **not** flip until the
  duck is placed. That means make/unmake, the repetition history and the search's ply
  accounting all see a forced extra ply whose branching factor is the number of empty
  squares — start with a rules flag that lets the search collapse the pair into one node, or
  depth is effectively halved.
- FEN: a duck square field (the existing FEN already extends with a hand field, so the
  precedent exists). UCI and SAN need a placement encoding too; confirm the convention
  before implementing (`@e5`-style matches the drop notation the engine already emits) and
  test `pgn` replay on a recorded duck game.
- Tests: duck blocks a slide and a leap; the duck cannot be captured; placement must be on
  an empty square; FEN and SAN round-trip; perft self-consistency with the duck phase.

### 4. Data-driven evaluation weights — the "weights" request — *landed*
The weights used to be `const`s in `src/eval.rs` (`MOBILITY_WEIGHT`, `KING_DANGER_WEIGHT`,
`SHIELD_WEIGHT`, `DOUBLED_WEIGHT`, `ISOLATED_WEIGHT`, `PASSED_WEIGHT`, `TEMPO`, the caps and
the phase threshold). They are now `EvalWeights` data, read from `Variant::weights`, and the
constants are gone. Making them data fits the project's own principle that a variant is data:

- `pub struct EvalWeights { tempo, mobility, mobility_cap, king_danger, shield, doubled,
  isolated, passed, passed_cap, phase_material }` with `Default` equal to today's constants.
  The whole schema — the fields, `Default`, the `KEYS` name/range table that both the file
  parser and UCI read, and the `get`/`set` arms — comes from a single `weight_schema!`
  invocation, so a key cannot exist in one list and be missing from another and no arm has to
  stand in for a missing key. `get` returns `Option<i32>` and has no value for exactly the names
  `set` rejects.
- `Variant` gains `pub weights: EvalWeights`; `eval::evaluate` reads `v.weights` instead of
  the constants. No search, movegen or UCI change is needed for the first version.
- Variant files gain an `[eval]` section (`mobility = 6`, `passed = 14`, …). This is the
  "make it value activity / make it push pawns" knob: raising `mobility` makes the engine
  choose moves with more reachable squares more often, raising `passed` makes it advance
  passers more often.
- Re-pinned by the single en-passant rule: four golden numbers moved, because an en-passant
  mark that no pawn could use had counted as a mobility target for both sides. The `d6`
  position went 10 → 14 and the `e3` position −20 → −16 (2 squares × mobility 2 each), the
  orthodox depth-three row `b1c3` went 4 → 2, the atomic row `c4f7` went 423 → 421, and the
  self-play baseline in `tests/matches.rs` was re-recorded. Each new value is the rule's own
  arithmetic, not a tuning choice.
- Shipped: `tests/eval_weights.rs` holds the golden table captured from the old constants
  (every built-in's start position, sixteen of them, and sixteen asymmetric positions), a
  weight of zero removing exactly its term, `[eval] mobility` shifting the score by
  `clamp(mobility_diff) * Δweight`, a raised `passed` weight raising the passed-pawn term and
  the total by exactly that delta, no `[eval]` section keeping the defaults, and
  unknown/out-of-range/non-integer/duplicate-section values failing at load with the key named.
- Verified later against the finished feature: the defaults are inert at a fixed depth (a
  depth-three search of one position gives the identical move and score for the untouched
  built-in, for `set_weights(default, default)`, and for a file that spells every weight out at
  its default — `b1c3`/2 orthodox, `c4f7`/421 atomic, `f3e5`/151 duck); raising `tempo` by 20 in
  atomic and duck moves the static score by exactly 20 and the search's reported score with it,
  so the rule-heavy variants cannot ignore the weights; each key round-trips through the file
  format at both ends of its range (`KEYS` ↔ `get`/`set`); and an integer too large for the
  parser (`mobility = 99999999999999999999`) is a load error naming the line, not a panic.
  Every range is listed in README's `[eval]` table.
- The optional sweep is started, not finished: two single-point sets were played against the
  defaults at 1,500 nodes a move, orthodox over 256 games from 128 long-set openings played
  from both colours and atomic over 256 games from 128 seeded starts. `capture = 60` scored
  0.434 in orthodox (−46 Elo, 95% −89..−4) and 0.445 in atomic (−38, 95% −81..+5);
  `mobility = 6` scored 0.482 (−12, 95% −55..+30) and 0.510 (+7, 95% −36..+49). Only the
  orthodox capture point is distinguishable from zero, and it is a loss, so the shipped
  defaults stay. What remains is a real grid — several values per knob, more games per point,
  the other eight `[eval]` keys and the three other `[play]` keys — which is still a
  measurement project rather than a feature. The orthodox rows reproduce with the shipped
  harness, the tuned side played through the UCI adapter:
  `angora match --engine "./target/release/angora uci" --engine-option "Play capture=60"
  --nodes 1500 --openings long --games 256 --threads 2` (`Eval mobility=6` for the other set),
  remembering that the printed Elo is the unmodified side's. The atomic rows used
  `matches::Player::EngineRules` on both sides in-process, because the engine's UCI had no
  variant option then and a foreign copy would have answered in orthodox; 4d adds one, so they
  now play through the CLI with `--variant atomic --openings none --engine
  "./target/release/angora uci" --engine-option UCI_Variant=atomic`. (The UCI half of the sweep
  landed in 4c, which exposes every weight as a `setoption`.)

### 4b. Play weights — "make it do that kind of move more often" — *landed*
`EvalWeights` retunes what a position is worth. The second half of the weights request ("make
it do moves more often") needs a knob on the *choice*, so `PlayWeights` (in `src/eval.rs`) is a
separate set with the move knobs `capture`, `promotion`, `castle` and `pawn_push` and the style
knobs `develop`, `check` and `sacrifice` (4f), all defaulting to zero, each `-500..=500` in a
variant file's new `[play]` section (the range was `0..=500` until 4f allowed a negative value).
`search::root_search` adds
`eval::play_bonus` to a root move's value, shifting the root window by the same bonus so
alpha-beta stays sound; the reported score carries the bonus of the move it reports. Nothing
else in the search changed, so zero weights are exactly the shipped play: there is no extra
search-side state, no extra early return in the search and no wrapper, only the one function
call at the root.

- Semantics: a pawn capture earns `capture` and `pawn_push`; a promotion earns `promotion`
  (and `capture` if it captures) but not `pawn_push` or `develop`, so the knobs stay
  independent. A castle's destination holding its own rook (Chess960) is not a capture. A
  `check` weight is tested by making and unmaking the root move; all-zero fixed weights with
  no play-piece rows return before that, so the shipped search does no extra work.
  `eval::play_bonus` is the one implementation, unit-tested against each weight.
- Plumbing: `GameRules` requires `variant_mut()` and supplies `set_weights(eval, play)` as a
  default method that writes the pair into the variant, so only `StandardRules` stores it and a
  wrapper cannot forget; no rule set can silently ignore a play weight. `rules::builtins()` is
  checked to ship neutral weights and to honour a new set.
  The eval weights reach every rule set through the standard evaluator, with one documented
  exception: antichess scores with its giveaway evaluator and reads only `[play]`, which a test
  pins so the README's claim cannot drift.
- Evidence (`tests/play_weights.rs`): a seeded depth-one experiment walks each built-in —
  all sixteen, atomic, duck, three-check, horde, chess960, berolina and antichess included —
  from its start position,
  probes up to twenty positions per variant, and compares how often the engine's move is a
  capture with `capture = 0` and with `capture = 400`. Only positions where a capture is a
  *choice* count: a position with no capture, or with nothing but captures, cannot show the
  knob. Antichess is the second kind — captures are compulsory there — so the experiment
  reports it and skips it, and every other variant moves up (pooled 143 of 209 → 194 of 209).
  The three other knobs get the same treatment on positions built from each variant's own
  pieces, never invented square by square: a pawn one step from promotion with the enemy king
  standing ready to take the new piece (15 variants that have pawns, 13 → 49 of 49), a
  castling-ready board where a rook check competes with the castle (12 variants with castling,
  0 → 24 of 24) and a pawn on its start square racing a developed piece (14 variants,
  12 → 84 of 84).
  Hand-built positions pin each weight's arithmetic and its flip; a promotion that is already
  best is pinned by the reported score rising by exactly the weight. `[play]` values are
  loaded, validated and rejected like `[eval]` ones (unknown key, out-of-range, non-integer,
  second section), and a file's `pawn_push` weight is shown to reach the search.
- Honest limits: this is a style knob, not a strength feature. The bonus applies at the root
  only, each knob is capped at ±500 so it can never fake a mate score, and the shipped engine
  (all zeros) is byte-for-byte the engine the earlier tests pinned.

### 4c. Weight knobs in a GUI — UCI `setoption` — *landed*
The weight tables are also the UCI option table, so a GUI can retune a variant with no file:
`uci::option_lines` emits one `option name Eval <key> type spin default <shipped> min <low>
max <high>` per `[eval]` key and one `option name Play <key> ...` per `[play]` key, straight
from `EvalWeights::KEYS` and `PlayWeights::KEYS`, so a range can never disagree between the
file and the protocol. `uci::serve` now owns the rules instead of borrowing them
(`Box<dyn GameRules>` behind a `Mutex` in the scoped-thread loop): `setoption` stops and joins
any running search and applies the value through the same `set` that the variant file uses
(the advertised defaults stay the shipped ones); a running search holds the lock for its own
lifetime, so a weight never changes under it. Errors go out as `info string setoption error: ...` and the
server keeps serving, exactly like a bad `position`.

- Evidence (`tests/uci.rs`, `a_gui_tunes_the_weights_with_setoption`): the handshake lists
  every option with its range; `setoption name Play capture value 400` changes the depth-one
  move from `d1d4` to `d1d5` on a position where the shipped engine declines a defended pawn,
  and setting it back to `0` restores `d1d4`; `setoption name Eval tempo value 210` leaves the
  move alone and raises the depth-two score by exactly 200 on a quiet position (tempo is added
  once per leaf, so two plies from the root it shows up whole); an out-of-range value and an
  unknown name each produce an `info string setoption error:` and the next search still runs.
- Honest limits: `setoption` is not accepted *during* a search — it stops the search first, so
  a GUI that changes weights mid-game sees the previous search end rather than new weights
  take effect inside it. That is deliberate: weights are read all over a search.

### 4d. Choosing the variant over UCI — `UCI_Variant` — *landed*
The handshake now opens with `option name UCI_Variant type combo default <started variant> var
<every built-in>`, and `setoption name UCI_Variant value atomic` swaps the whole rule set:
`uci::apply_option` looks the value up among `rules::builtins()` (case-insensitively) and hands
the new boxed rules back, which `serve` installs, restarting the position from that variant's
start position. Any other value is an `info string setoption error:` naming the built-ins and
changes nothing. That closes the gap the atomic weight rows were measured around: a match
between this engine and a copy of itself can be played in any variant, for example `angora
match --variant atomic --engine "./target/release/angora uci" --engine-option
UCI_Variant=atomic --openings none`.

- Confirmation: both recorded atomic rows were rerun through the CLI (`--seed 7`, 1,500
  nodes/move, 256 games, `--openings none`) and reproduced exactly — the printed 0.555 and
  0.490 belong to the default side, so the tuned side scored 0.445 and 0.510 with the same
  95% intervals (−38, −81..+5 and +7, −36..+49). The protocol path and the in-process
  `Player::EngineRules` harness agree game for game.
- Evidence (`tests/uci.rs`, `uci_variant_switches_the_rules`): the handshake offers every
  built-in name and defaults to `orthodox`; on a position where a king stands beside an
  undefended rook, orthodox answers `e1d2` and atomic — where a king may never capture —
  answers a different move, which the test checks against atomic's own legal moves; a
  misspelled value produces the error and the engine stays in the variant it had.
- Honest limits: the switch resets the weights to that variant's defaults, so a GUI that tunes
  weights and then changes variant has to set them again. The option is not accepted during a
  search (`setoption` stops it first, as for the weights), and the handshake's `default` is
  fixed for the life of the process, so the client's copy of the option is stale after a
  switch — ordinary UCI behaviour, and every match sends `position` before each move anyway.

### 4e. Weight sets as files, merged and applied from the CLI — *landed*
The weights were reachable from a variant file and one `setoption` at a time, but not as a
*set*: trying `capture = 120` on orthodox meant writing a whole variant file (board, army, start
FEN), and composing two tuned sets was impossible. A weight file is the `[eval]`/`[play]` half
of a variant file without the board (`src/weights.rs`), parsed by
`variant_file::parse_weights` so the line grammar, the key names, the ranges and every error
message are the variant file's with the line named. A parsed set is a *patch*: only the keys the
file names, in file order, which is what makes merging meaningful. `WeightSet::merge` appends,
so a later file wins where the files overlap and a key only the earlier file names survives;
`effective(base, play)` applies the patch to a full table; `weights::to_toml_with_pieces` writes
the result with every fixed key spelled out and the piece rows after it, so the output reloads
and can be edited by hand.

- CLI: `angora weights [variant | --variant-file FILE] [--from FILE]... [--out FILE]` prints or
  writes the effective table, with the variant's own weights as the base (a variant file's
  `[eval]`/`[play]` included, so a weight file is a delta on top of it). `--weights FILE` on
  `play`, `uci` and `match` applies a set (repeatable, merging in order) to whatever rule set the
  command built. `match` applies it to *both* sides: the built-in side reads it from its rules and
  a foreign opponent receives the same fixed keys as `setoption`s after any `--engine-option`,
  so the whole match plays the weighted game. A set with per-piece rows is refused for a
  foreign engine, because its option table has no piece name.
- Evidence (`tests/weights_files.rs`, 17 tests): a file's `capture = 400` changes the depth-one
  move from `d1d4` to `d1d5` in-process, through `angora uci --weights FILE`, and in a game the
  match harness plays with `matches::Player::Engine`; `angora match --weights A --weights B` runs,
  reports the merged set and applies it to both sides, and an unreadable file fails the command; merging takes
  the later key, keeps a key only the base names and keeps the default for a key nobody names
  (and the other merge order keeps the other value); a written table reloads to the same
  weights and names every key; a CLI set overrides a variant file's own weight and leaves the
  rest; bad lines are refused with the line number (a non-weight section, an unknown key, an
  out-of-range value, a duplicate key, a duplicate section, a key outside a section); and the
  generated table is itself a valid weight file for every variant it is applied to. Piece rows are
  covered too: they resolve by name against the variant, a later file wins, an unknown piece is
  refused with the section and variant named, `angora weights` validates them before printing,
  and a foreign-engine match refuses a set that carries them.
- Honest limits: this is a way to *use* weights, not new evidence about which weights are good;
  the plan's measurement grid (section 4's `capture`/`mobility` points) is still the open
  question, and nothing here changes a shipped default.

### 4f. Style weights: opening, checks and sacrifices — *landed*
The four move knobs say which *kind* of move to like. The request also asked for weights that
shape how the engine plays — "influence the opening", "fish for a brilliant move", "sacrifice
pieces" — so `PlayWeights` gains three style knobs, and every play key now accepts a negative
value so the opposite preference can be expressed:

- `develop` (the opening knob): a non-pawn, non-royal piece leaves the mover's own back rank,
  rank one for White and the last rank for Black. A capture from the back rank is a raid, not
  development, and earns `capture` only. Variants that start their pieces elsewhere simply
  never match it, so the knob stays neutral there instead of guessing a home square.
- `check` (the attacking knob): the move gives check. `play_bonus` makes the move, asks
  `movegen::in_check` about the enemy side and unmakes it, so the caller's position is
  unchanged. In a variant without check rule (`checks_apply() == false`, antichess) the weight
  is inert instead of rewarding an attack that wins nothing.
- `sacrifice`: a capture whose static exchange value is negative (`see::see_with_rules`, so the
  rule layer's check setting is used). `capture` still pays for the capture itself, so a
  sacrificing style normally sets both.

The range is `-500..=500` for every play key, so a negative value pushes a move kind down:
`pawn_push = -20` keeps the pawns home, `capture = -80` plays quietly, `check = -100` avoids
checks. `PlayWeights::default()` is still all zeros, and `play_bonus` returns 0 before it
touches the position when every weight is zero, so a default search does exactly the work it
did before — no make/unmake, no SEE — which is why the pinned search and eval numbers cannot
move.

- Deeper than the root: two tests run the real search instead of depth one.
  `play_weights_shape_the_opening_at_depth_four` searches the orthodox start at depth four
  with `develop = 400, pawn_push = -400`, with `pawn_push = 400, develop = -400`, and with no
  weights: the develop profile's move is a piece leaving the back rank, the pawn-push
  profile's move is a pawn push, and the develop move differs from both the pawn-push move
  and the default move. `a_sacrifice_and_check_profile_play_the_sharp_move_at_depth_three`
  searches two positions at depth three: a defended pawn that the default declines is taken
  with `capture = 500, sacrifice = 500`, and a free pawn that the default takes is passed over
  for a knight check with `check = 500`. The all-zero path is still free: `play_bonus` returns
  before any make/unmake or SEE, and `zero_weights_leave_the_search_alone` shows the same
  move, score and node count for a search with the shipped weights and one with the defaults
  set again.
- Evidence (`tests/play_weights.rs`, `style_weights_change_the_opening_the_checks_and_the_sacrifices`):
  a knight and a pawn compete for the first move and the baseline pushes the pawn; `develop =
  500` sends the knight out. A free pawn competes with a knight check and the baseline takes
  the pawn; `check = 500` plays the check. A rook can take a pawn that a pawn defends, which
  loses material; the baseline declines and `sacrifice = 500` alone accepts the loss. A free
  pawn that the baseline takes is refused with `capture = -500`, which pins the negative
  direction. The arithmetic test pins every key's exact value, including the overlaps: a
  knight check from off the back rank earns `check` alone, a losing capture earns `capture +
  sacrifice`, and a promotion that gives check earns `promotion + check` (plus `capture` when
  it captures).
- Honest limits: the style knobs are pinned on orthodox positions, with no seeded sweep, so
  the unit tests are evidence that each knob reaches the root choice and adds the exact value.
  Whether they *play* well was measured, not assumed. On 2026-12-09 `angora match --engine
  "./target/release/angora uci" --engine-option "Play develop=100" --engine-option "Play
  check=60" --engine-option "Play sacrifice=120" --nodes 2000 --openings long --games 64
  --threads 2` (shipped defaults against the profile, both colours, 32 openings, 64 distinct
  games) gave the defaults 43 wins 11 draws 10 losses, 75.8% and +198 Elo (95% +100..+296), so
  the profile scored 24.2% (−198, 95% −296..−100). The same match with `develop=100,
  check=60` and no `sacrifice` gave the defaults 31 wins 15 draws 18 losses, 60.2% and +72
  (95% −14..+158), so that profile scored 39.8% (−72, 95% −158..+14). Both profiles are behind
  the defaults, and the sacrifice knob accounts for most of the loss: dropping it lifts the
  style side from 24.2% to 39.8%, though its interval then touches even. A develop, check or
  sacrifice weight is strong enough at the cap to overrule a pawn, so a large value can make
  the engine give material for nothing; these are style knobs, not strength promises.

### 5. Weighted random play in the invariant suite — *landed with this plan*
The uniform random walk reaches captures easily and promotions/castling rarely. Picking
moves with weights (capture +7, promotion +7, castle +3, everything else +1) makes the rare
paths cheap to reach: `tests/invariants.rs` now has a `Pick::Weighted` walk and a test that
requires a castle from a castling-ready position and a promotion from a promotion-ready one,
with the same hash/list/unmake invariants at every ply.

### 6. The cheap "more" variants (rules-only, each ~1 hour)
- **King of the Hill** — *landed with this plan*: a royal on a central square wins. Proves
  that a new variant can be a pure `outcome` override plus a variant name.
- **Antichess / giveaway** — *landed* (`src/antichess.rs`, `Variant::antichess`): every
  capture is compulsory (`move_allowed` asks a direct piece-table scan, so it does not
  generate a move list per candidate), the king is capturable (`checks_apply() == false`), the
  variant data has no castling, the static score is a giveaway score of its own (below), and a side wins
  by losing every piece *or* by having no legal move — the stalemate that is a draw everywhere
  else. Promotion offers queen, rook, bishop, knight and a non-royal king-move piece
  (`j`), because Fairy-Stockfish's giveaway lets a pawn promote to a king and, in a variant
  without check, that piece only ever moves like a king; our king is royal, so the target is a
  separate kind. The referee's numbers pin it: `antichess startpos 4` = 153,299,
  `8/1p6/8/8/8/8/P7/8 w` depth 4 = 3, `8/2p5/8/8/8/8/P7/8 w` depth 12 = 2,557 (four
  promotion targets give 2,045, which is how the fifth was found). A match is prepared but not
  run in CI: `angora match --variant antichess --engine fairy-stockfish --engine-option
  UCI_Variant=antichess --openings none`, with `tests/antichess.rs` asking the referee for one
  legal move and skipping with a message when it is not installed. Two things were needed for
  a real match: `--openings none` (the fixed book is orthodox positions, and `--engine` now
  requires it for any variant other than orthodox or predator) and a UCI spelling for the
  promoted king-move piece — the wire writes `k`, inside is `j`, so both engines name the same
  move.
  Run here on 2026-12-08 against a locally built Fairy-Stockfish (git master, `make -j build
  ARCH=x86-64`, `FAIRY_STOCKFISH=/tmp/fsf/src/stockfish`): the referee's own perft prints
  153299 / 3 / 2557 for the three positions above, and `angora match --games 2 --depth 4
  --openings none` finished both games cleanly (0–2 by extinction; the referee had 100 ms a
  move against our depth 4, so the score says nothing about strength, only that the rules and
  the protocol agree move for move).
  A second match pass the same day replaced that negated ordinary score with a giveaway
  evaluator (`AntichessEval::{Giveaway, Baseline}`, the old one kept for A/B matches behind
  `--opponent baseline`). Its score, from the side to move, in centipawns: `their army − my
  army` with each piece at its table value and never below 100 (a royal king and a promoted
  king-move piece have no table value but are still pieces to lose), plus a thinness table
  (1,200 / 700 / 400 / 220 / 120 / 70 / 40 / 25 / 10 by pieces left) for my count minus theirs,
  minus 60 for every enemy piece I attack — captures are compulsory, so an enemy piece I attack
  is a capture I will be forced to make, and each one is a step toward *them* winning. The
  terms were tuned with the A/B harness, not by eye (`--opponent baseline`, seeded variant
  openings, 8 threads, our depth 3): the giveaway score beat the negated one 59.0% — +63 elo
  (95% 41..85) — over 1,000 games at depth 3, and 54.2% (+30, 95% −5..64) over 400 games at
  depth 4. Against the locally built Fairy-Stockfish the difference did not survive the
  strength gap: 28.5% over 400 games at 250 referee nodes (negated score: 31.6%) and 2.5% over
  100 games at 2,000 nodes (1.0%). So the evaluator is real and measurably better than its
  predecessor at equal search, but the losses to the referee come from search, not from the
  leaf score: our depth 3 does not see the forcing sequences the referee plays.
- **Three-check** — *landed* (`src/rules.rs`'s `ThreeCheckRules`, `Variant::checks_to_win`):
  orthodox chess where giving check three times wins. The surgery predicted here was the whole
  job: `Position` carries a count per side, `Position::make` increments the mover's count when
  the position it leaves is check (and `unmake` restores it from the `Undo` record), the count
  is folded into the Zobrist key *only when it is non-zero* — hashing the zero count would have
  changed every other variant's hash, which the depth-six node pin caught immediately — and the
  FEN gains two trailing fields (a six-field FEN still loads and starts both counts at zero).
  `ThreeCheckRules::outcome` reports `WinReason::ThreeCheck` at the target before the ordinary
  outcomes, so a move that is both the third check and mate is scored as the check win; mate,
  stalemate, the halfmove rule and repetition otherwise behave as in orthodox chess. Move
  generation is untouched, which the perft numbers pin (20 / 400 / 8 902). `tests/threecheck.rs`
  covers a count for the giver only (both colours), a quiet move not counting, the third check
  winning, the third check that is also mate reporting the check win, the count in the hash, the
  FEN round trip plus the six-field FEN, unmake restoring count and hash, a rejected count past
  the target / a half count field / a non-numeric one, orthodox perft, and a 300-ply self-play
  game that never passes the target and stops at an outcome with the winner on three.
- **Horde** — *landed* (`rules::HordeRules`, `variant::horde()`, `rules::HORDE_FEN`): the plan
  predicted "army and castling data only". The army is exactly that — thirty-six white pawns on
  four full ranks plus b5, c5, f5 and g5, no white royal, Black's `kq` rights alone — but the win
  condition is rules code: with no king to capture, `HordeRules::outcome` ends the game the
  moment the last horde piece is gone (`WinReason::Extinction`) and otherwise defers to
  `default_outcome`, which still gives White the checkmate and both sides the stalemate,
  halfmove and repetition rules. White's table gained knight, bishop, rook and queen so a
  promoted pawn has a piece to become; none of them stands on the board at the start.
  Reference and evidence (`tests/horde.rs`, 9 tests): the authority is Fairy-Stockfish's
  `tests/perft.sh` (<https://github.com/fairy-stockfish/Fairy-Stockfish/blob/master/tests/perft.sh>),
  which publishes `horde startpos 4 23310` and four depth-four horde positions. The engine
  reproduces all five exactly — 8 / 128 / 1 274 / 23 310 from the start, then 56 539, 33 781,
  128 809 and 197 287 — which is what pins the army, the pawn rules and the en-passant window at
  once. A pawn double-steps from every rank the reference allows (`Variant::double_push_rows`:
  rows one and two for White, seven and eight mirrored for Black; `pawn_start_rows` stays as the
  evaluator's notion of a pawn's home rank). En passant follows the reference's region instead of
  a single start row: `Variant::en_passant_rows` excludes rank 2, so a horde rank-1 to rank-3
  double step leaves no target, exactly as the reference's `enPassantRegion` does, while a rank-2
  to rank-4 step does leave one. The rest of the suite covers the army (36 pawns, the four ranks
  and the four rank-5 squares, no white royal, Black's 16 pieces), the extermination win after a
  queen takes the last pawn, White's mate, the horde's stalemate draw, promotion to a horde piece,
  Black-only castling, the rank-one/rank-two double step, and a self-play game that reaches a real
  outcome.
- **Chess960** — *landed* (`variant::chess960()`, `rules::CHESS960_FEN`): data only, as
  predicted — board, army and castling destinations are all a variant carries — but it exposed a
  real bug the moment a castle was played: `Position::unmake` restored the king to its origin
  before lifting the rook from `rook_to`. Orthodox chess never lands the rook on the king's
  origin, every Chess960 kingside castle does (king f1->g1, rook h1->f1), and the duplicate-square
  assertion fired on the first castle of a perft. Fixed by sending the rook home first. Start is
  `rnbbqknr` (bishops on opposite colours, king between the rooks); X-FEN (`KQkq`) and Shredder
  (`HAha`) rights load to the same bits and hash. Evidence (`tests/chess960.rs`, 7 tests): the
  shuffle and the two placement rules, the castle landing on the rook's square with both rights
  cleared, the printed king-to-rook form (`f1h1`) parsing back to the same move, the long castle,
  X-FEN versus Shredder rights, three refused castles (piece in the way, crossing an attacked
  square, a right with no rook on its square), perft 20 / 400 / 8 984 (the third ply already
  differs from orthodox's 8 902) and a self-play game. Fairy-Stockfish's `tests/perft.sh` carries
  no chess960 row, so this start row is reproducible by construction rather than quoted: 20 is
  sixteen pawn moves plus four knight moves, 400 is the orthodox second ply, and 8 984 is the
  engine's own third ply for a shuffle that changes nothing but castling geometry.
- **Berolina** — *landed* (`variant::berolina()`, `variant::berolina_atoms()`): data only, as
  predicted. The orthodox game with the pawn's move and capture exchanged — a quiet diagonal
  step, a straight capture — so castling, the promotion rank and the evaluator's pawn terms stay
  orthodox. Double step and en passant are implemented rather than simplified: the double step is
  the pawn's own quiet leap atom taken twice (so it is diagonal), and the position carries an
  en-passant *victim* square (`Position::ep_victim`) because a diagonal double step crosses one
  square and lands on another. The FEN therefore writes four characters in the en-passant field —
  crossed square then landing square, `f3g4` — which is the format the reference uses.
  One rule answers en passant for the whole engine: `Position::ep_capture` returns the target
  and the captured pawn, or nothing when the capture is not real. Move generation, the
  legal-move filter, `make`/`unmake`, static exchange evaluation and the evaluator's target
  walk all read it, so a mark that no pawn can use is not a target anywhere and a Berolina
  capture reads exactly like an orthodox one. Reference and evidence (`tests/berolina.rs`, 8 tests): the authority is
  Fairy-Stockfish's `tests/perft.sh`, which has no berolina start row but three positions —
  `rnbqkbnr/pp1p1ppp/8/2pPp3/8/8/PP1PPPPP/RNBQKBNR w KQkq d6c5 0 1` (2 → 1 047),
  `rnbqkbnr/pppp1ppp/8/2p5/5P2/8/PPP1PPPP/RNBQKBNR w KQkq c5d6 2 2` (3 → 46 643) and
  `k7/6P1/8/8/8/2K2p2/4p3/8 w - - 0 1` (3 → 1 983). The engine reproduces all three exactly.
  The start row is engine-derived and labelled as such: 30 / 900 / 28 328, which the move
  arithmetic justifies (14 single diagonal steps + 12 diagonal double steps + 4 knight moves =
  30 at ply one). The suite covers the pawn in both colours (diagonal steps and their doubles, no
  diagonal capture, a straight capture), promotion by stepping and by capturing, the diagonal
  double step with both FEN squares, an en-passant capture of a pawn that just double-stepped, the
  same capture refused once a reply closes the window, orthodox castling, the three reference rows
  and a self-play game.

## Execution order (cheap and safe first)

1. Cross-variant contract test — landed.
2. King of the Hill — landed.
3. Weighted walk — landed.
4. `EvalWeights` on `Variant` + `[eval]` section, with the golden-value test first. — landed
4b. `PlayWeights` + `[play]` section with the seeded frequency experiment. — landed
4f. Style play weights (`develop`, `check`, `sacrifice`) and a negative range for every play
   key. — landed
5. Antichess (reuses the Predator lock and the existing royal outcome). — landed
6. Atomic (multi-piece undo is the risky part; the contract test from step 1 polices it). — landed
7. Three-check (Position state surgery; shares design with atomic's undo). — landed
8. Duck chess (new move phase; touches UCI, SAN and the search's ply accounting). — landed
9. Horde (the army is data; the extinction win is rules code; the rank-one double step and the
   rank-3 en-passant region came out of the reference perft rows). — landed
10. Chess960 (data; a played castle exposed an `unmake` ordering bug; no published perft row, so
    the start is pinned by construction). — landed
11. Berolina (data; the pawn's move and capture exchanged, including the diagonal double step and
   the two-square en-passant field). — landed

## Deliberately not in this plan

- A scripting language for arbitrary rules; the `GameRules` hooks are the extension point.
- Network access in tests, or a reference engine as a test dependency: reference counts get
  committed as data with a citation, never fetched at test time.
- Any change to search constants or null/LMR thresholds. Weights are separate, opt-in
  knobs: `[eval]` retunes the score, `[play]` biases the root choice, and neither touches a
  pruning threshold. The strength work stays where `PLAN.md` left it.
