//! Three-check: orthodox chess where giving check three times wins.
//!
//! The variant adds one piece of position state — a per-side check count — so the tests are
//! about that state rather than about move generation: a checking move counts for the giver
//! only, the third check ends the game (even when it is also mate), the count is part of the
//! hash and the FEN, and unmake restores it. Move generation itself must stay orthodox, which
//! the perft numbers pin.

use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules, Outcome, WinReason};
use angora::search::{self, Limits};
use angora::{Move, Position, Side};

fn three() -> Box<dyn GameRules> {
    rules::find("threecheck").expect("three-check is a built-in")
}

fn legal(rules: &dyn GameRules, pos: &mut Position) -> Vec<Move> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    moves
}

/// Play `from` to `to` and return the move that was made.
fn play(rules: &dyn GameRules, pos: &mut Position, from: &str, to: &str) -> Move {
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    let mv = legal(rules, &mut pos.clone())
        .into_iter()
        .find(|mv| mv.from() == from && mv.to() == to)
        .unwrap_or_else(|| panic!("{from} -> {to} is not legal here"));
    pos.make(mv, rules.variant());
    mv
}

#[test]
fn a_check_counts_for_the_giver_only() {
    let rules = three();
    // A lone rook on a1 can check the black king on e8 along the eighth rank.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 0 0")
        .expect("a counting FEN");
    assert_eq!(pos.checks(Side::White), 0);
    assert_eq!(pos.checks(Side::Black), 0);

    play(rules.as_ref(), &mut pos, "a1", "a8");
    assert_eq!(pos.checks(Side::White), 1, "the checking move counts");
    assert_eq!(pos.checks(Side::Black), 0, "the checked side earns nothing");
    assert_eq!(
        rules.outcome(&pos),
        None,
        "one check is not a win in three-check"
    );

    // Black's own count is independent: a rook check from black changes only black's.
    let mut reply = rules
        .position("4K3/8/8/8/8/8/8/r3k3 b - - 0 1 0 0")
        .expect("a counting FEN");
    play(rules.as_ref(), &mut reply, "a1", "a8");
    assert_eq!(reply.checks(Side::Black), 1);
    assert_eq!(reply.checks(Side::White), 0);
}

#[test]
fn a_move_that_does_not_check_does_not_count() {
    let rules = three();
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 0 0")
        .expect("a counting FEN");
    play(rules.as_ref(), &mut pos, "a1", "a2");
    play(rules.as_ref(), &mut pos, "e8", "d8");
    assert_eq!(pos.checks(Side::White), 0);
    assert_eq!(pos.checks(Side::Black), 0);
}

#[test]
fn the_third_check_wins() {
    let rules = three();
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 2 0")
        .expect("a counting FEN");
    assert_eq!(pos.checks(Side::White), 2);
    assert_eq!(rules.outcome(&pos), None, "two checks do not win");

    play(rules.as_ref(), &mut pos, "a1", "a8");
    assert_eq!(pos.checks(Side::White), 3);
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::ThreeCheck,
        })
    );

    // And the losing side reads its own count, so a FEN can resume a decided game.
    let won = rules
        .position("R3k3/8/8/8/8/8/8/4K3 b - - 1 1 3 2")
        .expect("a counting FEN");
    assert_eq!(
        rules.outcome(&won),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::ThreeCheck,
        })
    );
}

#[test]
fn a_third_check_that_is_also_mate_reports_the_check_win() {
    let rules = three();
    // Qe8 is mate in orthodox chess; white already has two checks, so the same move is also
    // the third check. The count is what won, and the winner is the same side either way.
    let mut pos = rules
        .position("6k1/5ppp/8/8/8/8/8/4Q1K1 w - - 0 1 2 0")
        .expect("a counting FEN");
    play(rules.as_ref(), &mut pos, "e1", "e8");
    assert_eq!(pos.checks(Side::White), 3);
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::ThreeCheck,
        }),
        "the check count takes precedence over the mate it also delivers"
    );
}

#[test]
fn the_count_is_part_of_the_position_hash() {
    let rules = three();
    let zero = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 0 0")
        .unwrap();
    let two = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 2 0")
        .unwrap();
    assert_ne!(
        zero.hash(),
        two.hash(),
        "the same board with a different count is a different position"
    );
    assert_eq!(
        zero.hash(),
        rules
            .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 0 0")
            .unwrap()
            .hash()
    );
}

#[test]
fn unmake_restores_the_count_and_the_hash() {
    let rules = three();
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 2 0")
        .unwrap();
    let hash = pos.hash();
    let mv = play(rules.as_ref(), &mut pos, "a1", "a8");
    assert_eq!(pos.checks(Side::White), 3);
    assert_ne!(pos.hash(), hash);

    pos.unmake(mv, rules.variant());
    assert_eq!(pos.checks(Side::White), 2, "unmake restores the count");
    assert_eq!(pos.hash(), hash, "and with it the hash");
}

#[test]
fn the_count_round_trips_through_the_fen() {
    let rules = three();
    let pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 1 2")
        .unwrap();
    let fen = pos.fen(rules.variant());
    assert!(
        fen.ends_with(" 1 2"),
        "the count is the trailing FEN field: {fen}"
    );
    let back = rules.position(&fen).expect("the written FEN reloads");
    assert_eq!(back.checks(Side::White), 1);
    assert_eq!(back.checks(Side::Black), 2);
    assert_eq!(back.hash(), pos.hash());

    // A six-field FEN is still accepted and starts both counts at zero.
    let plain = rules.position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
    assert_eq!(plain.checks(Side::White), 0);
    assert_eq!(plain.checks(Side::Black), 0);
}

#[test]
fn a_bad_check_count_is_refused() {
    let rules = three();
    let too_many = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 4 0")
        .expect_err("a count past the target is refused");
    assert!(too_many.contains("wins at 3"), "{too_many}");

    let half = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 1")
        .expect_err("one count field is refused");
    assert!(half.contains("both sides"), "{half}");

    let not_a_number = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1 x 0")
        .expect_err("a non-numeric count is refused");
    assert!(not_a_number.contains("check count"), "{not_a_number}");
}

#[test]
fn move_generation_stays_orthodox() {
    let rules = three();
    let mut pos = rules.start_position();
    assert_eq!(
        pos.fen(rules.variant()),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 0 0",
        "the start position carries two zero counts"
    );
    // Counting checks must not change which moves exist.
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 20);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 400);
    assert_eq!(perft(&mut pos, rules.as_ref(), 3), 8_902);
}

#[test]
fn a_self_play_game_counts_checks_and_stops_at_an_outcome() {
    let rules = three();
    let mut pos = rules.start_position();
    let mut highest = 0u8;
    for _ in 0..300 {
        let Some(outcome) = rules.outcome(&pos) else {
            let best = search::search(&mut pos, rules.as_ref(), Limits::depth(2))
                .best
                .expect("a legal position has a legal move");
            pos.make(best, rules.variant());
            for side in Side::ALL {
                assert!(
                    pos.checks(side) <= 3,
                    "a count never passes the target: {side} has {}",
                    pos.checks(side)
                );
                highest = highest.max(pos.checks(side));
            }
            continue;
        };
        if let Outcome::Win {
            winner,
            reason: WinReason::ThreeCheck,
        } = outcome
        {
            assert_eq!(
                pos.checks(winner),
                3,
                "a three-check win needs three checks"
            );
        }
        assert!(
            highest >= 1,
            "a whole three-check game without a single check is not this variant"
        );
        return;
    }
    panic!("the self-play game did not reach an outcome in 300 plies");
}
