use angora::eval;
use angora::rules::{self, GameRules};

fn position(fen: &str) -> (Box<dyn GameRules>, angora::Position) {
    let rules = rules::find("orthodox").unwrap();
    let pos = rules.position(fen).expect("valid FEN");
    (rules, pos)
}

#[test]
fn mobility_counts_reachable_squares() {
    let (rules, pos) = position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
    let mobility = eval::mobility(&pos, rules.variant());
    assert!(
        mobility[0] > 5,
        "the white rook has the whole board, got {mobility:?}"
    );
    assert_eq!(mobility[1], 0, "black only has a king, got {mobility:?}");

    let (rules, pos) = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    assert_eq!(
        eval::mobility(&pos, rules.variant()),
        [0, 0],
        "kings do not count for mobility"
    );
}

#[test]
fn king_safety_rewards_a_pawn_shield() {
    let (rules, shielded) = position("4k3/8/8/8/8/8/3PPP2/4K3 w - - 0 1");
    let (_, bare) = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    let shielded = eval::king_safety(&shielded, rules.variant());
    let bare = eval::king_safety(&bare, rules.variant());
    assert!(
        shielded > bare,
        "pawns in front of the king must count, got {shielded} vs {bare}"
    );
    assert!(
        bare == 0,
        "an empty board has no king safety term, got {bare}"
    );
}

#[test]
fn enemy_pawn_in_front_is_not_a_shield() {
    // A black pawn on e2 must not shelter the white king. It attacks nothing the king owns
    // (its capture-only diagonals meet empty d1 and f1), so safety equals the bare board.
    let (rules, pos) = position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1");
    let (_, bare) = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    assert_eq!(
        eval::king_safety(&pos, rules.variant()),
        eval::king_safety(&bare, rules.variant()),
        "an enemy pawn in front of the king must never count as a shield"
    );
}

#[test]
fn king_safety_punishes_enemy_pressure() {
    let (rules, pos) = position("4k3/8/8/8/8/8/1r6/4K3 w - - 0 1");
    let safety = eval::king_safety(&pos, rules.variant());
    assert!(
        safety < 0,
        "a rook next to the king must be dangerous, got {safety}"
    );
}

#[test]
fn evaluation_is_mirror_symmetric() {
    // The same position with colours swapped and the board flipped must evaluate the same for
    // the side to move.
    let (rules, white) = position("r3k3/8/8/8/8/8/8/R3K3 w - - 0 1");
    let (_, black) = position("R3K3/8/8/8/8/8/8/r3k3 b - - 0 1");
    assert_eq!(
        eval::evaluate(&white, rules.variant()),
        eval::evaluate(&black, rules.variant()),
        "evaluation must be symmetric for both colours"
    );
}

#[test]
fn doubled_pawns_are_penalised() {
    // Three white pawns, either stacked on d or spread over c, d and e, with black pawns
    // ahead on c6 and d6 (adjacent, so not isolated themselves).
    let (rules, doubled) = position("4k3/8/2pp4/8/8/3P4/2PP4/4K3 w - - 0 1");
    let (_, spread) = position("4k3/8/2pp4/8/8/8/2PPP3/4K3 w - - 0 1");
    let doubled = eval::pawn_structure(&doubled, rules.variant());
    let spread = eval::pawn_structure(&spread, rules.variant());
    assert_eq!(
        spread, 0,
        "no doubled, isolated or passed pawns here, got {spread}"
    );
    assert!(
        doubled < spread,
        "a doubled pawn must cost, got {doubled} vs {spread}"
    );
}

#[test]
fn isolated_pawns_are_penalised() {
    // The black pawns on b6 and c6 block the passed-pawn bonus, so only the isolation
    // differs: a2 and c2 stand alone, a2 and b2 have each other.
    let (rules, isolated) = position("4k3/8/1pp5/8/8/8/P1P5/4K3 w - - 0 1");
    let (_, neighbour) = position("4k3/8/1pp5/8/8/8/PP6/4K3 w - - 0 1");
    let isolated = eval::pawn_structure(&isolated, rules.variant());
    let neighbour = eval::pawn_structure(&neighbour, rules.variant());
    assert_eq!(
        neighbour, 0,
        "neighbouring pawns are neither isolated nor passed, got {neighbour}"
    );
    assert!(
        isolated < neighbour,
        "an isolated pawn must cost, got {isolated} vs {neighbour}"
    );
}

#[test]
fn passed_pawns_are_worth_more_when_ahead() {
    // No black pawn can block the white pawns, so only their advance differs.
    let (rules, near) = position("4k3/8/8/8/8/2PPP3/8/4K3 w - - 0 1");
    let (_, far) = position("4k3/8/8/2PPP3/8/8/8/4K3 w - - 0 1");
    let (_, blocked) = position("4k3/2pp4/8/2PPP3/8/8/8/4K3 w - - 0 1");
    let near = eval::pawn_structure(&near, rules.variant());
    let far = eval::pawn_structure(&far, rules.variant());
    let blocked = eval::pawn_structure(&blocked, rules.variant());
    assert_eq!(blocked, 0, "a pawn ahead blocks every pass, got {blocked}");
    assert!(
        near > blocked,
        "a passed pawn must be worth something, got {near} vs {blocked}"
    );
    assert!(
        far > near,
        "a more advanced passed pawn must be worth more, got {far} vs {near}"
    );
}

#[test]
fn pawn_structure_is_mirror_symmetric() {
    // White: pawns c2, d2 and d3 (doubled) with black pawns on c6 and e6, and the
    // same board flipped with the colours swapped, black to move.
    let (rules, white) = position("4k3/8/2p1p3/8/8/3P4/2PP4/4K3 w - - 0 1");
    let (_, black) = position("4k3/2pp4/3p4/8/8/2P1P3/8/4K3 b - - 0 1");
    assert_eq!(
        eval::pawn_structure(&white, rules.variant()),
        -eval::pawn_structure(&black, rules.variant()),
        "pawn structure must be antisymmetric when colours swap"
    );
}
