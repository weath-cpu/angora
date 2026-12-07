use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules};
use angora::{Position, Side};

fn hand_fen() -> &'static str {
    "4k3/8/8/8/8/8/8/4K3 w - - 0 1 Q"
}

fn play(pos: &mut Position, rules: &dyn GameRules, text: &str) {
    let mut legal = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut legal);
    let mv = angora::uci::parse_move(rules.variant(), pos, &legal, text)
        .unwrap_or_else(|| panic!("{text} is not legal in {}", pos.fen(rules.variant())));
    pos.make(mv, rules.variant());
}

#[test]
fn a_hand_round_trips_through_fen_and_hash() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let pos = rules.position(hand_fen()).expect("valid hand FEN");
    let v = rules.variant();

    let queen = v.find_kind(Side::White, 'q').expect("queen kind");
    assert_eq!(pos.hand_count(Side::White, queen), 1);
    assert_eq!(pos.fen(v), hand_fen());
    assert_eq!(
        Position::from_fen(&pos.fen(v), v).unwrap().hash(),
        pos.hash()
    );
    let empty_hand = rules
        .position("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        .expect("empty hand");
    assert_ne!(
        empty_hand.hash(),
        pos.hash(),
        "the hand must be part of the position hash"
    );

    // Both colours can hold pieces, and the pocket keeps white before black.
    let both = rules
        .position("4k3/8/8/8/8/8/8/4K3 w - - 0 1 Qn")
        .expect("both hands");
    assert_eq!(both.fen(v), "4k3/8/8/8/8/8/8/4K3 w - - 0 1 Qn");
    assert_eq!(
        Position::from_fen(&both.fen(v), v).unwrap().hash(),
        both.hash()
    );

    // A non-drop variant rejects a pocket instead of silently ignoring it.
    let orthodox = rules::find("orthodox").unwrap();
    assert!(orthodox
        .position("4k3/8/8/8/8/8/8/4K3 w - - 0 1 Q")
        .is_err());
}

#[test]
fn canonical_fens_round_trip_but_trailing_fields_are_rejected() {
    let orthodox = rules::find("orthodox").expect("orthodox");
    let start = orthodox.start_position();
    let canonical = start.fen(orthodox.variant());
    let parsed = orthodox.position(&canonical).expect("canonical start FEN");
    assert_eq!(parsed.fen(orthodox.variant()), canonical);

    // The parser has always accepted the optional empty pocket/promoted fields; keep
    // those legal, but reject anything after the supported grammar.
    assert!(orthodox.position(&format!("{canonical} - - ")).is_ok());
    assert!(orthodox
        .position(&format!("{canonical} - - trailing"))
        .is_err());

    let crazyhouse = rules::find("crazyhouse").expect("crazyhouse");
    let v = crazyhouse.variant();
    let promoted = "4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 - d4";
    let promoted_pos = crazyhouse.position(promoted).expect("8-field promoted FEN");
    assert_eq!(promoted_pos.fen(v), promoted);
    assert!(crazyhouse
        .position(&format!("{promoted} trailing"))
        .is_err());

    let hand = "4k3/8/8/8/8/8/8/4K3 w - - 0 1 Q";
    let hand_pos = crazyhouse.position(hand).expect("7-field hand FEN");
    assert_eq!(hand_pos.fen(v), hand);
    assert!(crazyhouse.position(&format!("{hand} - trailing")).is_err());
}

#[test]
fn a_capture_goes_to_the_capturers_hand_and_unmake_takes_it_back() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let mut pos = rules
        .position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1")
        .expect("valid FEN");
    let from = pos.geom.parse_sq("e1").unwrap();
    let to = pos.geom.parse_sq("e2").unwrap();
    let before = pos.hash();
    let pawn_kind = v.find_kind(Side::White, 'p').unwrap();
    let expected_fen = "4k3/8/8/8/8/8/4K3/8 b - - 0 1 P";

    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let capture = moves
        .into_iter()
        .find(|mv| mv.from() == from && mv.to() == to)
        .expect("Kxe2 is legal");

    assert_eq!(pos.hand_count(Side::White, pawn_kind), 0);
    pos.make(capture, v);
    assert_eq!(pos.hand_count(Side::White, pawn_kind), 1);
    assert_eq!(pos.hand_count(Side::Black, pawn_kind), 0);
    assert_eq!(pos.fen(v), expected_fen);
    assert_eq!(pos.hash(), pos.computed_hash());

    pos.unmake(capture, v);
    assert_eq!(pos.hand_count(Side::White, pawn_kind), 0);
    assert_eq!(pos.hash(), before);
    assert_eq!(pos.hash(), pos.computed_hash());
}

#[test]
fn every_legal_drop_is_generated_on_an_empty_square() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules.position(hand_fen()).expect("valid hand FEN");
    let v = rules.variant();
    let queen = v.find_kind(Side::White, 'q').unwrap();

    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drops: Vec<_> = moves.iter().copied().filter(|mv| mv.is_drop()).collect();

    // 62 empty squares, all legal queen drops, plus five king moves.
    assert_eq!(drops.len(), 62);
    assert_eq!(moves.len(), 67);
    assert!(drops.iter().all(|mv| mv.aux() == queen));
    assert!(drops.iter().all(|mv| pos.square(mv.to()).is_empty()));
    assert!(drops
        .iter()
        .all(|mv| mv.to() != pos.geom.parse_sq("e1").unwrap()));
}

#[test]
fn pawns_are_not_dropped_on_either_back_rank() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/4K3 w - - 0 1 P")
        .expect("valid pawn hand FEN");

    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drops: Vec<_> = moves.iter().copied().filter(|mv| mv.is_drop()).collect();

    // 62 empty squares; a pawn may not use the seven empty squares on either back rank.
    assert_eq!(drops.len(), 62 - 7 - 7);
    assert!(drops.iter().all(|mv| {
        let y = pos.geom.y(mv.to());
        y != 0 && y != 7
    }));

    // The same pieces from a hand are legal on the other ranks.
    let target = pos.geom.parse_sq("e4").unwrap();
    assert!(drops.iter().any(|mv| mv.to() == target));
}

#[test]
fn a_drop_must_answer_a_check() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules
        .position("k3r3/8/8/8/8/8/8/4K3 w - - 0 1 Q")
        .expect("valid check FEN");
    let v = rules.variant();
    let king = pos.geom.parse_sq("e1").unwrap();
    let rook = pos.geom.parse_sq("e8").unwrap();
    assert!(movegen::in_check(&pos, Side::White, v));

    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drops: Vec<_> = moves.iter().copied().filter(|mv| mv.is_drop()).collect();

    // The queen can only interpose on the e-file between the rook and the king.
    assert_eq!(drops.len(), 6);
    assert!(drops.iter().all(|mv| {
        let (x, y) = pos.geom.xy(mv.to());
        x == 4 && y > 0 && y < 7 && mv.to() != king && mv.to() != rook
    }));
    assert!(moves
        .iter()
        .any(|mv| mv.is_drop() && mv.to() == pos.geom.parse_sq("e2").unwrap()));
    assert!(!moves
        .iter()
        .any(|mv| mv.is_drop() && mv.to() == pos.geom.parse_sq("d4").unwrap()));
}

#[test]
fn crazyhouse_perft_starts_like_orthodox_until_the_first_hand() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules.start_position();
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 20);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 400);
    assert_eq!(perft(&mut pos, rules.as_ref(), 3), 8_902);
    // Black still has no hand at ply 4 (White made any first capture), so the count matches
    // orthodox chess; the extra drop nodes first appear at ply 5.
    assert_eq!(perft(&mut pos, rules.as_ref(), 4), 197_281);

    // The start position has no hand, so its legal moves are exactly orthodox's.
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    assert!(moves.iter().all(|mv| !mv.is_drop()));
}

#[test]
fn a_hand_position_perft_counts_its_drops() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules.position(hand_fen()).expect("valid hand FEN");
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 67);
    // The king moves and all 62 queen drops have replies; this pins the generator at a
    // depth where make/unmake has to preserve the hand through every child.
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 230);
}

#[test]
fn a_captured_promoted_piece_enters_hand_as_a_pawn() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let pawn = v.find_kind(Side::White, 'p').unwrap();
    let queen = v.find_kind(Side::White, 'q').unwrap();
    let fen = "4k3/8/8/8/3q4/8/8/3RK3 w - - 0 1 - d4";
    let mut pos = rules.position(fen).expect("valid promoted FEN");
    assert!(pos.square(pos.geom.parse_sq("d4").unwrap()).promoted);
    let before = pos.hash();

    play(&mut pos, rules.as_ref(), "d1d4");
    assert_eq!(pos.hand_count(Side::White, pawn), 1);
    assert_eq!(pos.hand_count(Side::White, queen), 0);
    assert!(
        pos.last_captured().is_some_and(|piece| piece.promoted),
        "the captured piece must still report its promoted identity"
    );
    assert_eq!(pos.fen(v), "4k3/8/8/8/3R4/8/8/4K3 b - - 0 1 P");

    pos.unmake(
        angora::Move::normal(
            pos.geom.parse_sq("d1").unwrap(),
            pos.geom.parse_sq("d4").unwrap(),
        ),
        v,
    );
    assert_eq!(pos.hand_count(Side::White, pawn), 0);
    assert_eq!(pos.hash(), before);
    assert_eq!(pos.fen(v), fen, "unmake must restore the FEN as well");
    assert!(
        pos.square(pos.geom.parse_sq("d4").unwrap()).promoted,
        "unmake must restore the captured promoted queen"
    );

    // Control: an ordinary queen, without the promoted field, stays a queen in hand.
    let mut pos = rules
        .position("4k3/8/8/8/3q4/8/8/3RK3 w - - 0 1")
        .expect("valid ordinary FEN");
    play(&mut pos, rules.as_ref(), "d1d4");
    assert_eq!(pos.hand_count(Side::White, queen), 1);
    assert_eq!(pos.hand_count(Side::White, pawn), 0);
}

#[test]
fn promoted_identity_round_trips_through_fen_and_hash() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let fen = "4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 - d4";
    let mut pos = rules.position(fen).expect("valid promoted FEN");
    assert_eq!(pos.fen(v), fen);
    assert!(pos.square(pos.geom.parse_sq("d4").unwrap()).promoted);

    let loaded = rules.position(&pos.fen(v)).expect("reload");
    assert_eq!(loaded.hash(), pos.hash());
    let ordinary = rules
        .position("4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 -")
        .expect("ordinary queen");
    assert_ne!(ordinary.hash(), pos.hash());

    // A hand and promoted pieces use the seventh and eighth fields in that order.
    let mixed = "4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 Q d4";
    let mixed = rules.position(mixed).expect("valid hand plus promoted FEN");
    assert_eq!(mixed.fen(v), "4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 Q d4");
    assert_eq!(rules.position(&mixed.fen(v)).unwrap().hash(), mixed.hash());

    // Moving a promoted piece preserves the identity; undo restores both the square and
    // the flag. This is the property the FEN field and hash have to agree on.
    let before = pos.fen(v);
    let hash = pos.hash();
    play(&mut pos, rules.as_ref(), "d4d5");
    assert!(pos.square(pos.geom.parse_sq("d5").unwrap()).promoted);
    assert_eq!(pos.fen(v), "4k3/8/8/3Q4/8/8/8/4K3 b - - 1 1 - d5");
    assert_eq!(pos.hash(), pos.computed_hash());

    let mv = pos.last_move().expect("a move");
    pos.unmake(mv, v);
    assert_eq!(pos.fen(v), before);
    assert_eq!(pos.hash(), hash);
    assert!(pos.square(pos.geom.parse_sq("d4").unwrap()).promoted);
}

#[test]
fn promotion_sets_identity_only_in_drop_variants() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
    let mut pos = rules.position(fen).expect("valid promotion FEN");
    assert!(
        pos.squares.iter().all(|piece| !piece.promoted),
        "a plain FEN must not invent promoted pieces"
    );
    play(&mut pos, rules.as_ref(), "a7a8q");
    let a8 = pos.geom.parse_sq("a8").unwrap();
    assert!(pos.square(a8).promoted);
    assert!(pos.fen(v).ends_with(" a8"));
    let mv = pos.last_move().expect("promotion move");
    pos.unmake(mv, v);
    assert!(!pos.square(pos.geom.parse_sq("a7").unwrap()).promoted);

    // Orthodox has no promoted identity at all: the same promotion keeps the old FEN.
    let orthodox = rules::find("orthodox").expect("orthodox");
    let mut pos = orthodox.position(fen).expect("valid orthodox FEN");
    assert!(
        pos.squares.iter().all(|piece| !piece.promoted),
        "a non-drop FEN must not invent promoted pieces"
    );
    play(&mut pos, orthodox.as_ref(), "a7a8q");
    assert!(!pos.square(pos.geom.parse_sq("a8").unwrap()).promoted);
    assert_eq!(
        pos.fen(orthodox.variant()),
        "Q3k3/8/8/8/8/8/8/4K3 b - - 0 1"
    );
}

#[test]
fn promoted_capture_then_drop_then_capture_tracks_hands() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let pawn = v.find_kind(Side::White, 'p').unwrap();
    let black_pawn = v.find_kind(Side::Black, 'p').unwrap();
    let mut pos = rules
        .position("4k3/8/8/5b2/3q4/8/8/3RK3 w - - 0 1 - d4")
        .expect("valid sequence FEN");

    play(&mut pos, rules.as_ref(), "d1d4"); // Rxd4 takes the promoted queen
    assert_eq!(pos.hand_count(Side::White, pawn), 1);
    play(&mut pos, rules.as_ref(), "e8f8");
    play(&mut pos, rules.as_ref(), "P@e4"); // the pawn is unpromoted on the board
    assert_eq!(pos.hand_count(Side::White, pawn), 0);
    assert!(!pos.square(pos.geom.parse_sq("e4").unwrap()).promoted);
    play(&mut pos, rules.as_ref(), "f5e4"); // the dropped pawn is captured
    assert_eq!(pos.hand_count(Side::Black, black_pawn), 1);
    assert_eq!(pos.hand_count(Side::White, pawn), 0);
    assert!(!pos.square(pos.geom.parse_sq("e4").unwrap()).promoted);
}

#[test]
fn promoted_position_perft_restores_identity() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();
    let fen = "4k3/8/8/8/3Q4/8/8/4K3 w - - 0 1 - d4";
    let mut pos = rules.position(fen).expect("valid promoted FEN");
    let hash = pos.hash();
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 101);
    assert_eq!(
        pos.fen(v),
        fen,
        "perft must leave the promoted flag in place"
    );
    assert_eq!(pos.hash(), hash);
    assert!(pos.square(pos.geom.parse_sq("d4").unwrap()).promoted);
}

#[test]
fn uci_move_text_round_trips_a_drop() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let mut pos = rules.position(hand_fen()).expect("valid hand FEN");
    let v = rules.variant();
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drop = moves
        .iter()
        .copied()
        .find(|mv| mv.is_drop() && mv.to() == pos.geom.parse_sq("d4").unwrap())
        .expect("Q@d4 is legal");
    let text = angora::uci::move_text(&pos, v, drop);
    assert_eq!(text, "Q@d4");
    assert_eq!(angora::uci::parse_move(v, &pos, &moves, &text), Some(drop));

    pos.make(drop, v);
    assert_eq!(pos.fen(v), "4k3/8/8/8/3Q4/8/8/4K3 b - - 1 1 -");
}

#[test]
fn only_a_pawn_drop_zeroes_the_halfmove_clock() {
    let rules = rules::find("crazyhouse").expect("crazyhouse");
    let v = rules.variant();

    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/4K3 w - - 12 1 Q")
        .expect("valid FEN");
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drop = moves
        .iter()
        .copied()
        .find(|mv| mv.is_drop() && mv.to() == pos.geom.parse_sq("d4").unwrap())
        .expect("Q@d4 is legal");
    pos.make(drop, v);
    assert_eq!(pos.halfmove, 13, "a non-pawn drop is a quiet move");
    pos.unmake(drop, v);
    assert_eq!(pos.halfmove, 12);

    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/4K3 w - - 12 1 P")
        .expect("valid FEN");
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
    let drop = moves
        .iter()
        .copied()
        .find(|mv| mv.is_drop() && mv.to() == pos.geom.parse_sq("d4").unwrap())
        .expect("P@d4 is legal");
    pos.make(drop, v);
    assert_eq!(pos.halfmove, 0, "a pawn drop is zeroing");
    pos.unmake(drop, v);
    assert_eq!(pos.halfmove, 12);
}
