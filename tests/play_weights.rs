//! Play weights: the "make it do that kind of move more often" knobs.
//!
//! A variant file's `[play]` section sets centipawn bonuses for a capture, a promotion, a
//! castle or a pawn push. Unlike the `[eval]` weights they are not part of the static score:
//! the search adds them to the value of a root move, so a configured weight changes which
//! kind of move the engine chooses. These tests pin that down three ways — the bonus is
//! computed exactly, a seeded experiment shows the observed frequency really moves in every
//! built-in variant, and a file's `[play]` section is validated instead of being ignored.

use angora::eval::{self, EvalWeights, PlayWeights};
use angora::rules::{self, GameRules};
use angora::variant_file;
use angora::{movegen, search, uci, Limits, Move, Position, Side, Variant};

/// A deterministic xorshift, so the seeded probe positions never move between runs.
fn rand(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Seeded random-walk positions from a variant's start position: one every `every` plies.
fn seeded_positions(rules: &dyn GameRules, seed: u64, plies: usize, every: usize) -> Vec<Position> {
    let mut state = seed;
    let mut pos = rules.start_position();
    let mut out = Vec::new();
    let mut moves = Vec::new();
    for ply in 0..plies {
        moves.clear();
        movegen::generate_legal_into(&mut pos, rules, &mut moves);
        if moves.is_empty() {
            break;
        }
        if ply % every == 0 {
            out.push(pos.clone());
        }
        let mv = moves[(rand(&mut state) % moves.len() as u64) as usize];
        pos.make(mv, rules.variant());
        if rules.outcome(&pos).is_some() {
            break;
        }
    }
    out
}

fn find(rules: &dyn GameRules, pos: &Position, text: &str) -> Move {
    let mut legal = Vec::new();
    movegen::generate_legal_into(&mut pos.clone(), rules, &mut legal);
    uci::parse_move(rules.variant(), pos, &legal, text)
        .unwrap_or_else(|| panic!("{text} is legal in {}", pos.fen(rules.variant())))
}

fn is_capture(pos: &Position, mv: Move) -> bool {
    !mv.is_drop()
        && !mv.is_state_change()
        && !mv.is_castle()
        && (mv.is_en_passant() || !pos.square(mv.to()).is_empty())
}

fn is_pawn_push(pos: &Position, v: &Variant, mv: Move) -> bool {
    if mv.is_drop() || mv.is_state_change() || mv.is_castle() || mv.is_promotion() {
        return false;
    }
    let moved = pos.square(mv.from());
    !moved.is_empty() && v.pawn_kinds[moved.side as usize] == Some(moved.kind)
}

/// A piece that is neither a pawn nor royal leaves the mover's own back rank.
fn is_develop(pos: &Position, v: &Variant, mv: Move) -> bool {
    if mv.is_drop() || mv.is_state_change() || mv.is_castle() || mv.is_promotion() {
        return false;
    }
    let moved = pos.square(mv.from());
    let back_rank = if pos.turn == Side::White {
        0
    } else {
        pos.geom.h - 1
    };
    !moved.is_empty()
        && moved.side == pos.turn as u8
        && v.pawn_kinds[moved.side as usize] != Some(moved.kind)
        && !v.piece(moved.side(), moved.kind).royal
        && pos.geom.xy(mv.from()).1 == back_rank
}

/// Does the move leave the side that just moved checking its opponent?
fn gives_check(pos: &Position, rules: &dyn GameRules, mv: Move) -> bool {
    let v = rules.variant();
    let mut after = pos.clone();
    after.make(mv, v);
    let check = movegen::in_check(&after, pos.turn.flip(), v);
    after.unmake(mv, v);
    check
}

/// The engine's move and score for `pos` under `play`, at depth one.
fn best_and_score(
    rules: &mut Box<dyn GameRules>,
    pos: &Position,
    play: PlayWeights,
) -> (Move, i32) {
    rules.set_weights(EvalWeights::default(), play);
    let mut copy = pos.clone();
    let result = search::search(&mut copy, rules.as_ref(), Limits::depth(1));
    (result.best.expect("a legal move"), result.score)
}

fn chosen(rules: &mut Box<dyn GameRules>, pos: &Position, play: PlayWeights) -> Move {
    best_and_score(rules, pos, play).0
}

/// Every built-in variant with a fixed seed for its probe walk. The list is length-checked
/// against `rules::builtins()`, so a new variant cannot skip the experiment.
const SEEDS: &[(&str, u64)] = &[
    ("orthodox", 11),
    ("capablanca", 12),
    ("petit", 13),
    ("cannons", 14),
    ("maharaja", 15),
    ("predator", 16),
    ("remorse", 17),
    ("crazyhouse", 18),
    ("kingofthehill", 19),
    ("atomic", 20),
    ("duckchess", 21),
    ("threecheck", 23),
    ("horde", 24),
    ("chess960", 25),
    ("berolina", 26),
    ("antichess", 22),
];

#[test]
fn a_capture_weight_shifts_capture_frequency_in_every_built_in() {
    assert_eq!(
        SEEDS.len(),
        rules::builtins().len(),
        "the seeded experiment must cover every built-in variant"
    );
    let greedy = PlayWeights {
        capture: 400,
        ..PlayWeights::default()
    };
    let mut baseline = 0;
    let mut tuned = 0;
    let mut probes = 0;
    let mut covered = 0;
    for &(name, seed) in SEEDS {
        let mut rules = rules::find(name).unwrap_or_else(|| panic!("{name} is not a built-in"));
        let positions = seeded_positions(rules.as_ref(), seed, 160, 8);
        assert!(
            positions.len() >= 5,
            "{name} produced only {} probe positions",
            positions.len()
        );
        let mut base_captures = 0;
        let mut tuned_captures = 0;
        let mut choices = 0;
        for pos in &positions {
            let mut legal = Vec::new();
            movegen::generate_legal_into(&mut pos.clone(), rules.as_ref(), &mut legal);
            let captures = legal.iter().filter(|mv| is_capture(pos, **mv)).count();
            if captures == 0 || captures == legal.len() {
                // Nothing to choose: no capture is available, or every legal move captures. A
                // compulsory-capture variant (antichess) has no room for this knob, and a
                // position without a capture cannot show it either.
                continue;
            }
            choices += 1;
            if is_capture(pos, chosen(&mut rules, pos, PlayWeights::default())) {
                base_captures += 1;
            }
            if is_capture(pos, chosen(&mut rules, pos, greedy)) {
                tuned_captures += 1;
            }
        }
        if choices == 0 {
            println!(
                "{name}: every probe either forces or forbids a capture; the knob cannot apply"
            );
            continue;
        }
        covered += 1;
        // A sample with no capture chosen at all could hide an ignored weight: the weight
        // would have nothing to move, and every comparison would be 0 against 0.
        assert!(
            tuned_captures > 0,
            "{name}: the weighted run never chose a capture, so the sample proves nothing"
        );
        assert!(
            tuned_captures > base_captures,
            "{name}: the capture weight must shift the seeded frequency ({base_captures} -> {tuned_captures})"
        );
        baseline += base_captures;
        tuned += tuned_captures;
        probes += choices;
    }
    assert!(
        covered >= 8,
        "the capture experiment must reach most built-ins, reached {covered}"
    );
    println!("capture: {baseline} -> {tuned} of {probes} sampled positions");
    assert!(
        tuned > baseline,
        "pooled capture frequency did not move: {baseline} -> {tuned} of {probes}"
    );
    assert!(
        tuned - baseline >= 20,
        "the shift is too small to be evidence: {baseline} -> {tuned} of {probes}"
    );
}

#[test]
fn every_play_weight_is_read_by_the_search() {
    let mut rules = rules::find("orthodox").unwrap();
    let only = |capture, promotion, castle, pawn_push| PlayWeights {
        capture,
        promotion,
        castle,
        pawn_push,
        ..PlayWeights::default()
    };

    // A rook can take a defended pawn, which is bad by material; the shipped engine declines
    // it and a capture weight takes it.
    let sacrifice = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let quiet = chosen(&mut rules, &sacrifice, PlayWeights::default());
    assert!(
        !is_capture(&sacrifice, quiet),
        "the baseline declines the sacrifice"
    );
    let greedy = chosen(&mut rules, &sacrifice, only(500, 0, 0, 0));
    assert!(
        is_capture(&sacrifice, greedy),
        "a capture weight takes the pawn"
    );

    // Castling is legal, but the rook's eighth-rank move scores better; the castle weight
    // flips the choice.
    let ready = rules
        .position("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1")
        .expect("valid FEN");
    let rook_move = chosen(&mut rules, &ready, PlayWeights::default());
    assert!(!rook_move.is_castle(), "the baseline does not castle");
    let castles = chosen(&mut rules, &ready, only(0, 0, 500, 0));
    assert!(castles.is_castle(), "a castle weight castles");

    // A pawn push competes with an active rook; the push weight prefers the pawn.
    let pushing = rules
        .position("4k3/8/8/8/8/8/4P3/R3K3 w - - 0 1")
        .expect("valid FEN");
    let active = chosen(&mut rules, &pushing, PlayWeights::default());
    assert!(
        !is_pawn_push(&pushing, rules.variant(), active),
        "the baseline prefers the rook"
    );
    let pushed = chosen(&mut rules, &pushing, only(0, 0, 0, 500));
    assert!(
        is_pawn_push(&pushing, rules.variant(), pushed),
        "a pawn-push weight pushes the pawn"
    );

    // Promoting is already best here, so the weight cannot change the move; it still has to
    // be read, which shows up as exactly the configured bonus in the reported score.
    let promoting = rules
        .position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let (base_move, base_score) = best_and_score(&mut rules, &promoting, PlayWeights::default());
    let (tuned_move, tuned_score) = best_and_score(&mut rules, &promoting, only(0, 500, 0, 0));
    assert!(base_move.is_promotion(), "the baseline promotes");
    assert_eq!(tuned_move, base_move, "the promotion is best either way");
    assert_eq!(
        tuned_score - base_score,
        500,
        "the reported score carries exactly the promotion weight"
    );
}

#[test]
fn the_bonus_matches_the_configured_weight_exactly() {
    let mut rules = rules::find("orthodox").unwrap();
    let tuned_play = PlayWeights {
        capture: 40,
        promotion: 60,
        castle: 30,
        pawn_push: 20,
        develop: 50,
        check: 70,
        sacrifice: 90,
        trade: 0,
    };

    let mut start = rules.start_position();
    let push = find(rules.as_ref(), &start, "e2e4");
    assert_eq!(
        eval::play_bonus(&mut start.clone(), rules.as_ref(), push),
        0,
        "the shipped weights are neutral"
    );
    rules.set_weights(EvalWeights::default(), tuned_play);
    assert_eq!(eval::play_bonus(&mut start, rules.as_ref(), push), 20);
    let knight = find(rules.as_ref(), &start, "g1f3");
    assert_eq!(
        eval::play_bonus(&mut start, rules.as_ref(), knight),
        50,
        "a knight leaving its back rank earns the develop weight"
    );

    // A pawn capture is both a capture and a pawn push, and it wins material, so it is no
    // sacrifice.
    let mut pawns = rules
        .position("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let capture = find(rules.as_ref(), &pawns, "e4d5");
    assert_eq!(
        eval::play_bonus(&mut pawns, rules.as_ref(), capture),
        40 + 20
    );

    let mut ready = rules
        .position("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1")
        .expect("valid FEN");
    let castle = find(rules.as_ref(), &ready, "e1g1");
    assert_eq!(eval::play_bonus(&mut ready, rules.as_ref(), castle), 30);

    // A promotion earns the promotion weight, not the pawn-push or develop one, so the knobs
    // stay independent. The new queen on a8 checks the king on e8, so the check weight applies
    // too, and a promotion that captures earns the capture weight as well.
    let mut promoting = rules
        .position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let promotion = find(rules.as_ref(), &promoting, "a7a8q");
    assert_eq!(
        eval::play_bonus(&mut promoting, rules.as_ref(), promotion),
        60 + 70
    );
    let mut promoting_capture = rules
        .position("1r2k3/P7/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let with_capture = find(rules.as_ref(), &promoting_capture, "a7b8q");
    assert_eq!(
        eval::play_bonus(&mut promoting_capture, rules.as_ref(), with_capture),
        40 + 60 + 70
    );

    // A check from off the back rank is not development, so it earns the check weight alone.
    let mut attacking = rules
        .position("4k3/8/8/1N6/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let check = find(rules.as_ref(), &attacking, "b5c7");
    assert!(
        gives_check(&attacking, rules.as_ref(), check),
        "b5c7 is a check"
    );
    assert_eq!(
        eval::play_bonus(&mut attacking, rules.as_ref(), check),
        70,
        "a knight check from off the back rank earns only the check weight"
    );

    // A capture that loses material is both a capture and a sacrifice.
    let mut losing = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let exchange = find(rules.as_ref(), &losing, "d1d5");
    assert!(
        angora::see::see(&losing, rules.variant(), exchange) < 0,
        "d1d5 loses the exchange to c6d5"
    );
    assert_eq!(
        eval::play_bonus(&mut losing, rules.as_ref(), exchange),
        40 + 90,
        "a losing capture earns the capture and sacrifice weights"
    );

    // The same arithmetic with every weight negated: a negative value is a penalty, not a
    // clamp to zero and not an absolute value, for every one of the seven keys.
    rules.set_weights(
        EvalWeights::default(),
        PlayWeights {
            capture: -40,
            promotion: -60,
            castle: -30,
            pawn_push: -20,
            develop: -50,
            check: -70,
            sacrifice: -90,
            trade: 0,
        },
    );
    assert_eq!(
        eval::play_bonus(&mut start, rules.as_ref(), push),
        -20,
        "a negative pawn_push penalises the push"
    );
    assert_eq!(
        eval::play_bonus(&mut start, rules.as_ref(), knight),
        -50,
        "a negative develop penalises the piece move"
    );
    assert_eq!(
        eval::play_bonus(&mut pawns, rules.as_ref(), capture),
        -40 - 20,
        "a negative capture and pawn_push both penalise a pawn capture"
    );
    assert_eq!(
        eval::play_bonus(&mut ready, rules.as_ref(), castle),
        -30,
        "a negative castle penalises the castle"
    );
    assert_eq!(
        eval::play_bonus(&mut promoting, rules.as_ref(), promotion),
        -60 - 70,
        "a negative promotion and check both penalise the promoting check"
    );
    assert_eq!(
        eval::play_bonus(&mut promoting_capture, rules.as_ref(), with_capture),
        -40 - 60 - 70,
        "a negative capture, promotion and check all apply"
    );
    assert_eq!(
        eval::play_bonus(&mut attacking, rules.as_ref(), check),
        -70,
        "a negative check penalises the check"
    );
    assert_eq!(
        eval::play_bonus(&mut losing, rules.as_ref(), exchange),
        -40 - 90,
        "a negative capture and sacrifice both penalise the losing capture"
    );
}

#[test]
fn style_weights_change_the_opening_the_checks_and_the_sacrifices() {
    let mut rules = rules::find("orthodox").unwrap();

    // A knight and a pawn can both move; the shipped engine pushes the pawn, and a develop
    // weight brings the knight out instead.
    let opening = rules
        .position("4k3/8/8/8/8/8/4P3/1N2K3 w - - 0 1")
        .expect("valid FEN");
    let plain = chosen(&mut rules, &opening, PlayWeights::default());
    assert!(
        !is_develop(&opening, rules.variant(), plain),
        "the baseline does not develop: {}",
        text(&opening, rules.variant(), plain)
    );
    let developed = chosen(
        &mut rules,
        &opening,
        PlayWeights {
            develop: 500,
            ..PlayWeights::default()
        },
    );
    assert!(
        is_develop(&opening, rules.variant(), developed),
        "a develop weight brings a piece out: {}",
        text(&opening, rules.variant(), developed)
    );

    // A free pawn and a knight check compete; the shipped engine takes the pawn and a check
    // weight plays the check instead.
    let attacking = rules
        .position("4k3/8/8/1N6/8/8/4p3/4K3 w - - 0 1")
        .expect("valid FEN");
    let plain = chosen(&mut rules, &attacking, PlayWeights::default());
    assert!(
        !gives_check(&attacking, rules.as_ref(), plain),
        "the baseline does not check: {}",
        text(&attacking, rules.variant(), plain)
    );
    let checking = chosen(
        &mut rules,
        &attacking,
        PlayWeights {
            check: 500,
            ..PlayWeights::default()
        },
    );
    assert!(
        gives_check(&attacking, rules.as_ref(), checking),
        "a check weight plays the check: {}",
        text(&attacking, rules.variant(), checking)
    );

    // A rook can take a pawn that a pawn defends. That loses material, so the shipped engine
    // declines it and the sacrifice weight alone takes it.
    let defended = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let quiet = chosen(&mut rules, &defended, PlayWeights::default());
    assert!(
        !is_capture(&defended, quiet),
        "the baseline declines the defended pawn"
    );
    let grabs = chosen(
        &mut rules,
        &defended,
        PlayWeights {
            sacrifice: 500,
            ..PlayWeights::default()
        },
    );
    assert!(
        is_capture(&defended, grabs),
        "a sacrifice weight takes the defended pawn: {}",
        text(&defended, rules.variant(), grabs)
    );

    // A negative weight pushes the other way: the capture weight reversed refuses the free
    // pawn the shipped engine takes.
    let free = rules
        .position("4k3/8/8/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let takes = chosen(&mut rules, &free, PlayWeights::default());
    let avoids = chosen(
        &mut rules,
        &free,
        PlayWeights {
            capture: -500,
            ..PlayWeights::default()
        },
    );
    assert!(
        is_capture(&free, takes) && !is_capture(&free, avoids),
        "a negative capture weight declines the capture: {} then {}",
        text(&free, rules.variant(), takes),
        text(&free, rules.variant(), avoids)
    );
}

#[test]
fn a_negative_play_weight_pushes_its_kind_of_move_down() {
    let mut rules = rules::find("orthodox").unwrap();

    // pawn_push: the shipped engine takes the double step; -500 holds the pawn back.
    let pushing = rules
        .position("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    let pushed = chosen(&mut rules, &pushing, PlayWeights::default());
    assert!(
        is_pawn_push(&pushing, rules.variant(), pushed),
        "the baseline pushes the pawn: {}",
        text(&pushing, rules.variant(), pushed)
    );
    let held = chosen(
        &mut rules,
        &pushing,
        PlayWeights {
            pawn_push: -500,
            ..PlayWeights::default()
        },
    );
    assert!(
        !is_pawn_push(&pushing, rules.variant(), held),
        "a negative pawn_push holds the pawn back: {}",
        text(&pushing, rules.variant(), held)
    );

    // develop: the baseline brings the knight out; -500 keeps it home.
    let home = rules
        .position("4k3/8/8/8/8/8/8/1N2K3 w - - 0 1")
        .expect("valid FEN");
    let out = chosen(&mut rules, &home, PlayWeights::default());
    assert!(
        is_develop(&home, rules.variant(), out),
        "the baseline develops: {}",
        text(&home, rules.variant(), out)
    );
    let kept = chosen(
        &mut rules,
        &home,
        PlayWeights {
            develop: -500,
            ..PlayWeights::default()
        },
    );
    assert!(
        !is_develop(&home, rules.variant(), kept),
        "a negative develop weight keeps the piece home: {}",
        text(&home, rules.variant(), kept)
    );

    // check: the baseline plays the knight check; -500 avoids it.
    let attacking = rules
        .position("4k3/8/8/1N6/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let checking = chosen(&mut rules, &attacking, PlayWeights::default());
    assert!(
        gives_check(&attacking, rules.as_ref(), checking),
        "the baseline checks: {}",
        text(&attacking, rules.variant(), checking)
    );
    let quiet = chosen(
        &mut rules,
        &attacking,
        PlayWeights {
            check: -500,
            ..PlayWeights::default()
        },
    );
    assert!(
        !gives_check(&attacking, rules.as_ref(), quiet),
        "a negative check weight avoids the check: {}",
        text(&attacking, rules.variant(), quiet)
    );

    // castle: +500 plays the castle, -500 does not. The two runs differ only in the sign.
    let ready = rules
        .position("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1")
        .expect("valid FEN");
    let wanted = chosen(
        &mut rules,
        &ready,
        PlayWeights {
            castle: 500,
            ..PlayWeights::default()
        },
    );
    assert!(
        wanted.is_castle(),
        "a positive castle weight plays the castle: {}",
        text(&ready, rules.variant(), wanted)
    );
    let refused = chosen(
        &mut rules,
        &ready,
        PlayWeights {
            castle: -500,
            ..PlayWeights::default()
        },
    );
    assert!(
        !refused.is_castle(),
        "a negative castle weight declines it: {}",
        text(&ready, rules.variant(), refused)
    );

    // sacrifice: the capture bonus alone takes the defended pawn; -sacrifice cancels it, so the
    // knob is what pushes the losing capture down.
    let defended = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let grabs = chosen(
        &mut rules,
        &defended,
        PlayWeights {
            capture: 400,
            ..PlayWeights::default()
        },
    );
    assert!(
        is_capture(&defended, grabs),
        "the capture bonus takes the defended pawn: {}",
        text(&defended, rules.variant(), grabs)
    );
    let declines = chosen(
        &mut rules,
        &defended,
        PlayWeights {
            capture: 400,
            sacrifice: -400,
            ..PlayWeights::default()
        },
    );
    assert!(
        !is_capture(&defended, declines),
        "a negative sacrifice refuses the losing capture: {}",
        text(&defended, rules.variant(), declines)
    );

    // promotion: the promotion is best either way, and the weight moves its reported score by
    // exactly the weight in both directions, so a sign error cannot hide behind the move.
    let promoting = rules
        .position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let (plain, plain_score) = best_and_score(&mut rules, &promoting, PlayWeights::default());
    assert!(plain.is_promotion(), "the baseline promotes");
    let (down, down_score) = best_and_score(
        &mut rules,
        &promoting,
        PlayWeights {
            promotion: -500,
            ..PlayWeights::default()
        },
    );
    assert!(down.is_promotion(), "the promotion is still best");
    assert_eq!(
        down_score,
        plain_score - 500,
        "-500 must lower the promotion's score by exactly 500"
    );
    let (_, up_score) = best_and_score(
        &mut rules,
        &promoting,
        PlayWeights {
            promotion: 500,
            ..PlayWeights::default()
        },
    );
    assert_eq!(
        up_score,
        plain_score + 500,
        "+500 must raise it by exactly 500"
    );
}

#[test]
fn a_promotion_weight_changes_which_move_the_search_picks() {
    let mut rules = rules::find("orthodox").unwrap();
    // The pawn on a7 can promote on a8, but the black king on b7 takes the new piece at once;
    // a king move keeps the pawn, so the shipped search declines the promotion.
    let hanging = rules
        .position("8/Pk6/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let plain = chosen(&mut rules, &hanging, PlayWeights::default());
    assert!(
        !plain.is_promotion(),
        "the baseline declines a promotion the king captures: {}",
        text(&hanging, rules.variant(), plain)
    );
    let promoting = chosen(
        &mut rules,
        &hanging,
        PlayWeights {
            promotion: 500,
            ..PlayWeights::default()
        },
    );
    assert!(
        promoting.is_promotion(),
        "a promotion weight plays the promotion: {}",
        text(&hanging, rules.variant(), promoting)
    );
}

/// Move text for an assertion message.
fn text(pos: &Position, v: &Variant, mv: Move) -> String {
    angora::uci::move_text(pos, v, mv)
}

/// The engine's move at a fixed depth under `play`, through the real search.
fn deeper(rules: &mut Box<dyn GameRules>, pos: &Position, play: PlayWeights, depth: u32) -> Move {
    rules.set_weights(EvalWeights::default(), play);
    let mut copy = pos.clone();
    search::search(&mut copy, rules.as_ref(), Limits::depth(depth))
        .best
        .expect("a legal move")
}

#[test]
fn play_weights_shape_the_opening_at_depth_four() {
    let mut rules = rules::find("orthodox").unwrap();
    let start = rules.start_position();
    let develops = PlayWeights {
        develop: 400,
        pawn_push: -400,
        ..PlayWeights::default()
    };
    let pushes = PlayWeights {
        pawn_push: 400,
        develop: -400,
        ..PlayWeights::default()
    };

    let default_move = deeper(&mut rules, &start, PlayWeights::default(), 4);
    let develop_move = deeper(&mut rules, &start, develops, 4);
    let push_move = deeper(&mut rules, &start, pushes, 4);

    assert!(
        is_develop(&start, rules.variant(), develop_move),
        "a develop profile must bring a piece out at depth four, got {}",
        text(&start, rules.variant(), develop_move)
    );
    assert!(
        is_pawn_push(&start, rules.variant(), push_move),
        "a pawn-push profile must push a pawn at depth four, got {}",
        text(&start, rules.variant(), push_move)
    );
    assert_ne!(
        develop_move, push_move,
        "the two opening profiles must shape different first moves"
    );
    assert_ne!(
        develop_move,
        default_move,
        "the develop profile must differ from the default search ({} then {})",
        text(&start, rules.variant(), default_move),
        text(&start, rules.variant(), develop_move)
    );
}

#[test]
fn a_sacrifice_and_check_profile_play_the_sharp_move_at_depth_three() {
    let mut rules = rules::find("orthodox").unwrap();

    // A rook can take a pawn that a pawn defends; the deep search declines the loss and a
    // capture-plus-sacrifice profile accepts it.
    let defended = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let quiet = deeper(&mut rules, &defended, PlayWeights::default(), 3);
    assert!(
        !is_capture(&defended, quiet),
        "the depth-three default declines the defended pawn, got {}",
        text(&defended, rules.variant(), quiet)
    );
    let sharp = deeper(
        &mut rules,
        &defended,
        PlayWeights {
            capture: 500,
            sacrifice: 500,
            ..PlayWeights::default()
        },
        3,
    );
    assert!(
        is_capture(&defended, sharp),
        "the sacrifice profile takes the defended pawn at depth three, got {}",
        text(&defended, rules.variant(), sharp)
    );

    // A free pawn and a knight check compete; the depth-three default takes the pawn and a
    // check profile plays the check.
    let attacking = rules
        .position("4k3/8/8/1N6/8/8/4p3/4K3 w - - 0 1")
        .expect("valid FEN");
    let plain = deeper(&mut rules, &attacking, PlayWeights::default(), 3);
    assert!(
        !gives_check(&attacking, rules.as_ref(), plain),
        "the depth-three default does not check, got {}",
        text(&attacking, rules.variant(), plain)
    );
    let checking = deeper(
        &mut rules,
        &attacking,
        PlayWeights {
            check: 500,
            ..PlayWeights::default()
        },
        3,
    );
    assert!(
        gives_check(&attacking, rules.as_ref(), checking),
        "the check profile plays the check at depth three, got {}",
        text(&attacking, rules.variant(), checking)
    );
}

#[test]
fn zero_weights_leave_the_search_alone() {
    // The zero path returns before any make/unmake or SEE, so a search with the shipped
    // weights must be the search the depth-six pin and the golden scores describe: nothing
    // here sets a weight and the reported score is the plain evaluation of the best line.
    let rules = rules::find("orthodox").unwrap();
    let pos = rules.start_position();
    let mut copy = pos.clone();
    let result = search::search(&mut copy, rules.as_ref(), Limits::depth(4));
    let start = rules.start_position();
    assert_eq!(
        eval::play_bonus(
            &mut start.clone(),
            rules.as_ref(),
            result.best.expect("a move")
        ),
        0,
        "the shipped weights add no bonus at all"
    );
    let mut explicit = rules::find("orthodox").unwrap();
    explicit.set_weights(EvalWeights::default(), PlayWeights::default());
    let mut copy = pos.clone();
    let again = search::search(&mut copy, explicit.as_ref(), Limits::depth(4));
    assert_eq!(
        (result.best, result.score, result.nodes),
        (again.best, again.score, again.nodes),
        "setting the defaults again must not change the search"
    );
}

#[test]
fn a_file_without_piece_rows_keeps_the_default_search() {
    // A variant file with no `[play.pieces]` section must leave both piece tables empty and
    // search exactly like the default empty tables. This is the pre-piece-weight path: the
    // best move, score, depth, node count and PV must all be identical.
    let plain = variant_file::parse(FILE, "fallback").expect("the file loads");
    assert!(
        plain
            .variant()
            .play_piece_bonus
            .iter()
            .all(|table| table.is_empty()),
        "no [play.pieces] section means no play table"
    );
    assert!(
        plain
            .variant()
            .eval_piece_delta
            .iter()
            .all(|table| table.is_empty()),
        "no [eval.pieces] section means no eval table"
    );

    let start = plain.start_position();
    let mut copy = start.clone();
    let base = search::search(&mut copy, plain.as_ref(), Limits::depth(4));

    let mut explicit = variant_file::parse(FILE, "fallback").expect("the file loads");
    explicit.set_piece_weights([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
    let mut copy = start.clone();
    let default = search::search(&mut copy, explicit.as_ref(), Limits::depth(4));

    let best = base.best.expect("a legal move");
    assert_eq!(
        (base.best, base.score, base.depth, base.nodes, base.pv),
        (
            default.best,
            default.score,
            default.depth,
            default.nodes,
            default.pv
        ),
        "a file with no piece rows must search exactly like the default tables"
    );

    let mut probe = start.clone();
    assert_eq!(
        eval::play_bonus(&mut probe, plain.as_ref(), best),
        0,
        "a file with no piece row must add no play bonus"
    );
    assert_eq!(
        probe.fen(plain.variant()),
        start.fen(plain.variant()),
        "the play-bonus fast path must not touch the position"
    );
}

#[test]
fn every_builtin_starts_neutral_and_honours_new_weights() {
    let eval_weights = EvalWeights {
        tempo: 33,
        ..EvalWeights::default()
    };
    let play_weights = PlayWeights {
        capture: 111,
        castle: 7,
        ..PlayWeights::default()
    };
    for mut rules in rules::builtins() {
        let name = rules.name().to_string();
        assert_eq!(
            rules.variant().weights,
            EvalWeights::default(),
            "{name} must ship with the default evaluation weights"
        );
        assert_eq!(
            rules.variant().play,
            PlayWeights::default(),
            "{name} must ship with neutral play weights"
        );
        rules.set_weights(eval_weights, play_weights);
        assert_eq!(
            rules.variant().weights,
            eval_weights,
            "{name} ignores the evaluation weights"
        );
        assert_eq!(
            rules.variant().play,
            play_weights,
            "{name} ignores the play weights"
        );
    }
}

/// A small file-defined variant whose position lets a pawn push compete with a rook move.
const FILE: &str = r#"
[variant]
name = "playful"
start_fen = "4k3/8/8/8/8/8/4P3/R3K3 w - - 0 1"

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

[pieces.pawn]
betza = "P"
value = 100
"#;

fn with_play(section: &str) -> String {
    format!("{FILE}\n[play]\n{section}\n")
}

#[test]
fn a_variant_file_sets_play_weights_and_the_engine_follows_them() {
    let plain = angora::variant_file::parse(FILE, "fallback").expect("the file loads");
    assert_eq!(
        plain.variant().play,
        PlayWeights::default(),
        "no [play] section means neutral play"
    );

    let tuned = angora::variant_file::parse(&with_play("pawn_push = 400"), "fallback")
        .expect("a play weight is accepted");
    assert_eq!(tuned.variant().play.pawn_push, 400);
    assert_eq!(
        tuned.variant().play.capture,
        PlayWeights::default().capture,
        "setting one play weight must leave the others alone"
    );

    // The same position, the same engine: the file's weight changes what it plays.
    let start = tuned.start_position();
    let mut plain = plain;
    let mut tuned = tuned;
    let plain_play = plain.variant().play;
    let quiet = chosen(&mut plain, &start, plain_play);
    assert!(
        !is_pawn_push(&start, plain.variant(), quiet),
        "the unweighted file prefers the rook"
    );
    let tuned_play = tuned.variant().play;
    let pushed = chosen(&mut tuned, &start, tuned_play);
    assert!(
        is_pawn_push(&start, tuned.variant(), pushed),
        "the file's pawn_push weight must reach the search"
    );
}

#[test]
fn bad_play_values_fail_at_load() {
    let unknown = angora::variant_file::parse(&with_play("capure = 4"), "x")
        .err()
        .expect("an unknown play weight is rejected");
    assert!(unknown.contains("unknown [play] weight"), "{unknown}");
    assert!(unknown.contains("capure"), "{unknown}");

    let too_big = angora::variant_file::parse(&with_play("capture = 900"), "x")
        .err()
        .expect("an out-of-range play weight is rejected");
    assert!(
        too_big.contains("capture must be between -500 and 500"),
        "{too_big}"
    );

    let too_small = angora::variant_file::parse(&with_play("castle = -501"), "x")
        .err()
        .expect("an out-of-range play weight is rejected");
    assert!(
        too_small.contains("castle must be between -500 and 500"),
        "{too_small}"
    );

    // A negative weight pushes a kind of move down instead of up, so it is in range.
    let negative = angora::variant_file::parse(&with_play("castle = -500"), "x")
        .expect("a negative play weight is accepted");
    assert_eq!(negative.variant().play.castle, -500);

    let not_a_number = angora::variant_file::parse(&with_play("pawn_push = \"often\""), "x")
        .err()
        .expect("a string play weight is rejected");
    assert!(not_a_number.contains("needs an integer"), "{not_a_number}");

    // An integer too large for the engine's type is a load error, not an overflow.
    let huge = angora::variant_file::parse(&with_play("capture = 99999999999999999999"), "x")
        .err()
        .expect("an oversized play weight is rejected");
    assert!(huge.contains("line"), "{huge}");
    assert!(huge.contains("99999999999999999999"), "{huge}");

    let duplicate = angora::variant_file::parse(
        &format!("{FILE}\n[play]\ncapture = 4\n[play]\ncastle = 12\n"),
        "x",
    )
    .err()
    .expect("a duplicate [play] section is rejected");
    assert!(duplicate.contains("duplicate section"), "{duplicate}");
}

#[test]
fn variant_file_piece_rows_validate_like_play_keys() {
    for (section, key) in [
        ("[play.pieces]\npawn = 501\n", "pawn"),
        ("[eval.pieces]\nrook = -501\n", "rook"),
    ] {
        let text = format!("{FILE}\n{section}");
        let err = variant_file::parse(&text, "x")
            .err()
            .expect("the row is out of range");
        assert!(err.contains("line "), "{err}");
        assert!(
            err.contains(&format!("{key} must be between -500 and 500")),
            "{err}"
        );
    }

    let text = format!("{FILE}\n[play.pieces]\npawn = 1\nPawn = 2\n");
    let err = variant_file::parse(&text, "x")
        .err()
        .expect("one name in two cases is one piece");
    assert!(err.contains("duplicate piece weight"), "{err}");

    let text = format!("{FILE}\n[play.pieces]\ngriffin = 1\n");
    let err = variant_file::parse(&text, "x")
        .err()
        .expect("griffin is not in the file");
    assert!(err.contains("unknown piece \"griffin\""), "{err}");
    assert!(
        err.contains("[play.pieces]") && err.contains("line "),
        "{err}"
    );
}

/// One of the three non-capture play knobs and the positions that make its move available.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Knob {
    Promotion,
    Castle,
    PawnPush,
}

impl Knob {
    fn name(self) -> &'static str {
        match self {
            Knob::Promotion => "promotion",
            Knob::Castle => "castle",
            Knob::PawnPush => "pawn_push",
        }
    }

    /// The same weights with only this knob turned up.
    fn weights(self) -> PlayWeights {
        match self {
            Knob::Promotion => PlayWeights {
                promotion: 500,
                ..PlayWeights::default()
            },
            Knob::Castle => PlayWeights {
                castle: 500,
                ..PlayWeights::default()
            },
            Knob::PawnPush => PlayWeights {
                pawn_push: 500,
                ..PlayWeights::default()
            },
        }
    }

    fn is(self, pos: &Position, v: &Variant, mv: Move) -> bool {
        match self {
            Knob::Promotion => mv.is_promotion(),
            Knob::Castle => mv.is_castle(),
            Knob::PawnPush => is_pawn_push(pos, v, mv),
        }
    }

    /// Probe positions where the move is available, built from the variant's own pieces: the
    /// samples are seeded (which pawn file, which side) but never invented square by square.
    fn samples(self, rules: &dyn GameRules, seed: u64) -> Vec<Position> {
        match self {
            Knob::Promotion => promotion_samples(rules, seed),
            Knob::Castle => castle_samples(rules),
            Knob::PawnPush => pawn_push_samples(rules, seed),
        }
    }
}

/// A FEN for `v`'s board holding only `keep`, with `side` to move and `rights` as the castling
/// field. Each kept piece is `(file, rank, side, kind)`, ranks counted from the mover's side.
fn sparse_fen(v: &Variant, keep: &[(u8, u8, Side, u8)], side: Side, rights: &str) -> String {
    let mut rows = Vec::new();
    for y in (0..v.height).rev() {
        let mut row = String::new();
        let mut empty = 0;
        for x in 0..v.width {
            match keep
                .iter()
                .find(|(kx, ky, _, _)| *kx == x && *ky == y)
                .copied()
            {
                Some((_, _, s, kind)) => {
                    if empty > 0 {
                        row.push_str(&empty.to_string());
                        empty = 0;
                    }
                    let sym = v.piece(s, kind).sym;
                    row.push(if s == Side::White {
                        sym.to_ascii_uppercase()
                    } else {
                        sym
                    });
                }
                None => empty += 1,
            }
        }
        if empty > 0 {
            row.push_str(&empty.to_string());
        }
        rows.push(row);
    }
    let turn = if side == Side::White { 'w' } else { 'b' };
    format!("{} {turn} {rights} - 0 1", rows.join("/"))
}

/// The squares of `side`'s pawns on the rank they start on, in a seeded order.
fn pawn_files(rules: &dyn GameRules, side: Side, seed: u64) -> Vec<u8> {
    let v = rules.variant();
    let start = rules.start_position();
    let geo = v.geom();
    let Some(pawn) = v.pawn_kinds[side.idx()] else {
        return Vec::new();
    };
    let row = v.pawn_start_rows[side.idx()];
    let mut files: Vec<u8> = (0..v.width)
        .filter(|x| {
            let piece = start.square(geo.sq(*x, row));
            piece.kind == pawn && piece.side() == side
        })
        .collect();
    if !files.is_empty() {
        let shift = (seed % files.len() as u64) as usize;
        files.rotate_left(shift);
    }
    files
}

/// A royal square of `side` in the start position, and the piece kind standing there.
fn royal_start(rules: &dyn GameRules, side: Side) -> Option<(u8, u8, u8)> {
    let v = rules.variant();
    let geo = v.geom();
    let start = rules.start_position();
    let sq = *start.royal_squares(side).first()?;
    let (x, y) = geo.xy(sq);
    Some((x, y, start.square(sq).kind))
}

/// Positions where a pawn is one step from promoting and the new piece is lost at once: the
/// enemy king stands beside the promotion square. The shipped weights decline the promotion
/// and a promotion weight plays it.
fn promotion_samples(rules: &dyn GameRules, seed: u64) -> Vec<Position> {
    let v = rules.variant();
    let mut out = Vec::new();
    for side in [Side::White, Side::Black] {
        let Some(pawn) = v.pawn_kinds[side.idx()] else {
            continue;
        };
        let (pawn_y, promo_y) = if side == Side::White {
            (v.height - 2, v.height - 1)
        } else {
            (1, 0)
        };
        let Some((mx, my, mking)) = royal_start(rules, side) else {
            continue;
        };
        let files = pawn_files(rules, side, seed);
        for &file in files.iter().take(2) {
            // The enemy king must be able to take the promoted piece on (file, promo_y).
            let enemy = [(file.wrapping_add(1), pawn_y), (file + 1, promo_y)]
                .into_iter()
                .chain([(file, pawn_y + 1)])
                .find(|(x, y)| *x < v.width && *y < v.height && *x != file && (*x, *y) != (mx, my));
            let Some((ex, ey)) = enemy else { continue };
            let Some(eking) = royal_start(rules, side.flip()) else {
                continue;
            };
            let keep = [
                (mx, my, side, mking),
                (ex, ey, side.flip(), eking.2),
                (file, pawn_y, side, pawn),
            ];
            let fen = sparse_fen(v, &keep, side, "-");
            let Ok(pos) = rules.position(&fen) else {
                continue;
            };
            out.push(pos);
        }
    }
    out.retain(|pos| has_knob_move(rules, pos, Knob::Promotion));
    out
}

/// Positions where a side may castle but the shipped engine would rather develop: the mover
/// keeps its king, its rooks and the rights the variant's specs name, the enemy keeps only its
/// king, so an open file gives a rook move a check to compete with.
fn castle_samples(rules: &dyn GameRules) -> Vec<Position> {
    let v = rules.variant();
    let geo = v.geom();
    let start = rules.start_position();
    let mut out: Vec<Position> = Vec::new();
    for side in [Side::White, Side::Black] {
        let mut keep: Vec<(u8, u8, Side, u8)> = Vec::new();
        let mut rights = String::new();
        for spec in v.castlings.iter().filter(|spec| spec.side == side) {
            for sq in [spec.king_from, spec.rook_from] {
                let piece = start.square(sq);
                if piece.is_empty() {
                    continue;
                }
                let (x, y) = geo.xy(sq);
                if !keep.iter().any(|(kx, ky, _, _)| *kx == x && *ky == y) {
                    keep.push((x, y, piece.side(), piece.kind));
                }
            }
            let (rx, _) = geo.xy(spec.rook_from);
            let letter = if rx + 1 == v.width {
                'k'
            } else if rx == 0 {
                'q'
            } else {
                (b'a' + rx) as char
            };
            let letter = if side == Side::White {
                letter.to_ascii_uppercase()
            } else {
                letter
            };
            if !rights.contains(letter) {
                rights.push(letter);
            }
        }
        if keep.is_empty() || rights.is_empty() {
            continue;
        }
        let Some((ex, ey, eking)) = royal_start(rules, side.flip()) else {
            continue;
        };
        let enemy_squares = [(ex, ey), (0, 0), (v.width - 1, 0)];
        for (ex, ey) in enemy_squares {
            if keep.iter().any(|(kx, ky, _, _)| *kx == ex && *ky == ey) {
                continue;
            }
            let mut board = keep.clone();
            board.push((ex, ey, side.flip(), eking));
            let fen = sparse_fen(v, &board, side, &rights);
            let Ok(pos) = rules.position(&fen) else {
                continue;
            };
            if movegen::in_check(&pos, side.flip(), v) {
                continue;
            }
            if out.iter().any(|seen| seen.fen(v) == pos.fen(v)) {
                continue;
            }
            out.push(pos);
        }
    }
    out.retain(|pos| has_knob_move(rules, pos, Knob::Castle));
    out
}

/// Positions where a pawn push competes with a developed piece: the kings and one pawn on its
/// start square, plus the side's first mobile piece on its own start square.
fn pawn_push_samples(rules: &dyn GameRules, seed: u64) -> Vec<Position> {
    let v = rules.variant();
    let geo = v.geom();
    let start = rules.start_position();
    let mut out = Vec::new();
    for side in [Side::White, Side::Black] {
        let Some(pawn) = v.pawn_kinds[side.idx()] else {
            continue;
        };
        let Some((mx, my, mking)) = royal_start(rules, side) else {
            continue;
        };
        let Some((ex, ey, eking)) = royal_start(rules, side.flip()) else {
            continue;
        };
        let rival = start.piece_squares(side).iter().copied().find(|sq| {
            let piece = start.square(*sq);
            piece.kind != pawn
                && !v.piece(side, piece.kind).royal
                && !v.piece(side, piece.kind).atoms.is_empty()
                && Some(piece.kind) != v.duck_kind
        });
        let Some(rival) = rival else { continue };
        let (rx, ry) = geo.xy(rival);
        let rival_kind = start.square(rival).kind;
        let row = v.pawn_start_rows[side.idx()];
        for &file in pawn_files(rules, side, seed).iter().take(3) {
            let keep = [
                (mx, my, side, mking),
                (ex, ey, side.flip(), eking),
                (file, row, side, pawn),
                (rx, ry, side, rival_kind),
            ];
            let fen = sparse_fen(v, &keep, side, "-");
            let Ok(pos) = rules.position(&fen) else {
                continue;
            };
            out.push(pos);
        }
    }
    out.retain(|pos| has_knob_move(rules, pos, Knob::PawnPush));
    out
}

/// Is a legal move of the knob's kind available in `pos`?
fn has_knob_move(rules: &dyn GameRules, pos: &Position, knob: Knob) -> bool {
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos.clone(), rules, &mut moves);
    moves.iter().any(|mv| knob.is(pos, rules.variant(), *mv))
}

#[test]
fn the_promotion_castle_and_pawn_push_knobs_shift_their_frequency() {
    assert_eq!(
        SEEDS.len(),
        rules::builtins().len(),
        "the seeded experiment must cover every built-in variant"
    );
    let mut pooled: Vec<(Knob, usize, usize, usize, Vec<&str>)> = Vec::new();
    for knob in [Knob::Promotion, Knob::Castle, Knob::PawnPush] {
        pooled.push((knob, 0, 0, 0, Vec::new()));
    }
    for &(name, seed) in SEEDS {
        let mut rules = rules::find(name).unwrap_or_else(|| panic!("{name} is not a built-in"));
        for knob in [Knob::Promotion, Knob::Castle, Knob::PawnPush] {
            let samples = knob.samples(rules.as_ref(), seed);
            if samples.is_empty() {
                continue;
            }
            let mut base = 0;
            let mut tuned = 0;
            for pos in &samples {
                let plain = chosen(&mut rules, pos, PlayWeights::default());
                let v = rules.variant().clone();
                if knob.is(pos, &v, plain) {
                    base += 1;
                }
                let weighted = chosen(&mut rules, pos, knob.weights());
                let v = rules.variant().clone();
                if knob.is(pos, &v, weighted) {
                    tuned += 1;
                }
            }
            let entry = pooled
                .iter_mut()
                .find(|(k, _, _, _, _)| *k == knob)
                .expect("every knob is tracked");
            entry.1 += base;
            entry.2 += tuned;
            entry.3 += samples.len();
            entry.4.push(name);
            assert!(
                tuned > 0,
                "{name}: the {} weight never chose its move, so its sample proves nothing",
                knob.name()
            );
        }
    }
    for (knob, base, tuned, probes, variants) in pooled {
        println!(
            "{}: {base} -> {tuned} of {probes} sampled positions over {} variants",
            knob.name(),
            variants.len()
        );
        assert!(
            variants.len() >= 3,
            "only {} variant(s) can express the {} knob: {variants:?}",
            variants.len(),
            knob.name()
        );
        assert!(
            tuned > base,
            "the {} weight did not shift the seeded frequency: {base} -> {tuned} of {probes}",
            knob.name()
        );
    }
}

/// One side's kinds with `value` on the named piece, so a piece is weighted by name rather
/// than by square or by a hard-coded index.
fn piece_bonus(v: &Variant, name: &str, value: i32) -> [Vec<i32>; 2] {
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
fn a_favourite_piece_weight_moves_the_root_choice() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let pos = rules
        .position("4k3/8/8/8/8/8/4P3/1N2K3 w - - 0 1")
        .expect("valid FEN");
    let mv = chosen(&mut rules, &pos, PlayWeights::default());
    assert_eq!(
        uci::move_text(&pos, rules.variant(), mv),
        "e2e4",
        "the shipped engine develops the pawn"
    );

    let bonus = piece_bonus(rules.variant(), "knight", 400);
    rules.set_piece_weights([Vec::new(), Vec::new()], bonus);
    let mv = chosen(&mut rules, &pos, PlayWeights::default());
    assert_eq!(
        uci::move_text(&pos, rules.variant(), mv),
        "b1c3",
        "a piece weight moves the piece it names"
    );

    // The same knob pointed the other way avoids the knight instead.
    let quiet = rules
        .position("4k3/8/8/8/8/8/8/1N2K3 w - - 0 1")
        .expect("valid FEN");
    let mv = chosen(&mut rules, &quiet, PlayWeights::default());
    assert_eq!(
        uci::move_text(&quiet, rules.variant(), mv),
        "b1c3",
        "the knight move is the shipped choice here"
    );
    let penalty = piece_bonus(rules.variant(), "knight", -500);
    rules.set_piece_weights([Vec::new(), Vec::new()], penalty);
    let mv = chosen(&mut rules, &quiet, PlayWeights::default());
    assert_eq!(
        uci::move_text(&quiet, rules.variant(), mv),
        "e1d1",
        "a negative piece weight is a penalty"
    );
}

#[test]
fn a_piece_bonus_is_added_to_the_capture_bonus() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let pos = rules
        .position("4k3/8/8/3p4/5N2/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let capture = find(rules.as_ref(), &pos, "f4d5");
    assert!(is_capture(&pos, capture));
    rules.set_weights(
        EvalWeights::default(),
        PlayWeights {
            capture: 40,
            ..PlayWeights::default()
        },
    );
    assert_eq!(
        eval::play_bonus(&mut pos.clone(), rules.as_ref(), capture),
        40
    );

    rules.set_piece_weights(
        [Vec::new(), Vec::new()],
        piece_bonus(rules.variant(), "knight", 70),
    );
    assert_eq!(
        eval::play_bonus(&mut pos.clone(), rules.as_ref(), capture),
        110,
        "the capture and the piece are separate terms"
    );
    let king = find(rules.as_ref(), &pos, "e1d1");
    assert_eq!(
        eval::play_bonus(&mut pos.clone(), rules.as_ref(), king),
        0,
        "a piece with no weight pays nothing"
    );
}

#[test]
fn trade_seeks_even_captures_and_still_allows_winning_ones() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    // White can take a pawn that a pawn recaptures: an even trade, and the shipped choice.
    let even = rules
        .position("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let text = |rules: &mut Box<dyn GameRules>, play| {
        let mv = chosen(rules, &even, play);
        uci::move_text(&even, rules.variant(), mv)
    };
    assert_eq!(text(&mut rules, PlayWeights::default()), "e4d5");
    let take = PlayWeights {
        trade: 400,
        ..PlayWeights::default()
    };
    assert_eq!(text(&mut rules, take), "e4d5");
    let avoid = PlayWeights {
        trade: -400,
        ..PlayWeights::default()
    };
    assert_eq!(
        text(&mut rules, avoid),
        "e4e5",
        "a negative trade avoids it"
    );

    // A free rook is a winning capture, not a trade, so the same weight keeps taking it.
    let free = rules
        .position("4k3/8/8/3r4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let mv = chosen(&mut rules, &free, avoid);
    assert_eq!(uci::move_text(&free, rules.variant(), mv), "d1d5");
}

#[test]
fn trade_and_sacrifice_pay_different_see_signs() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let play = PlayWeights {
        trade: 300,
        sacrifice: 200,
        ..PlayWeights::default()
    };
    rules.set_weights(EvalWeights::default(), play);

    let even = rules
        .position("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let even_mv = find(rules.as_ref(), &even, "e4d5");
    assert_eq!(
        eval::play_bonus(&mut even.clone(), rules.as_ref(), even_mv),
        300
    );

    let losing = rules
        .position("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let losing_mv = find(rules.as_ref(), &losing, "d1d5");
    assert_eq!(
        eval::play_bonus(&mut losing.clone(), rules.as_ref(), losing_mv),
        200,
        "a losing capture pays sacrifice, never trade"
    );
}
