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
cargo run --release -- play atomic     # Atomic: every capture explodes; exploding a king wins
cargo run --release -- play duckchess  # Duck: move a piece, then place the duck on any empty square
cargo run --release -- play threecheck # Three-check: giving check three times wins
cargo run --release -- play horde      # Horde: 36 pawns and no king against the black army
cargo run --release -- play chess960   # Chess960: shuffled back rank, castling to the rook's square
cargo run --release -- play berolina   # Berolina: pawns step diagonally and capture straight ahead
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
# --engine-option NAME=VALUE passes a UCI option (for example UCI_Variant=antichess).
# This engine's own UCI server accepts UCI_Variant too, so a copy of it can be the opponent
# in any variant: --engine "./target/release/angora uci" --engine-option UCI_Variant=atomic.
# A variant other than orthodox needs --openings none, since the book is orthodox.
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
cargo run --release -- play orthodox --weights tuned.toml        # play with a tuned weight file
cargo run --release -- weights orthodox --from base.toml --from delta.toml  # merge, print the table
cargo run --release -- weights orthodox --out full.toml          # every weight, ready to edit
```

## Variant files

A board and army can be defined without Rust with a small TOML file. The piece list is mirrored
for black; use `symbol` when the first letter of a name is not the FEN symbol you want. The
remaining options are `double_push`, `en_passant`, `drops`, `promotions`, and
`max_halfmoves` under `[rules]`. Castling is declared with `[castling.NAME]` sections; each
one names its side and the king/rook origins and destinations. Use the FEN `KQkq` or
Shredder-style rook-file rights and the engine generates, validates, applies, and writes
the same castles everywhere. A file with no castling section simply has no castling.

An `[eval]` section retunes the static evaluation for that variant. Every key is optional and
defaults to the shipped value; the name, the default and the accepted range are:

| key | default | range |
| --- | --- | --- |
| `tempo` | 10 | -1000..=1000 |
| `mobility` | 2 | 0..=100 |
| `mobility_cap` | 40 | 0..=1000 |
| `king_danger` | 4 | 0..=100 |
| `shield` | 5 | 0..=100 |
| `doubled` | 10 | 0..=100 |
| `isolated` | 12 | 0..=100 |
| `passed` | 10 | 0..=100 |
| `passed_cap` | 6 | 0..=32 |
| `phase_material` | 6000 | 500..=100000 |

The weights are centipawn multipliers, so raising `mobility` makes the engine value positions
with more reachable moves (it plays more actively) and raising `passed` makes it push passers
harder. They live on the variant, which is the object the evaluator and the search both read, so
every built-in that uses the standard evaluator reads them, atomic and duck chess included.
Antichess is the one exception: it scores with a giveaway evaluator of its own and so ignores
`[eval]` (a test pins that, and `[play]`, which the search applies at the root, still works).
Unknown keys, out-of-range values and malformed lines fail at load with the offending line,
never silently.

```toml
[eval]
mobility = 6   # value activity harder (default 2)
passed = 14    # push passers harder (default 10)
```

A `[play]` section sets *play weights*: centipawn bonuses for the kind of move the engine is
about to make, so it plays that kind of move more often. They are not part of the static
score — the search adds the bonus to the value of a root move, which is why a weight changes
what the engine plays rather than what it thinks the position is worth. Every key is optional
and every one defaults to `0`, the shipped engine. Four keys name the kind of move:
`capture`, `promotion`, `castle` and `pawn_push`. Four keys name the style: `develop`, the
opening knob, is a non-pawn, non-royal piece leaving its own back rank (rank one for White,
the last rank for Black), so a high value brings the pieces out before the pawns; `check`
rewards a move that gives check, the attacking knob; `sacrifice` rewards a capture whose
static exchange value is negative, so the engine gives material for activity; and `trade`
rewards a capture whose static exchange value is non-negative, so a positive value seeks even
exchanges and a negative value avoids them. `sacrifice` and `trade` split the captures at the
SEE sign, so one capture never earns both. Each key accepts `-500..=500`, so a negative value
pushes a kind of move down; the cap keeps one bonus far away from the mate window. A move can match more than one feature: a pawn capture earns
`capture` and `pawn_push`, a knight that leaves the back rank with check earns `develop` and
`check`, and a promotion earns `promotion` instead of `pawn_push` so the two knobs stay
independent. The chosen move's reported score also carries its bonus. Unknown keys,
out-of-range values and a second `[play]` section fail at load with the offending line.

Every fixed `[eval]`/`[play]` weight is also a UCI option, so a GUI can retune a variant
without a file: the `uci`
handshake lists `option name Eval tempo type spin default 10 min -1000 max 1000` (and the
same for the other nine `[eval]` keys) plus `option name Play capture type spin default 0 min
-500 max 500` (and the other seven `[play]` keys), and `setoption name Play capture value 400`
applies the same validation as the file before the next search. A running search is stopped
and joined first, so a weight never changes under it; a bad option is reported with `info
string setoption error:` and the server keeps serving.

The same handshake opens with `option name UCI_Variant type combo default orthodox var orthodox
var capablanca ...`, one value per built-in rule set (a `uci` started as `angora uci atomic`
defaults to that variant instead). `setoption name UCI_Variant value atomic` swaps the whole
rule set, so a foreign copy of this engine can be the opponent in any variant; the switch
starts that variant's start position and its own default weights, and a value that is not a
built-in is reported and changes nothing.

Two more sections weight a piece by name: `[eval.pieces]` adds a centipawn delta to that
piece's material value, and `[play.pieces]` adds a bonus when that piece makes the root move.
The name is the variant's own `[pieces.NAME]` name, matched case-insensitively, and both sides
share it, so one row covers White and Black. Each value is an integer in `-500..=500`; a
negative `[play.pieces]` row keeps the piece home, a negative `[eval.pieces]` row discounts it.
A capture by the piece still earns `capture`, and the two terms add. A side with no piece rows
skips the evaluator's per-piece lookup. With default play weights and no play rows, the
engine returns before the bonus work. These keys are file-only — the UCI handshake is fixed before a variant is known —
and `angora weights` prints them in the same table. Missing names,
case-insensitive duplicates and out-of-range values fail: a variant file names the line, and a
weight file that names a piece the applied variant does not have fails with the unknown piece,
the section and the variant.
A one-off fixed-node check played a per-piece play weight against the same custom variant without
the row: `[play.pieces] archbishop = 120` over 256 games from 128 seeded starts, both colours, at
1,500 nodes/move scored 48.0% (−14 Elo, 95% −56..+29). The interval includes 0, so the weight did
not show a measurable gain and the defaults keep no piece row. Replay it with `cargo test
--release --test piece_weight_match -- --ignored`.

```toml
[eval.pieces]
archbishop = 40   # value the compound 40 cp above its material value
pawn = -10        # discount every pawn by 10 cp

[play.pieces]
archbishop = 120  # favourite: bring it out and use it (negative keeps it home)
king = -40
```

A *weight file* is the `[eval]`/`[play]` half of a variant file without the board, plus the
optional `[eval.pieces]`/`[play.pieces]` rows, so a tuned
set can live beside the engine and apply to any variant: `angora play orthodox --weights
capture.toml`, `angora uci --weights capture.toml`, or `angora match --weights capture.toml`,
which tunes the whole match — the built-in side through its rules and a foreign opponent through
the same fixed keys as `setoption`s, after any `--engine-option`. A set with per-piece rows is
refused for a foreign engine: that option table has no piece name, so the match would tune one
side only. `--weights` may be repeated
and the files merge in order, a later key winning, and `angora weights [variant] --from FILE
... [--out FILE]` prints or writes the effective table (a variant file's own weights are the
base, so a weight file is a delta on top of them). The line grammar, fixed key names and
ranges are the variant file's; a bad fixed line names the line, and a per-piece row whose
piece the variant lacks fails when the set is applied, naming the piece, the section and the
variant.

```toml
[play]
capture = 120   # take more material, even at some risk (default 0)
castle = 80     # get the king safe sooner (default 0)
develop = 60    # bring the pieces out first: the opening (default 0)
check = 40      # look for checks (default 0)
sacrifice = 100 # give material for the attack (default 0)
trade = -40     # avoid even exchanges (default 0)
```

A style is a few keys together. `develop = 60, castle = 40, pawn_push = -20` is an opening
profile: pieces out and the king safe, pawn pushes held back. `check = 200, sacrifice = 300`
is an attacking profile: the engine fishes for checks and accepts a bad exchange. A negative
`capture = -80` plays more quietly instead.

`tests/eval_weights.rs` is the evidence for the `[eval]` half. The shipped scores are pinned for
every built-in with a stable start position, atomic and duck chess included, plus asymmetric
positions (the duck itself is worth nothing but it blocks, and the mobility term sees that: 525
with a duck on a4, 533 without). The defaults are proved inert at a fixed depth: a depth-three
search of one position gives the same move and the same score whether the weights are untouched,
set again to their defaults through `set_weights`, or spelled out in full in a variant file —
`b1c3` scoring 2 in orthodox, `c4f7` scoring 421 in atomic and `f3e5` scoring 151 in duck chess.
Those are the corrected numbers: one en-passant rule replaced the loose mark that let a pawn
count a marked square as its own target even when nothing could be taken there, which moved
the `d6` and `e3` position scores by 4 each and the two search scores by 2.
A test walks every key at both ends of its range and round-trips it through the file, one step
outside the range is refused on both sides, and an integer too large for the parser is a load
error that names the line.

Two of the knobs have been measured head-to-head against the defaults at a fixed 1,500 nodes a
move. In orthodox, over 256 games from 128 openings played from both colours, `capture = 60`
scored 0.434 — 46 Elo worse, the only interval here that excludes zero (95% −89..−4) — and
`mobility = 6` scored 0.482 (−12, 95% −55..+30). In atomic, over 256 games from 128 seeded
starts, the same two sets scored 0.445 (−38, 95% −81..+5) and 0.510 (+7, 95% −36..+49). Neither
tuned set is measurably stronger, so the defaults stay; these are one point per knob, not a
tuned grid. The orthodox rows reproduce with the engine's own match harness, the tuned set
played by a second copy of this search through the UCI adapter:

```console
$ angora match --engine "./target/release/angora uci" --engine-option "Play capture=60" \
    --nodes 1500 --openings long --games 256 --threads 2
```

The `uci` argument matters — without it the child expects a command line, not a protocol — and
the printed Elo belongs to the *unmodified* side, so a 0.566 for it is the tuned side's 0.434.
`--engine-option "Eval mobility=6"` runs the mobility set the same way and prints 0.518 for the
default side. The atomic rows were played in-process with `matches::Player::EngineRules` on both
sides (the player pair behind the Predator A/B), 256 games from 128 seeded atomic starts, taken
before the UCI server had a variant option. It has one now, so the same sets play through the
CLI: `angora match --variant atomic --engine "./target/release/angora uci" --engine-option
UCI_Variant=atomic --engine-option "Play capture=60" --nodes 1500 --openings none --games 256
--threads 2 --seed 7` (`--seed 7` is the seed the in-process rows drew their 128 starts from).
Both rows were rerun that way and came back unchanged: the CLI prints 0.555 for the default
side on capture (tuned 0.445, so −38 with the same 95% −81..+5) and 0.490 on mobility (tuned
0.510, +7, 95% −36..+49), so the in-process harness and the protocol path agree game for game.

`tests/play_weights.rs` is the evidence for the `[play]` half, in three parts. A seeded depth-one experiment over
every built-in variant (atomic and duck chess included) counts how often the engine's chosen
move is a capture wherever a capture is actually a choice — a position with no capture or
with nothing but captures cannot show the knob, which is why antichess, where captures are
compulsory, is reported and skipped — and a `capture` weight raises that count in every one
of the other fifteen (pooled 143 of 209 before, 194 of 209 after). Hand-built positions pin
each weight's arithmetic and flip: the baseline declines a defended pawn, avoids castling and
prefers a rook move, and the matching weight changes the move, while a promotion that is
already best is pinned by the reported score rising by exactly the weight. Finally the same
seeded idea is applied to the other three move knobs with positions built from each variant's
own pieces: a pawn one step from promoting with the enemy king ready to take it (15 variants,
13 of 49 before, 49 of 49 after), a castling-ready board where a rook check competes with the
castle (12 variants, 0 of 24 before, 24 of 24 after) and a pawn on its start square racing a
developed piece (14 variants, 12 of 84 before, 84 of 84 after). The three style knobs are
pinned on plain orthodox positions: a knight and a pawn compete for the first move (`develop`
sends the knight out), a free pawn competes with a knight check (`check` takes the check), a defended pawn is declined until `sacrifice` accepts the loss, and `capture = -500` refuses a
free pawn the shipped engine takes. Two more tests use the real search, not depth one: at depth
four a develop profile brings a piece out while a pawn-push profile pushes a pawn, and the
develop move differs from the default search; at depth three a capture-plus-sacrifice profile
takes a defended pawn and a check profile plays a knight check where the default declines both.
The style knobs are also measured in a match, not only in unit tests. `angora match --engine
"./target/release/angora uci" --engine-option "Play develop=100" --engine-option "Play
check=60" --engine-option "Play sacrifice=120" --nodes 2000 --openings long --games 64`
played the shipped defaults against that profile from both colours: the defaults scored 75.8%
(+198 Elo, 95% +100..+296), so the profile scored 24.2%. The same match with `develop=100`
and `check=60` alone gave the defaults 60.2% (+72, 95% −14..+158), a 39.8% profile. Both
profiles are weaker than the defaults, and the sacrifice knob is the main cost; plan section
4f has the full numbers. The same file checks the arithmetic of every key, including a
promotion that checks (promotion, check and capture add up). Per-piece rows have their own
tests: a weight moves the piece it names and a negative weight avoids it, the bonus adds to
`capture` exactly, `trade` seeks an even pawn trade and refuses it at `-400` while still
taking a free rook, and a custom piece declared only in a variant file is weighted by its
name. A per-piece eval delta shifts the score by its signed value — plus for White, minus for
Black — and reaches the search's reported score.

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

atomic is orthodox chess where every capture explodes. The captured piece, the capturing
piece (pawn or not) and every non-pawn piece on the eight squares around the capture leave the
board; pawns are immune only as bystanders, so a pawn that captures explodes with its victim.
Kings can never capture and a capture that would destroy the mover's own king is illegal, but
check does apply: a king may not be left in check. The one exception is a capture that explodes
the enemy king, which is legal even while the mover's own king is attacked, because a lost king
cannot answer a check. A king that can never capture is not an attacker either, so the two kings
may stand next to each other and touching kings are not in check. The game ends when a king is
exploded, and a side with no legal move is stalemated for a draw. The engine side is two
`Variant` flags: `Variant::explode_captures`, where `Position::make` applies the blast and
`Undo` records the removed pieces so every other variant keeps the single-capture path, and
`Variant::kings_may_touch`, which leaves royal attackers out of check detection. Node counting
is pinned to the reference: Fairy-Stockfish's `UCI_Variant=atomic` counts 20 / 400 / 8 902 /
197 326 / 4 864 979 to depth five, and 450 positions drawn from atomic self-play matched the
referee move for move at perft 2 and 3.

duckchess adds a duck. It is an ordinary piece kind with no moves of its own, so it blocks
slides, leaps and attacks exactly like any other piece and appears in the FEN (`x` for
black's duck, `X` for white's). A turn is a piece move followed by a duck placement: after
the piece move the side to move still owns the phase, and only duck moves are legal until it
places the duck on an empty square (a trailing `+` in the FEN marks that pending phase).
The duck can never be captured, and moving the duck can expose your own king, so ordinary
check rules still apply. A placement may only land on an empty square: the rule layer refuses
one that would land on a piece, not just the generator. Checkmate is decided by the piece move
alone — the placement cannot rescue an already mated king — so a mating move ends the game
before the duck is placed. The duck square and the pending flag are both in the Zobrist key, so
repetition sees which duck position a game is in. `angora move`/UCI write a placement as `X@e5`,
and a later move of
the duck as an ordinary `Xe6`; the duck keeps the colour of whoever placed it last, so a
placement looks for it in both armies. PGN numbers the piece move that opens a turn and
leaves the placement unnumbered, so a saved duck game replays move for move.

threecheck is orthodox chess where a side wins by giving check three times. The board, army and
move generation are orthodox, so the variant data is one number (`Variant::checks_to_win`) and
everything else is position state: `Position` carries a count per side, `make` increments the
mover's count when the position it leaves is check (the count is folded into the Zobrist key
only when it is non-zero, so no other variant's hash or search tree moved), `unmake` restores
it, and the FEN gains two trailing fields — a six-field FEN still loads and starts both counts
at zero. `ThreeCheckRules::outcome` reports `WinReason::ThreeCheck` at the target before the
ordinary outcomes, so a move that is both the third check and mate is scored as the check win;
checkmate, stalemate, the halfmove rule and repetition otherwise behave exactly as in orthodox
chess. Perft is pinned against orthodox (20 / 400 / 8 902), because counting checks must not
change which moves exist.

horde is thirty-six white pawns — four full ranks plus b5, c5, f5 and g5 — against the ordinary
black army, and White has no king. The army is variant data (`rules::HORDE_FEN`, with Black's
castling rights only); the end of the game is a rule, because there is no royal piece to
capture. `HordeRules` wins for Black the moment the last horde piece is gone (a promoted piece
counts), and otherwise defers to the ordinary outcomes, so White still wins by mating the black
king and a horde with no legal move is stalemated into a draw. White's table carries knight,
bishop, rook and queen so a pawn that reaches the last rank becomes one; none of them stands on
the board at the start. Perft from the start is 8 / 128 / 1 274 / 23 310, which is exactly
Fairy-Stockfish's `horde startpos 4 23310` in its `tests/perft.sh`, and the same file's four
depth-four horde positions reproduce too (56 539, 33 781, 128 809, 197 287). A horde pawn
double-steps from rank 1 as well as rank 2 (`Variant::double_push_rows`), and because the
reference's en-passant region starts on rank 3, a double step from rank 1 to rank 3 leaves no
en-passant target — the same rule the reference implements.

chess960 puts the orthodox pieces on a shuffled back rank (`rnbbqknr`: bishops on opposite
colours, the king between the rooks) and describes castling by king and rook destinations
instead of fixed files, so the short castle is king f1→g1 with the rook h1→f1 and the long one
king f1→c1 with the rook a1→d1. Rights load from X-FEN (`KQkq`) or Shredder-FEN (`HAha`) and
print canonically; a castle whose king destination is also an ordinary king step prints as
king-to-rook (`f1h1`), and both forms parse. Fairy-Stockfish's perft file carries no chess960
row, so the start row is pinned by construction: 20 at the first ply (sixteen pawn moves and four
knight moves), the orthodox 400 at the second, and 8 984 at the third, which already differs from
orthodox's 8 902.

berolina is the orthodox game with Berolina pawns: a pawn steps one square diagonally forward
and captures one square straight ahead. Only the pawn changes, so castling, the promotion rank
and the evaluator's pawn terms stay orthodox, and a pawn promotes by a diagonal step or by a
straight capture. A Berolina pawn double-steps along the same diagonal — its quiet step taken
twice — and en passant works: a diagonal double step records both squares in the FEN (`f3g4`, the
crossed square and the square the pawn landed on), so the capture is made on the crossed square and
the victim is removed from the landing square. Perft from the start is 30 / 900 / 28 328 (at the
first ply 14 single steps + 12 diagonal double steps + 4 knight moves), and the three berolina
positions in Fairy-Stockfish's `tests/perft.sh` reproduce exactly at the depths it publishes: 1 047,
46 643 and 1 983. That file has no berolina start row, so the start numbers are engine-derived and
justified by that move arithmetic.

antichess (giveaway) is the orthodox army with captures made compulsory and the king made an
ordinary piece: there is no check, no checkmate and no castling, promotion offers queen,
rook, bishop, knight and a non-royal king-move piece, and a side wins by losing every piece
or by having no legal move at all. The static score is a giveaway score of its own, not the
ordinary one negated: every own piece is a liability at its table value (a piece with no table
value is still a piece to lose, so it counts 100), an almost empty army is worth far more than
its material through a thinness table of 1,200 down to 10 by pieces left, and every enemy piece
the side to move attacks is a 60-point cost, because captures are compulsory — attacking an
enemy piece is a capture that has to be made, and each one brings the opponent closer to an
empty army. The terms were tuned by match, not by eye: in 1,000 self-play games at depth 3 the
giveaway score beat a build that scored every leaf with the negated ordinary evaluator 59.0%
(+63 elo, 95% 41..85), and at depth 4 over 400 games it stayed ahead by a smaller, statistically
level margin (+30, 95% −5..64). Against a locally built Fairy-Stockfish the change was not
measurable: 28.5% over 400 games with the referee at 250 nodes and 2.5% over 100 games at 2,000
nodes, against 31.6% and 1.0% for the negated score. The distance to the referee is search
strength, not the leaf score. `--opponent baseline` plays the old evaluator, which is how the
A/B numbers were taken. Perft is pinned against the referee: Fairy-Stockfish's own
suite fixes `antichess startpos 4` at 153,299 nodes and two giveaway pawn positions at 3 and
2,557, and `tests/antichess.rs` matches all three — the 2,557 is what pins promotion to a
king-move piece, since four promotion targets give 2,045. `angora match --variant antichess
--engine fairy-stockfish --engine-option UCI_Variant=antichess --openings none` plays it
against the referee when that engine is installed — `--openings none` starts every game from
the variant's own start position, because the fixed opening book is orthodox. The test suite
asks the referee for one legal move and skips with a message when it is not installed. A
promotion to the king-move piece is written `k` on the UCI wire (Fairy-Stockfish's spelling)
even though the FEN and PGN use the internal `j`, so both engines name the same move.

remorse is the second custom variant: a capture makes the capturing piece unable to capture
again until a bishop absolves it, and a bishop that captures must absolve itself first.
its rules are stated once, in full, in [docs/predator-plan.md](docs/predator-plan.md). the
mechanism is generic — a per-piece state byte, `Variant::capture_state` and a
`Move::state_change` move kind — so only `src/remorse.rs` knows what "guilty" means.

pieces can be written in a little betza-style notation (`N`, `BN`, `fR`, `cH`), boards can be any
size up to 16x16, and anything a piece list cannot express is a `GameRules` hook.
see [ROADMAP.md](ROADMAP.md) for what works and what is next.

[![CI](https://github.com/weath-cpu/angora/actions/workflows/ci.yml/badge.svg)](https://github.com/weath-cpu/angora/actions/workflows/ci.yml)
