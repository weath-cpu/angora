//! Cross-variant contracts: everything here runs for every built-in rule set, so a variant
//! added later is covered without writing a new test. Rules that belong to one variant keep
//! their own tests next to it (`predator.rs`, `remorse.rs`, `drops.rs`).

use angora::movegen;
use angora::perft::{perft, perft_divide};
use angora::rules::{self, GameRules, Outcome, WinReason};
use angora::variant_file;
use angora::{search, uci, Limits, Side};

fn koth() -> Box<dyn GameRules> {
    rules::find("kingofthehill").expect("king of the hill is a built-in")
}

fn play(rules: &dyn GameRules, fen: &str, from: &str, to: &str) -> angora::Position {
    let mut pos = rules.position(fen).expect("valid FEN");
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    pos.make(angora::Move::normal(from, to), rules.variant());
    pos
}

#[test]
fn every_builtin_is_findable_by_its_own_name() {
    let names: Vec<String> = rules::builtins()
        .iter()
        .map(|r| r.name().to_string())
        .collect();
    for name in &names {
        assert_eq!(
            names.iter().filter(|n| *n == name).count(),
            1,
            "{name} is registered twice"
        );
        let found =
            rules::find(name).unwrap_or_else(|| panic!("{name} is listed but not findable"));
        assert_eq!(found.name(), name);
    }
}

#[test]
fn the_builtin_list_has_every_shipped_variant() {
    let names: Vec<String> = rules::builtins()
        .iter()
        .map(|r| r.name().to_string())
        .collect();
    for expected in [
        "orthodox",
        "capablanca",
        "petit",
        "cannons",
        "maharaja",
        "predator",
        "remorse",
        "crazyhouse",
        "kingofthehill",
        "atomic",
        "duckchess",
        "threecheck",
        "horde",
        "chess960",
        "berolina",
        "antichess",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "{expected} is missing from the built-ins: {names:?}"
        );
    }
}

#[test]
fn perft_zero_is_one_in_every_variant() {
    for rules in rules::builtins() {
        let mut pos = rules.start_position();
        assert_eq!(
            perft(&mut pos, rules.as_ref(), 0),
            1,
            "{} perft(0)",
            rules.name()
        );
    }
}

#[test]
fn perft_one_matches_the_legal_move_list_in_every_variant() {
    for rules in rules::builtins() {
        let mut pos = rules.start_position();
        let mut moves = Vec::new();
        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
        assert!(!moves.is_empty(), "{} has no legal moves", rules.name());
        assert_eq!(
            perft(&mut pos, rules.as_ref(), 1),
            moves.len() as u64,
            "{} perft(1) disagrees with the legal move list",
            rules.name()
        );
    }
}

#[test]
fn perft_equals_the_sum_of_its_divide_in_every_variant() {
    for rules in rules::builtins() {
        let mut pos = rules.start_position();
        for depth in 1..=3 {
            let total = perft(&mut pos, rules.as_ref(), depth);
            let children = perft_divide(&mut pos, rules.as_ref(), depth);
            let sum: u64 = children.iter().map(|(_, nodes)| nodes).sum();
            assert_eq!(
                total,
                sum,
                "{} perft({depth}) disagrees with its own divide",
                rules.name()
            );
            assert!(
                children.iter().all(|(_, nodes)| *nodes > 0),
                "{} perft_divide produced an empty child at depth {depth}",
                rules.name()
            );
        }
    }
}

#[test]
fn king_of_the_hill_wins_by_reaching_the_middle() {
    let rules = koth();
    let pos = rules
        .position("7k/8/8/8/2K5/8/8/8 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(rules.outcome(&pos), None, "no royal is in the middle yet");

    let pos = play(rules.as_ref(), "7k/8/8/8/2K5/8/8/8 w - - 0 1", "c4", "d4");
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Center,
        })
    );
}

#[test]
fn capturing_the_maharaja_ends_the_game() {
    // Maharaja is one queen-knight royal against a full army, so the royal-capture rule is
    // the whole win condition: Black takes the maharaja and the game is over.
    let rules = rules::find("maharaja").expect("maharaja is a built-in");
    let mut pos = rules
        .position("4k3/8/8/8/r3M3/8/8/8 b - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        pos.royal_squares(Side::White),
        &[pos.geom.parse_sq("e4").expect("e4")],
        "the maharaja is White's only royal"
    );
    assert!(
        movegen::in_check(&pos, Side::Black, rules.variant()),
        "the maharaja attacks the black king down the e-file"
    );
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let (from, to) = (
        pos.geom.parse_sq("a4").expect("a4"),
        pos.geom.parse_sq("e4").expect("e4"),
    );
    let capture = moves
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to)
        .expect("the rook may take the maharaja");
    pos.make(capture, rules.variant());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::Black,
            reason: WinReason::KingCaptured,
        }),
        "capturing the only royal wins the game"
    );
}

#[test]
fn king_of_the_hill_keeps_orthodox_movegen_and_mate() {
    let rules = koth();
    let mut start = rules.start_position();
    assert_eq!(
        perft(&mut start, rules.as_ref(), 3),
        8_902,
        "a rules-only variant must not change move generation"
    );

    let mut mate = rules
        .position("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        rules.outcome(&mate),
        None,
        "the mate has not been played yet"
    );
    let from = mate.geom.parse_sq("a1").expect("a1");
    let to = mate.geom.parse_sq("a8").expect("a8");
    mate.make(angora::Move::normal(from, to), rules.variant());
    assert_eq!(
        rules.outcome(&mate),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Checkmate,
        }),
        "checkmate still ends the game"
    );
}

/// A variant file may weight a piece the engine has never heard of, by the name the file gave
/// it. This is the end-to-end check that no piece name is hard-coded in the weight path.
#[test]
fn a_custom_piece_carries_its_own_weights() {
    let file = r#"
[variant]
name = "griffin"
start_fen = "4k3/8/8/8/8/8/4P3/1G2K3 w - - 0 1"

[board]
width = 8
height = 8

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.pawn]
betza = "P"

[pieces.griffin]
symbol = "g"
betza = "BN"
value = 750
"#;
    let plain = variant_file::parse(file, "griffin.toml").expect("the variant parses");
    let start = plain.start_position();
    let base = plain.evaluate(&start);
    let mut copy = start.clone();
    let best = search::search(&mut copy, plain.as_ref(), Limits::depth(1))
        .best
        .expect("a legal move");
    assert_eq!(
        uci::move_text(&start, plain.variant(), best),
        "b1e4",
        "the griffin is the shipped choice"
    );

    let tuned_file =
        format!("{file}\n[eval.pieces]\ngriffin = 100\n[play.pieces]\ngriffin = -500\n");
    let tuned =
        variant_file::parse(&tuned_file, "griffin.toml").expect("the weighted variant parses");
    assert_eq!(
        tuned.evaluate(&start),
        base + 100,
        "the eval delta is named after the custom piece"
    );
    let (side, kind) = tuned.variant().kinds_named("griffin")[0];
    assert_eq!(tuned.variant().play_piece_bonus[side][kind as usize], -500);
    let mut copy = start.clone();
    let best = search::search(&mut copy, tuned.as_ref(), Limits::depth(1))
        .best
        .expect("a legal move");
    assert_eq!(
        uci::move_text(&start, tuned.variant(), best),
        "e2e3",
        "the negative play weight moves the custom piece off the root"
    );
}
