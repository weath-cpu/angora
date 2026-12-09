//! Evaluation weights are variant data: the defaults must reproduce the shipped scores
//! exactly, a variant file may retune them through `[eval]`, and a bad weight must fail at
//! load time instead of being silently ignored.

use angora::eval::{self, EvalWeights, PlayWeights};
use angora::rules;
use angora::variant_file;
use angora::{search, Limits, Position, Side, Variant};

/// Start-position scores captured from the hard-coded constants before the weights moved onto
/// `Variant`. A change here means a built-in's evaluation moved.
const STARTS: &[(&str, i32)] = &[
    ("orthodox", 10),
    ("capablanca", 10),
    ("petit", 10),
    ("cannons", 10),
    ("maharaja", -2_794),
    ("predator", 10),
    ("remorse", 10),
    ("crazyhouse", 10),
    ("kingofthehill", 10),
    ("atomic", 10),
    ("duckchess", 10),
    ("threecheck", 10),
    ("horde", -450),
    ("chess960", 10),
    ("berolina", 10),
    // This table pins `eval::evaluate` itself, so antichess is here too and scores the tempo
    // like any symmetric start. Its *rule set* scores with a giveaway evaluator instead and so
    // ignores `[eval]` by design; the test below pins that exception, and the README names it.
    ("antichess", 10),
];

/// Non-symmetric positions, so every evaluation term is exercised: doubled, isolated and
/// passed pawns, king pressure, mobility, a black-to-move tempo, and a 5x5-free cannons board.
const POSITIONS: &[(&str, &str, i32)] = &[
    (
        "orthodox",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        42,
    ),
    ("orthodox", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", -19),
    ("orthodox", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 b - - 0 1", 39),
    ("orthodox", "4k3/8/8/8/8/P7/P7/4K3 w - - 0 1", 199),
    ("orthodox", "4k3/8/8/8/8/8/P1P1P1P1/4K3 w - - 0 1", 397),
    ("orthodox", "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1", 137),
    ("orthodox", "6k1/5ppp/8/8/8/2q5/5PPP/6K1 w - - 0 1", -954),
    ("orthodox", "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", 10),
    // Black has just double-stepped d7-d5, so White really can take on d6. The score is 14,
    // not the 10 the old loose mark gave: the mark is now only a target where the capture is
    // real, so Black's c7 and e7 pawns no longer count d6 as a target of their own. That
    // mobility difference (2 squares x weight 2) is the whole change, on top of the tempo.
    (
        "orthodox",
        "rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2",
        14,
    ),
    (
        "orthodox",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        10,
    ),
    // After 1.e4 Black can really take on e3, but White's d2 and f2 pawns cannot: the mark
    // used to give them e3 as a target, which was worth 4 (2 squares x weight 2) in Black's
    // favour. The single rule removes those two targets, so the score is -16.
    (
        "orthodox",
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        -16,
    ),
    ("cannons", "2r1k3/8/8/8/8/8/2P5/2C1K3 w - - 0 1", -54),
    // The two rule-heavy variants: the same evaluator runs behind atomic's explosion rules and
    // duck chess's placement phase, so their scores are pinned too.
    ("atomic", "3rk3/8/2n1b3/3p4/8/8/8/3RK3 w - - 0 1", -827),
    ("atomic", "8/8/8/4k3/8/4K3/8/8 w - - 0 1", 14),
    // The duck itself is worth nothing, but it blocks: the rook on a1 loses four squares to a
    // duck on a4, which the mobility term sees (525 with the duck, 533 without).
    ("duckchess", "4k3/8/8/8/x7/8/8/R3K3 w - - 0 1", 525),
    ("duckchess", "4k3/8/8/8/8/8/8/R3K3 w - - 0 1", 533),
];

/// A depth-three search, pinned from the engine: the move and the reported score a user gets
/// when no weight is configured, in orthodox, atomic and duck chess. The orthodox score is 2,
/// not the 4 the engine gave while an en-passant mark that no pawn could use still counted as
/// a target; the search reaches such positions, so correcting the rule corrected the score.
const SEARCHED: &[(&str, &str, &str, i32)] = &[
    (
        "orthodox",
        "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        "b1c3",
        2,
    ),
    // Atomic keeps en passant, so the corrected rule moves this score by 2 as well: a fake
    // mark in one of the reached positions was worth one mobility square.
    (
        "atomic",
        "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        "c4f7",
        421,
    ),
    (
        "duckchess",
        "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        "f3e5",
        151,
    ),
];

/// The variant-file text that spells every weight out at `weights`.
fn eval_section(weights: &EvalWeights) -> String {
    let lines: Vec<String> = EvalWeights::KEYS
        .iter()
        .map(|(key, _, _)| {
            format!(
                "{key} = {}",
                weights.get(key).expect("KEYS names a real weight")
            )
        })
        .collect();
    format!("[eval]\n{}\n", lines.join("\n"))
}

fn play_section(weights: &PlayWeights) -> String {
    let lines: Vec<String> = PlayWeights::KEYS
        .iter()
        .map(|(key, _, _)| {
            format!(
                "{key} = {}",
                weights.get(key).expect("KEYS names a real weight")
            )
        })
        .collect();
    format!("[play]\n{}\n", lines.join("\n"))
}

/// Search at a fixed depth and report the move in coordinate text and the score.
fn searched(rules: &mut Box<dyn rules::GameRules>, pos: &Position, depth: u32) -> (String, i32) {
    let mut copy = pos.clone();
    let result = search::search(&mut copy, rules.as_ref(), Limits::depth(depth));
    let best = result.best.expect("a legal move exists");
    (
        angora::uci::move_text(&copy, rules.variant(), best),
        result.score,
    )
}

/// A minimal variant file with no `[eval]` section at all.
const BASE: &str = r#"
[variant]
name = "tunable"
start_fen = "4k3/8/8/8/8/8/8/R3K3 w - - 0 1"

[board]
width = 8
height = 8

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.rook]
betza = "R"
value = 500
"#;

/// A file-defined variant with a real pawn, so the passed-pawn term applies.
const PASSER: &str = r#"
[variant]
name = "passer"
start_fen = "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1"

[board]
width = 8
height = 8

[rules]
double_push = true

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.pawn]
betza = "P"
value = 100

[pieces.rook]
betza = "R"
value = 500
"#;

fn with_eval(text: &str, section: &str) -> String {
    format!("{text}\n[eval]\n{section}\n")
}

#[test]
fn default_weights_reproduce_the_shipped_scores() {
    for &(variant, expected) in STARTS {
        let rules = rules::find(variant).unwrap_or_else(|| panic!("{variant} is not built in"));
        assert_eq!(
            rules.variant().weights,
            EvalWeights::default(),
            "{variant} does not use the default weights"
        );
        let pos = rules.start_position();
        assert_eq!(
            eval::evaluate(&pos, rules.variant()),
            expected,
            "{variant} start-position score changed"
        );
    }
    for &(variant, fen, expected) in POSITIONS {
        let rules = rules::find(variant).unwrap();
        let pos = rules.position(fen).expect("valid FEN");
        assert_eq!(
            eval::evaluate(&pos, rules.variant()),
            expected,
            "score changed for {fen}"
        );
    }
}

#[test]
fn a_variant_file_can_raise_the_mobility_weight() {
    let base = variant_file::parse(BASE, "fallback").expect("base loads");
    let tuned = variant_file::parse(&with_eval(BASE, "mobility = 12"), "fallback")
        .expect("a mobility weight is accepted");

    assert_eq!(tuned.variant().weights.mobility, 12);
    assert_eq!(
        tuned.variant().weights.tempo,
        EvalWeights::default().tempo,
        "setting one weight must leave the others alone"
    );

    // Only the mobility term moved, so the score difference is exactly the clamped mobility
    // difference times the weight change.
    let pos = base.start_position();
    let mobility = eval::mobility(&pos, base.variant());
    let cap = base.variant().weights.mobility_cap;
    let expected =
        (mobility[0] - mobility[1]).clamp(-cap, cap) * (12 - base.variant().weights.mobility);
    assert_ne!(
        expected, 0,
        "the test position needs a mobility difference, got {mobility:?}"
    );
    assert_eq!(
        eval::evaluate(&pos, tuned.variant()) - eval::evaluate(&pos, base.variant()),
        expected
    );
}

#[test]
fn a_variant_file_can_push_passed_pawns_harder() {
    let base = variant_file::parse(PASSER, "fallback").expect("base loads");
    let tuned = variant_file::parse(&with_eval(PASSER, "passed = 30"), "fallback")
        .expect("a passed weight is accepted");
    let pos = base.start_position();

    // White's lone e4 pawn sits two rows from its start row and is unopposed, so the passed
    // term is 2 * 10 by default and 2 * 30 when tuned; every pawn here is also isolated, so
    // the constant -12 stays in both scores. Black has no pawns, so the delta is exactly 40.
    assert_eq!(eval::pawn_structure(&pos, base.variant()), 20 - 12);
    assert_eq!(eval::pawn_structure(&pos, tuned.variant()), 60 - 12);
    assert_eq!(
        eval::evaluate(&pos, tuned.variant()) - eval::evaluate(&pos, base.variant()),
        40
    );
}

#[test]
fn a_weight_of_zero_removes_its_term() {
    let base = variant_file::parse(PASSER, "fallback").expect("base loads");
    let no_passed = variant_file::parse(&with_eval(PASSER, "passed = 0"), "fallback")
        .expect("zero is a legal weight");
    let pos = base.start_position();
    // Only the passed term disappears; the isolated pawn penalty stays.
    assert_eq!(eval::pawn_structure(&pos, no_passed.variant()), -12);
    assert_eq!(
        eval::evaluate(&pos, no_passed.variant()),
        eval::evaluate(&pos, base.variant()) - 20
    );
}

#[test]
fn bad_eval_values_fail_at_load() {
    let unknown = variant_file::parse(&with_eval(BASE, "moblity = 4"), "x")
        .err()
        .expect("an unknown weight is rejected");
    assert!(unknown.contains("unknown [eval] weight"), "{unknown}");
    assert!(unknown.contains("moblity"), "{unknown}");
    // `get` and `set` must agree about what exists: the same name `set` rejects has no value,
    // rather than a silent zero that would read like a real weight.
    assert_eq!(
        EvalWeights::default().get("moblity"),
        None,
        "an unknown key must have no value"
    );
    assert_eq!(PlayWeights::default().get("moblity"), None);

    let too_big = variant_file::parse(&with_eval(BASE, "mobility = 9999"), "x")
        .err()
        .expect("an out-of-range weight is rejected");
    assert!(
        too_big.contains("mobility must be between 0 and 100"),
        "{too_big}"
    );

    let not_a_number = variant_file::parse(&with_eval(BASE, "mobility = \"fast\""), "x")
        .err()
        .expect("a string weight is rejected");
    assert!(not_a_number.contains("needs an integer"), "{not_a_number}");

    // Bigger than any integer the engine holds: rejected while parsing with the offending line
    // and value, not truncated and not a panic.
    for (text, digits) in [
        ("mobility = 99999999999999999999", "99999999999999999999"),
        ("tempo = -99999999999999999999", "-99999999999999999999"),
        ("mobility = 4 5", "4 5"),
    ] {
        let bad = variant_file::parse(&with_eval(BASE, text), "x")
            .err()
            .unwrap_or_else(|| panic!("{text} must be rejected"));
        assert!(bad.contains("line"), "the error must name the line: {bad}");
        assert!(
            bad.contains(digits),
            "the error must quote the value: {bad}"
        );
    }
    // A weight with no value at all is a malformed line, not a silent zero.
    let empty = variant_file::parse(&with_eval(BASE, "mobility ="), "x")
        .err()
        .expect("a weight without a value is rejected");
    assert!(empty.contains("expected key = value"), "{empty}");

    let duplicate = variant_file::parse(
        &format!("{BASE}\n[eval]\nmobility = 4\n[eval]\npassed = 12\n"),
        "x",
    )
    .err()
    .expect("a duplicate [eval] section is rejected");
    assert!(duplicate.contains("duplicate section"), "{duplicate}");
}

#[test]
fn fixed_depth_defaults_are_inert() {
    // "No weights supplied" has to mean exactly what the engine did before the knobs existed:
    // the built-in defaults, the same weights set again explicitly, and a file that spells
    // every weight out at its default value must all produce the same move and the same score
    // at the same depth, and that result is pinned.
    for &(name, fen, move_text, score) in SEARCHED {
        let base = rules::find(name).unwrap_or_else(|| panic!("{name} is not built in"));
        let pos = base.position(fen).expect("valid FEN");

        let mut untouched = rules::find(name).unwrap();
        let (shipped_move, shipped_score) = searched(&mut untouched, &pos, 3);
        assert_eq!(
            (shipped_move.as_str(), shipped_score),
            (move_text, score),
            "{name}: the shipped defaults changed at depth 3"
        );

        let mut explicit = rules::find(name).unwrap();
        explicit.set_weights(EvalWeights::default(), PlayWeights::default());
        assert_eq!(
            searched(&mut explicit, &pos, 3),
            (move_text.to_string(), score),
            "{name}: setting the default weights again changed the result"
        );
    }
}

#[test]
fn a_file_spelling_out_every_default_is_inert() {
    // Leaving the sections out and writing every weight at its shipped value mean the same
    // thing: no `[eval]`/`[play]` section at all keeps the defaults, and spelling them all out
    // changes neither the weights nor the move and score of a fixed-depth search.
    for text in [BASE, PASSER] {
        let rules = variant_file::parse(text, "fallback").expect("the file loads");
        assert_eq!(rules.variant().weights, EvalWeights::default());
        assert_eq!(rules.variant().play, PlayWeights::default());
    }
    let base = variant_file::parse(BASE, "fallback").expect("base loads");
    let spelled = format!(
        "{BASE}\n{}\n{}",
        eval_section(&EvalWeights::default()),
        play_section(&PlayWeights::default())
    );
    let explicit = variant_file::parse(&spelled, "fallback").expect("explicit defaults load");

    assert_eq!(explicit.variant().weights, EvalWeights::default());
    assert_eq!(explicit.variant().play, PlayWeights::default());

    let mut left = base;
    let mut right = explicit;
    let pos = left.start_position();
    assert_eq!(
        searched(&mut left, &pos, 3),
        searched(&mut right, &pos, 3),
        "explicitly writing the default weights changed the search"
    );
}

#[test]
fn every_weight_key_round_trips_through_a_variant_file() {
    // The config file is the serialisation format: a value written to it must come back as the
    // same field, at both ends of its documented range, and one step outside must be refused.
    let mut tuned = EvalWeights::default();
    for &(key, low, high) in EvalWeights::KEYS {
        assert!(
            tuned.set(key, high as i64).is_ok(),
            "{key} rejects its own maximum"
        );
        assert_eq!(
            tuned.get(key).expect("KEYS names a real weight"),
            high,
            "{key} lost its maximum"
        );
        assert!(
            tuned.set(key, high as i64 + 1).is_err(),
            "{key} accepts one above its maximum"
        );
        assert!(
            tuned.set(key, low as i64).is_ok(),
            "{key} rejects its own minimum"
        );
        assert_eq!(
            tuned.get(key).expect("KEYS names a real weight"),
            low,
            "{key} lost its minimum"
        );
        assert!(
            tuned.set(key, low as i64 - 1).is_err(),
            "{key} accepts one below its minimum"
        );
        // A value that is not the default, so the round-trip cannot pass by accident.
        let value = if low
            == EvalWeights::default()
                .get(key)
                .expect("KEYS names a real weight")
        {
            high.min(low + 1)
        } else {
            low
        };
        tuned.set(key, value as i64).expect("in range");
    }
    let text = format!("{BASE}\n{}", eval_section(&tuned));
    let parsed = variant_file::parse(&text, "fallback").expect("the tuned file loads");
    for &(key, _, _) in EvalWeights::KEYS {
        assert_eq!(
            parsed
                .variant()
                .weights
                .get(key)
                .expect("KEYS names a real weight"),
            tuned.get(key).expect("KEYS names a real weight"),
            "[eval] {key} did not survive the file round trip"
        );
    }

    let mut tuned_play = PlayWeights::default();
    for &(key, _low, high) in PlayWeights::KEYS {
        tuned_play.set(key, high as i64).expect("in range");
        assert_eq!(tuned_play.get(key).expect("KEYS names a real weight"), high);
    }
    let text = format!("{BASE}\n{}", play_section(&tuned_play));
    let parsed = variant_file::parse(&text, "fallback").expect("the tuned file loads");
    for &(key, _, _) in PlayWeights::KEYS {
        assert_eq!(
            parsed
                .variant()
                .play
                .get(key)
                .expect("KEYS names a real weight"),
            tuned_play.get(key).expect("KEYS names a real weight"),
            "[play] {key} did not survive the file round trip"
        );
    }
}

#[test]
fn atomic_and_duck_use_the_configured_eval_weights() {
    // The weights live on the variant, which is the object every rule set hands to the
    // evaluator and the search, so the rule-heavy variants cannot ignore them. Raising tempo
    // by 20 must move the static score by exactly 20 (the side to move gets it), and the
    // search's reported score has to move with it.
    for (name, fen) in [
        ("atomic", "3rk3/8/2n1b3/3p4/8/8/8/3RK3 w - - 0 1"),
        ("duckchess", "4k3/8/8/8/x7/8/8/R3K3 w - - 0 1"),
    ] {
        let mut rules = rules::find(name).unwrap_or_else(|| panic!("{name} is not built in"));
        let pos = rules.position(fen).expect("valid FEN");
        let before = eval::evaluate(&pos, rules.variant());
        let mut shipped = rules::find(name).unwrap();
        let (shipped_move, shipped_score) = searched(&mut shipped, &pos, 3);

        let mut tempo = EvalWeights::default();
        tempo
            .set("tempo", EvalWeights::default().tempo as i64 + 20)
            .expect("in range");
        rules.set_weights(tempo, PlayWeights::default());

        assert_eq!(
            eval::evaluate(&pos, rules.variant()),
            before + 20,
            "{name} did not read the tuned tempo"
        );
        let (tuned_move, tuned_score) = searched(&mut rules, &pos, 3);
        assert_ne!(
            (tuned_move.clone(), tuned_score),
            (shipped_move.clone(), shipped_score),
            "{name}: the search ignored the tuned weights (still {shipped_move} {shipped_score})"
        );
    }
}

#[test]
fn antichess_is_the_one_evaluator_that_ignores_eval_weights() {
    // Every rule set hands the standard evaluator the variant, which is why `[eval]` reaches
    // atomic, duck and the rest. Antichess replaces that evaluator with its giveaway score and
    // reads only `[play]`, so the README names it as the exception. This test pins the
    // exception: wiring the eval weights into the giveaway evaluator (or documenting one that
    // is not wired) now fails here instead of drifting.
    let base = EvalWeights::default();
    let mut tempo = base;
    tempo
        .set("tempo", base.tempo as i64 + 20)
        .expect("in range");
    let mut reached = 0;
    for mut rules in rules::builtins() {
        let name = rules.name().to_string();
        let pos = rules.start_position();
        let before = rules.evaluate(&pos);
        rules.set_weights(tempo, PlayWeights::default());
        let after = rules.evaluate(&pos);
        if name == "antichess" {
            assert_eq!(
                after, before,
                "antichess must keep its giveaway evaluator; if this now reads [eval], the \
                 README's exception is stale"
            );
            continue;
        }
        assert_eq!(after - before, 20, "{name} ignores the eval weights");
        reached += 1;
    }
    assert!(
        reached >= 10,
        "the standard evaluator must reach the built-ins, reached {reached}"
    );
}

/// Every side's kinds with `value` on the named piece.
fn named_delta(v: &Variant, name: &str, value: i32) -> [Vec<i32>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for side in Side::ALL {
        out[side.idx()] = vec![0; v.pieces[side.idx()].len()];
    }
    for (side, kind) in v.kinds_named(name) {
        out[side][kind as usize] = value;
    }
    out
}

#[test]
fn per_piece_deltas_follow_the_sign_of_the_side_that_owns_them() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let white = rules
        .position("4k3/8/8/8/8/8/8/1N2K3 w - - 0 1")
        .expect("valid FEN");
    let base = rules.evaluate(&white);
    let delta = named_delta(rules.variant(), "knight", 100);
    rules.set_piece_weights(delta, [Vec::new(), Vec::new()]);
    assert_eq!(rules.evaluate(&white), base + 100, "a white knight gains");

    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let black = rules
        .position("1n2k3/8/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let base = rules.evaluate(&black);
    let delta = named_delta(rules.variant(), "knight", 100);
    rules.set_piece_weights(delta, [Vec::new(), Vec::new()]);
    assert_eq!(rules.evaluate(&black), base - 100, "a black knight costs");
}

#[test]
fn a_piece_delta_reaches_the_search_score() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let fen = "4k3/8/8/8/8/8/8/1N2K3 w - - 0 1";
    let score = |rules: &mut Box<dyn rules::GameRules>| {
        let mut pos = rules.position(fen).expect("valid FEN");
        search::search(&mut pos, rules.as_ref(), Limits::depth(1)).score
    };
    let base = score(&mut rules);
    let delta = named_delta(rules.variant(), "knight", 150);
    rules.set_piece_weights(delta, [Vec::new(), Vec::new()]);
    assert_eq!(
        score(&mut rules),
        base + 150,
        "the search reports the weighted score"
    );
}
