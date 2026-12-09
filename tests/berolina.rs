//! Berolina chess: the orthodox game with Berolina pawns, which step diagonally forward and
//! capture straight ahead.
//!
//! Everything except the pawn is orthodox, so the tests are about the pawn: its quiet move
//! cannot capture, its capture cannot be played quietly, promotion happens on the last rank by
//! either kind of move, and the pawn's double step follows its own diagonal step, so the
//! en-passant capture and the two-square field the reference writes both apply to it.

use angora::matches::{self, Player};
use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules, Outcome, WinReason};
use angora::{Move, Position, Side};

fn berolina() -> Box<dyn GameRules> {
    rules::find("berolina").expect("berolina is a built-in")
}

fn legal(rules: &dyn GameRules, pos: &mut Position) -> Vec<Move> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    moves
}

/// Destination squares of the legal moves that start on `from`.
fn targets(rules: &dyn GameRules, pos: &Position, from: &str) -> Vec<String> {
    let from = pos.geom.parse_sq(from).expect("from square");
    let mut copy = pos.clone();
    legal(rules, &mut copy)
        .into_iter()
        .filter(|mv| mv.from() == from)
        .map(|mv| {
            let (x, y) = pos.geom.xy(mv.to());
            format!("{}{}", (b'a' + x) as char, y + 1)
        })
        .collect()
}

#[test]
fn a_berolina_pawn_steps_diagonally_and_captures_straight_ahead() {
    let rules = berolina();

    // Nothing in front of the pawns: both diagonal steps are legal (their doubles too, which
    // the next test pins) and the straight step is not.
    let open = rules
        .position("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    let mut steps = targets(rules.as_ref(), &open, "e2");
    steps.sort();
    assert_eq!(
        steps,
        vec![
            "c4".to_string(),
            "d3".to_string(),
            "f3".to_string(),
            "g4".to_string()
        ]
    );

    // Enemy pieces on the diagonals cannot be taken: those atoms are move-only, so they are
    // simply not generated.
    let blocked = rules
        .position("4k3/8/8/8/8/3n1n2/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    assert!(
        targets(rules.as_ref(), &blocked, "e2").is_empty(),
        "a Berolina pawn never captures diagonally"
    );

    // A piece directly in front is taken, and the diagonal steps stay quiet moves.
    let capture = rules
        .position("4k3/8/8/8/8/4n3/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    let mut moves = targets(rules.as_ref(), &capture, "e2");
    moves.sort();
    assert_eq!(
        moves,
        vec![
            "c4".to_string(),
            "d3".to_string(),
            "e3".to_string(),
            "f3".to_string(),
            "g4".to_string()
        ]
    );
    let straight = capture.geom.parse_sq("e3").expect("square");
    let pawn = rules.variant().pawn_kinds[Side::White.idx()].expect("pawns");
    assert_eq!(
        capture.square(straight).kind,
        rules.variant().find_kind(Side::Black, 'n').unwrap()
    );
    assert_eq!(
        rules.variant().pawn_kinds[Side::White.idx()],
        Some(pawn),
        "the pawn is the moving piece"
    );

    // Black mirrors it: d7 steps to c6 or e6 and captures straight down onto d6.
    let black = rules
        .position("4k3/3p4/8/8/8/8/8/4K3 b - - 0 1")
        .expect("valid FEN");
    let mut down = targets(rules.as_ref(), &black, "d7");
    down.sort();
    assert_eq!(
        down,
        vec![
            "b5".to_string(),
            "c6".to_string(),
            "e6".to_string(),
            "f5".to_string()
        ],
        "black mirrors it: single steps and doubles from the start rank"
    );
}

#[test]
fn berolina_pawns_promote_by_stepping_and_by_capturing() {
    let rules = berolina();
    let v = rules.variant();

    // A diagonal step onto the last rank promotes.
    let mut step = rules
        .position("4k3/6P1/8/8/8/8/8/8 w - - 0 1")
        .expect("valid FEN");
    let from = step.geom.parse_sq("g7").expect("square");
    let to = step.geom.parse_sq("h8").expect("square");
    let choices = rules.promotions(&step, from, to);
    assert_eq!(choices.len(), 4, "queen, rook, bishop and knight");
    let moves = legal(rules.as_ref(), &mut step.clone());
    let promotion = moves
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to)
        .expect("g7h8 is a legal promotion");
    assert!(promotion.is_promotion());
    step.make(promotion, v);
    assert_eq!(step.square(to).side, Side::White as u8);
    assert!("qrbn".contains(v.piece(Side::White, step.square(to).kind).sym));

    // A straight capture onto the last rank promotes too.
    let mut capture = rules
        .position("4k1n1/6P1/8/8/8/8/8/8 w - - 0 1")
        .expect("valid FEN");
    let from = capture.geom.parse_sq("g7").expect("square");
    let to = capture.geom.parse_sq("g8").expect("square");
    let moves = legal(rules.as_ref(), &mut capture.clone());
    let promotion = moves
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to)
        .expect("g7xg8 is a legal capture promotion");
    assert!(promotion.is_promotion());
    capture.make(promotion, v);
    assert_eq!(capture.square(to).side, Side::White as u8);
}

#[test]
fn a_berolina_pawn_double_steps_diagonally() {
    let rules = berolina();
    let start = rules.start_position();
    let mut steps = targets(rules.as_ref(), &start, "e2");
    steps.sort();
    assert_eq!(
        steps,
        vec![
            "c4".to_string(),
            "d3".to_string(),
            "f3".to_string(),
            "g4".to_string()
        ],
        "the pawn's own diagonal step taken twice, and never straight ahead"
    );
    assert!(
        !targets(rules.as_ref(), &start, "e2").contains(&"e4".to_string()),
        "a Berolina pawn has no straight double step"
    );
    assert!(
        !targets(rules.as_ref(), &start, "e2").contains(&"e3".to_string()),
        "and no straight single step"
    );

    // A double step is blocked by a piece on either square it passes over.
    let blocked = rules
        .position("4k3/8/8/8/2n5/8/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        targets(rules.as_ref(), &blocked, "e2"),
        vec!["d3".to_string(), "f3".to_string(), "g4".to_string()],
        "the c4 double step is blocked, so only the two single steps and e2-g4 remain"
    );
}

#[test]
fn a_berolina_en_passant_capture_takes_the_double_stepped_pawn() {
    let rules = berolina();
    let v = rules.variant();
    // White doubles e2-g4 over f3 while a black pawn waits on f4, which captures straight
    // ahead onto the crossed square. The pawn to be taken stands on the landing square g4.
    let mut pos = rules
        .position("4k3/8/8/8/5p2/8/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    let double = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| {
            mv.from() == pos.geom.parse_sq("e2").unwrap()
                && mv.to() == pos.geom.parse_sq("g4").unwrap()
        })
        .expect("e2g4 is legal");
    pos.make(double, v);
    let crossed = pos.geom.parse_sq("f3").expect("square");
    let victim = pos.geom.parse_sq("g4").expect("square");
    assert_eq!(pos.ep, Some(crossed), "the target is the crossed square");
    assert_eq!(
        pos.ep_victim,
        Some(victim),
        "the victim is the landing square"
    );
    assert!(
        pos.fen(v).contains("f3g4"),
        "the FEN names both squares: {}",
        pos.fen(v)
    );

    let capture = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| mv.is_en_passant() && mv.to() == crossed)
        .expect("black takes en passant by capturing straight ahead");
    // The exchange value and the board must name the same victim: the landing square, not the
    // orthodox square behind the target, which is empty here.
    assert_eq!(
        pos.ep_capture(v, pos.turn).map(|(_, victim)| victim),
        Some(victim),
        "the captured pawn is the one on the landing square"
    );
    assert_eq!(
        angora::see::see(&pos, v, capture),
        v.piece(Side::White, pos.square(victim).kind).value,
        "the capture wins the pawn"
    );
    let white_before = pos.piece_squares(Side::White).len();
    pos.make(capture, v);
    assert!(
        pos.square(victim).is_empty(),
        "the double-stepped pawn is gone"
    );
    assert_eq!(
        pos.piece_squares(Side::White).len(),
        white_before - 1,
        "exactly one horde piece was taken"
    );
    let landed = pos.square(crossed);
    assert_eq!(
        landed.side(),
        Side::Black,
        "the capturer stands on the target"
    );
    assert_eq!(v.piece(Side::Black, landed.kind).sym, 'p');
}

#[test]
fn the_en_passant_window_closes_after_one_reply() {
    let rules = berolina();
    let v = rules.variant();
    let mut pos = rules
        .position("4k3/8/8/8/5p2/8/4P3/4K3 w - - 0 1")
        .expect("valid FEN");
    let double = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| {
            mv.from() == pos.geom.parse_sq("e2").unwrap()
                && mv.to() == pos.geom.parse_sq("g4").unwrap()
        })
        .expect("e2g4 is legal");
    pos.make(double, v);
    let crossed = pos.geom.parse_sq("f3").expect("square");
    assert!(
        legal(rules.as_ref(), &mut pos.clone())
            .iter()
            .any(|mv| mv.is_en_passant() && mv.to() == crossed),
        "the capture exists on the very next ply"
    );

    // Black declines it: the target is gone, and so is the capture.
    let quiet = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| !mv.is_en_passant() && mv.from() == pos.geom.parse_sq("e8").unwrap())
        .expect("the black king has a move");
    pos.make(quiet, v);
    assert_eq!(pos.ep, None, "a reply clears the target");
    assert_eq!(pos.ep_victim, None);
    let white = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| mv.from() == pos.geom.parse_sq("e2").unwrap());
    let _ = white;
    // White replies quietly, and the position no longer remembers the double step at all.
    let reply = legal(rules.as_ref(), &mut pos.clone())
        .into_iter()
        .find(|mv| mv.from() == pos.geom.parse_sq("e1").unwrap())
        .expect("the white king has a move");
    pos.make(reply, v);
    assert!(legal(rules.as_ref(), &mut pos.clone())
        .iter()
        .all(|mv| !mv.is_en_passant()));
}

#[test]
fn berolina_castling_is_orthodox() {
    let rules = berolina();
    let v = rules.variant();
    let mut pos = rules
        .position("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")
        .expect("valid FEN");
    let from = pos.geom.parse_sq("e1").expect("square");
    let to = pos.geom.parse_sq("g1").expect("square");
    let moves = legal(rules.as_ref(), &mut pos.clone());
    let castle = moves
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to && mv.is_castle())
        .expect("the short castle is available");
    pos.make(castle, v);
    let king = pos.geom.parse_sq("g1").expect("square");
    let rook = pos.geom.parse_sq("f1").expect("square");
    assert_eq!(v.piece(Side::White, pos.square(king).kind).sym, 'k');
    assert_eq!(v.piece(Side::White, pos.square(rook).kind).sym, 'r');
}

#[test]
fn berolina_perft_matches_the_reference_rows() {
    let rules = berolina();
    let mut pos = rules.start_position();
    // Fairy-Stockfish publishes no start-position row for berolina, so the start is pinned by
    // its move arithmetic and by the same engine reproducing the reference's three positions:
    // 14 single diagonal steps + 12 diagonal double steps + 4 knight moves = 30.
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 30);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 900);
    assert_eq!(perft(&mut pos, rules.as_ref(), 3), 28328);

    // The reference rows, from `tests/perft.sh` in Fairy-Stockfish (the two en-passant fields
    // are the crossed and the landing square, exactly as the reference writes them):
    //   berolina "rnbqkbnr/pp1p1ppp/8/2pPp3/8/8/PP1PPPPP/RNBQKBNR w KQkq d6c5 0 1" 2 1047
    //   berolina "rnbqkbnr/pppp1ppp/8/2p5/5P2/8/PPP1PPPP/RNBQKBNR w KQkq c5d6 2 2" 3 46643
    //   berolina "k7/6P1/8/8/8/2K2p2/4p3/8 w - - 0 1" 3 1983
    for (fen, depth, nodes) in [
        (
            "rnbqkbnr/pp1p1ppp/8/2pPp3/8/8/PP1PPPPP/RNBQKBNR w KQkq d6c5 0 1",
            2u32,
            1047u64,
        ),
        (
            "rnbqkbnr/pppp1ppp/8/2p5/5P2/8/PPP1PPPP/RNBQKBNR w KQkq c5d6 2 2",
            3,
            46643,
        ),
        ("k7/6P1/8/8/8/2K2p2/4p3/8 w - - 0 1", 3, 1983),
    ] {
        let mut pos = rules.position(fen).expect("the reference FEN loads");
        assert_eq!(
            perft(&mut pos, rules.as_ref(), depth),
            nodes,
            "berolina reference row: {fen} depth {depth}"
        );
    }
}

#[test]
fn a_berolina_game_reaches_a_real_outcome() {
    let rules = berolina();
    let game = matches::play_game_record(
        rules.as_ref(),
        rules.start_fen(),
        Player::Random(51),
        Player::Random(53),
        1000,
    )
    .expect("the game plays");
    assert!(game.plies > 0);
    match game.outcome {
        Some(Outcome::Win { reason, .. }) => assert!(
            matches!(reason, WinReason::Checkmate | WinReason::KingCaptured),
            "unexpected win reason {reason:?}"
        ),
        Some(Outcome::Draw(_)) => {}
        None => panic!("the game did not finish in {} plies", game.plies),
    }
}
