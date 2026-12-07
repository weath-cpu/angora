use angora::perft::perft;
use angora::rules::{self, GameRules};

fn check(rules: &dyn GameRules, fen: &str, depth: u32, expected: u64) {
    let mut pos = rules.position(fen).expect("valid FEN");
    let nodes = perft(&mut pos, rules, depth);
    assert_eq!(nodes, expected, "perft({depth}) for {fen}");
}

/// The maintained piece and royal lists must match a fresh scan of the board.
fn check_lists(pos: &angora::Position, v: &angora::Variant, name: &str) {
    for side in angora::Side::ALL {
        let expected: Vec<angora::Sq> = pos
            .squares
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.is_empty() && p.side == side as u8)
            .map(|(sq, _)| sq as angora::Sq)
            .collect();
        assert_eq!(
            pos.piece_squares(side),
            expected.as_slice(),
            "piece list for {side:?} broke in {name}"
        );
        let royals: Vec<angora::Sq> = expected
            .iter()
            .copied()
            .filter(|&sq| {
                let p = pos.square(sq);
                v.pieces[side.idx()][p.kind as usize].royal
            })
            .collect();
        assert_eq!(
            pos.royal_squares(side),
            royals.as_slice(),
            "royal list for {side:?} broke in {name}"
        );
    }
}

#[test]
fn orthodox_start_position() {
    let rules = rules::find("orthodox").unwrap();
    check(rules.as_ref(), rules::ORTHODOX_FEN, 1, 20);
    check(rules.as_ref(), rules::ORTHODOX_FEN, 2, 400);
    check(rules.as_ref(), rules::ORTHODOX_FEN, 3, 8_902);
    check(rules.as_ref(), rules::ORTHODOX_FEN, 4, 197_281);
}

#[test]
fn orthodox_kiwipete() {
    let rules = rules::find("orthodox").unwrap();
    let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
    check(rules.as_ref(), fen, 1, 48);
    check(rules.as_ref(), fen, 2, 2_039);
    check(rules.as_ref(), fen, 3, 97_862);
}

#[test]
fn orthodox_position_3() {
    let rules = rules::find("orthodox").unwrap();
    let fen = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";
    check(rules.as_ref(), fen, 1, 14);
    check(rules.as_ref(), fen, 2, 191);
    check(rules.as_ref(), fen, 3, 2_812);
    check(rules.as_ref(), fen, 4, 43_238);
}

#[test]
fn orthodox_position_4() {
    let rules = rules::find("orthodox").unwrap();
    let fen = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
    check(rules.as_ref(), fen, 1, 6);
    check(rules.as_ref(), fen, 2, 264);
    check(rules.as_ref(), fen, 3, 9_467);
}

#[test]
fn orthodox_position_5() {
    let rules = rules::find("orthodox").unwrap();
    let fen = "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8";
    check(rules.as_ref(), fen, 1, 44);
    check(rules.as_ref(), fen, 2, 1_486);
    check(rules.as_ref(), fen, 3, 62_379);
}

#[test]
fn orthodox_promotion_heavy() {
    let rules = rules::find("orthodox").unwrap();
    let fen = "n1n5/PPPk4/8/8/8/8/4Kppp/5N1N b - - 0 1";
    check(rules.as_ref(), fen, 1, 24);
    check(rules.as_ref(), fen, 2, 496);
    check(rules.as_ref(), fen, 3, 9_483);
}

#[test]
fn all_variants_start_positions_are_legal() {
    for rules in rules::builtins() {
        let mut pos = rules.start_position();
        assert_eq!(
            rules
                .position(&pos.fen(rules.variant()))
                .unwrap()
                .fen(rules.variant()),
            pos.fen(rules.variant()),
            "FEN round trip for {}",
            rules.name()
        );
        let nodes = perft(&mut pos, rules.as_ref(), 2);
        assert!(nodes > 0, "{} has no moves", rules.name());
        // make/unmake must restore the exact FEN and hash
        let before = pos.fen(rules.variant());
        let hash = pos.hash();
        let mut moves = Vec::new();
        angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
        let v = rules.variant();
        check_lists(&pos, v, rules.name());
        for mv in moves {
            pos.make(mv, v);
            check_lists(&pos, v, rules.name());
            pos.unmake(mv, v);
            check_lists(&pos, v, rules.name());
            assert_eq!(
                pos.fen(v),
                before,
                "make/unmake round trip in {} broke FEN",
                rules.name()
            );
            assert_eq!(
                pos.hash(),
                hash,
                "make/unmake round trip in {} broke the hash",
                rules.name()
            );
        }
    }
}

#[test]
fn piece_and_royal_lists_survive_special_moves() {
    // Castling, en passant, promotions and a cannon, two plies deep.
    let cases = [
        (
            "orthodox",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        ),
        ("orthodox", "n1n5/PPPk4/8/8/8/8/4Kppp/5N1N b - - 0 1"),
        ("orthodox", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1"),
        ("cannons", "2r1k3/8/8/8/8/8/2P5/2C1K3 w - - 0 1"),
    ];
    for (name, fen) in cases {
        let rules = rules::find(name).unwrap();
        let mut pos = rules.position(fen).unwrap();
        let v = rules.variant();
        let mut moves = Vec::new();
        angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
        for mv in moves {
            pos.make(mv, v);
            check_lists(&pos, v, fen);
            let mut replies = Vec::new();
            angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut replies);
            for reply in replies {
                pos.make(reply, v);
                check_lists(&pos, v, fen);
                pos.unmake(reply, v);
                check_lists(&pos, v, fen);
            }
            pos.unmake(mv, v);
            check_lists(&pos, v, fen);
        }
    }
}

#[test]
fn hopping_cannon_needs_one_screen() {
    let rules = rules::find("cannons").unwrap();
    // White cannon c1, own pawn c2 as a screen, black rook c8: the cannon may capture it.
    let mut pos = rules
        .position("2r1k3/8/8/8/8/8/2P5/2C1K3 w - - 0 1")
        .expect("valid cannons FEN");
    let mut moves = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let quiet: Vec<String> = moves
        .iter()
        .filter(|mv| pos.geom.algebraic(mv.from()) == "c1")
        .map(|mv| pos.geom.algebraic(mv.to()))
        .collect();
    let mut quiet = quiet;
    quiet.sort();
    assert_eq!(
        quiet,
        vec!["a1", "b1", "c8", "d1"],
        "cannon moves along the rank and captures over exactly one screen"
    );

    // Two screens block the capture entirely.
    let mut pos = rules
        .position("2r1k3/8/8/8/2P5/8/2P5/2C1K3 w - - 0 1")
        .expect("valid cannons FEN");
    let mut moves = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    assert!(
        !moves
            .iter()
            .any(|mv| pos.geom.algebraic(mv.from()) == "c1" && pos.geom.algebraic(mv.to()) == "c8"),
        "two screens block the cannon (it may still move along the rank)"
    );
}

#[test]
fn betza_pieces_parse() {
    use angora::piece::{parse_atoms, AtomKind, Cap};
    assert!(parse_atoms("N").is_ok());
    assert!(parse_atoms("BN").is_ok());
    assert!(parse_atoms("QN").is_ok());
    assert!(parse_atoms("fR").is_ok());
    assert!(parse_atoms("R2").is_ok());
    assert!(parse_atoms("fW").is_ok());
    assert!(parse_atoms("Q").is_ok());
    assert!(parse_atoms("").is_err());
    assert!(parse_atoms("X").is_err());
    assert!(parse_atoms("cmR").is_err());

    // A grasshopper lands exactly one square past its screen unless a digit extends it.
    let grasshopper = parse_atoms("G").unwrap();
    assert_eq!(grasshopper.len(), 4);
    assert!(
        grasshopper
            .iter()
            .all(|a| a.kind == AtomKind::Hop && a.range == 1 && a.cap == Cap::Any),
        "plain G must be a one-square grasshopper, got {grasshopper:?}"
    );
    assert!(parse_atoms("G3").unwrap().iter().all(|a| a.range == 3));

    // A cannon slides quietly to a screen and captures over it.
    let cannon = parse_atoms("H").unwrap();
    assert_eq!(
        cannon.iter().filter(|a| a.cap == Cap::Not).count(),
        4,
        "the cannon slides quietly up to the screen"
    );
    assert_eq!(
        cannon.iter().filter(|a| a.cap == Cap::Only).count(),
        4,
        "the cannon captures over the screen"
    );
    assert!(parse_atoms("mH").unwrap().iter().all(|a| a.cap == Cap::Not));
    assert!(parse_atoms("cH")
        .unwrap()
        .iter()
        .all(|a| a.cap == Cap::Only));
}

#[test]
fn tactical_generation_matches_filtered_legal_moves() {
    use angora::movegen;

    let positions = [
        (
            "orthodox",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        ),
        ("orthodox", "8/P6k/8/8/8/8/8/K7 w - - 0 1"),
        ("cannons", "2r1k3/8/8/8/8/8/2P5/2C1K3 w - - 0 1"),
    ];
    for (name, fen) in positions {
        let rules = rules::find(name).unwrap();
        let mut pos = rules.position(fen).expect("valid FEN");
        let mut all = Vec::new();
        angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut all);
        let mut expected: Vec<_> = all
            .into_iter()
            .filter(|&mv| movegen::is_tactical(&pos, mv))
            .collect();
        let mut got = Vec::new();
        angora::movegen::generate_legal_tactical_into(&mut pos, rules.as_ref(), &mut got);
        expected.sort_unstable_by_key(|mv| mv.0);
        got.sort_unstable_by_key(|mv| mv.0);
        assert_eq!(got, expected, "tactical generation differs for {fen}");
    }
}
