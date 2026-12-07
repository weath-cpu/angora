use angora::rules;
use angora::see::see;

fn exchange(fen: &str, from: &str, to: &str) -> i32 {
    exchange_in("orthodox", fen, from, to)
}

fn exchange_in(variant: &str, fen: &str, from: &str, to: &str) -> i32 {
    let rules = rules::find(variant).unwrap();
    let mut pos = rules.position(fen).expect("valid FEN");
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    let mv = legal
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to)
        .unwrap_or_else(|| panic!("{from}{to} is not a legal move in {fen}"));
    see(&pos, rules.variant(), mv)
}

#[test]
fn free_capture_wins_the_piece() {
    // Rook takes an undefended rook: nothing can recapture on h1.
    assert_eq!(exchange("4k3/8/8/8/8/K7/8/R6r w - - 0 1", "a1", "h1"), 500);
}

#[test]
fn even_trade_is_zero() {
    // Pawn takes pawn, recaptured by a pawn: no material changes hands.
    assert_eq!(
        exchange("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1", "e4", "d5"),
        0
    );
}

#[test]
fn losing_capture_is_negative() {
    // Queen takes a pawn defended by a pawn: 100 for the pawn, 900 for the queen.
    assert_eq!(
        exchange("4k3/8/2p5/3p4/3Q4/8/8/4K3 w - - 0 1", "d4", "d5"),
        -800
    );
}

#[test]
fn x_ray_attacker_is_seen() {
    // Rook takes a defended pawn; after the pawn recaptures, the queen behind the rook on the
    // d-file joins the exchange, so the capture loses less than a naive count would think.
    // 100 (pawn) - 500 (rook) + 100 (pawn) = -300.
    assert_eq!(
        exchange("4k3/8/2p5/3p4/8/8/3R4/3QK3 w - - 0 1", "d2", "d5"),
        -300
    );
}

#[test]
fn en_passant_capture_wins_the_pawn() {
    // White pawn e5 takes the black pawn on d5 en passant; nothing recaptures on d6.
    assert_eq!(
        exchange("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5", "d6"),
        100
    );
}

#[test]
fn promotion_capture_counts_the_new_piece() {
    // Pawn a7 takes the rook on b8 and promotes to a queen: 500 + 900 - 100, no recapture.
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules
        .position("1r2k3/P7/8/8/8/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    let queen = rules
        .variant()
        .find_kind(angora::Side::White, 'q')
        .expect("orthodox has a queen");
    let b8 = pos.geom.parse_sq("b8").unwrap();
    let mv = legal
        .iter()
        .copied()
        .find(|mv| mv.is_promotion() && mv.promo() == queen && mv.to() == b8)
        .expect("a7b8q is legal");
    assert_eq!(see(&pos, rules.variant(), mv), 1300);
}

#[test]
fn quiet_moves_have_no_exchange_value() {
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.start_position();
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    let e2 = pos.geom.parse_sq("e2").unwrap();
    let e4 = pos.geom.parse_sq("e4").unwrap();
    let mv = legal
        .iter()
        .copied()
        .find(|mv| mv.from() == e2 && mv.to() == e4)
        .expect("e2e4 is legal");
    assert_eq!(see(&pos, rules.variant(), mv), 0);
}

#[test]
fn discovered_hopper_pin_does_not_recapture() {
    // Cannons. White plays Bxf3, taking a cannon. Black's g4 pawn recaptures the bishop,
    // and the white rook on e3 would recapture the pawn on f3, except that leaving the
    // e-file makes the e2 pawn the cannon's screen and exposes the e1 king to the cannon
    // on e8. The old eight-line slider pin detector missed the hopper, counted the rook,
    // and scored the exchange +120; without that illegal recapture it is 350 - 330 = 20.
    assert_eq!(
        exchange_in(
            "cannons",
            "k3c3/8/8/8/6p1/4Rc2/4P1B1/4K3 w - - 0 1",
            "g2",
            "f3"
        ),
        20
    );
}

#[test]
fn discovered_hopper_pin_works_for_black_too() {
    // The colour mirror of the test above: ...Bxc6, bxc6, and the black rook on d6 may not
    // leave the d-file because the white cannon on d1 would then check the d8 king through
    // the d7 pawn. 350 - 330 = 20, not +120.
    assert_eq!(
        exchange_in(
            "cannons",
            "3k4/1b1p4/2Cr4/1P6/8/8/8/3C3K b - - 0 1",
            "b7",
            "c6"
        ),
        20
    );
}

#[test]
fn pinned_piece_does_not_recapture() {
    // White pawn e4 takes the black pawn on d5, black pawn c6 recaptures and the white rook
    // d2 would recapture, but the rook is pinned by the bishop on a5 (a5-b4-c3-d2-e1), so
    // the exchange ends: 100 - 100 = 0.
    assert_eq!(
        exchange("k7/8/2p5/b2p4/4P3/8/3R4/4K3 w - - 0 1", "e4", "d5"),
        0
    );
    // The same board with a knight on a5 (no pin) and with a black pawn b4 screening the
    // bishop: the rook recaptures, so the capture wins a pawn.
    assert_eq!(
        exchange("k7/8/2p5/n2p4/4P3/8/3R4/4K3 w - - 0 1", "e4", "d5"),
        100
    );
    assert_eq!(
        exchange("k7/8/2p5/b2p4/1p2P3/8/3R4/4K3 w - - 0 1", "e4", "d5"),
        100
    );
}
