//! Horde chess: thirty-six white pawns and no white king against the ordinary black army.
//!
//! The rules are the interesting part. The pawn side has no royal piece, so it cannot be
//! checkmated and cannot lose a king: the game ends when its last piece is captured, and White
//! wins only by mating the black king. The move generator itself is ordinary once the army is
//! in place, which the perft numbers pin against the published Lichess Horde corpus.

use angora::matches::{self, Player};
use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, DrawReason, GameRules, Outcome, WinReason};
use angora::{Move, Position, Side};

fn horde() -> Box<dyn GameRules> {
    rules::find("horde").expect("horde is a built-in")
}

fn legal(rules: &dyn GameRules, pos: &mut Position) -> Vec<Move> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    moves
}

fn find(rules: &dyn GameRules, pos: &Position, from: &str, to: &str) -> Move {
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    let mut copy = pos.clone();
    legal(rules, &mut copy)
        .into_iter()
        .find(|mv| mv.from() == from && mv.to() == to)
        .unwrap_or_else(|| panic!("{from} -> {to} is not legal here"))
}

#[test]
fn the_horde_is_thirty_six_pawns_with_no_white_king() {
    let rules = horde();
    let v = rules.variant();
    let pos = rules.start_position();
    let pawn = v.pawn_kinds[Side::White.idx()].expect("the horde has pawns");

    let white = pos.piece_squares(Side::White);
    assert_eq!(white.len(), 36, "the horde is thirty-six pieces");
    for sq in white {
        assert_eq!(pos.square(*sq).kind, pawn, "{sq} is not a horde pawn");
        assert_eq!(pos.square(*sq).side, Side::White as u8);
    }
    assert!(!pos.has_royal(Side::White), "the horde has no royal piece");
    assert_eq!(pos.royal_squares(Side::White).len(), 0);
    assert_eq!(pos.royal_squares(Side::Black).len(), 1);
    assert_eq!(pos.piece_squares(Side::Black).len(), 16);

    // Ranks one to four are full; b5, c5, f5 and g5 complete the horde.
    let geom = pos.geom;
    for y in 0u8..4 {
        for x in 0u8..8 {
            let sq = geom.sq(x, y);
            assert_eq!(pos.square(sq).kind, pawn, "{sq} should hold a horde pawn");
        }
    }
    for x in [1u8, 2, 5, 6] {
        assert_eq!(pos.square(geom.sq(x, 4)).kind, pawn, "rank 5 is part of it");
    }
    for x in [0u8, 3, 4, 7] {
        assert!(pos.square(geom.sq(x, 4)).is_empty(), "the gaps stay empty");
    }

    assert_eq!(pos.fen(v), rules::HORDE_FEN, "the start FEN round trips");
}

#[test]
fn horde_perft_matches_the_reference_rows() {
    let rules = horde();
    // Fairy-Stockfish's `tests/perft.sh` publishes `horde startpos 4 23310` and four positions
    // at depth four; this engine reproduces all five exactly, which is what pins the army, the
    // rank-one double step (a horde pawn may step twice from rank one as well as rank two) and
    // the en-passant rules together.
    for (fen, depth, nodes) in [
        (None, 1u32, 8u64),
        (None, 2, 128),
        (None, 3, 1274),
        (None, 4, 23310),
        (
            Some("4k3/pp4q1/3P2p1/8/P3PP2/PPP2r2/PPP5/PPPP4 b - - 0 1"),
            4,
            56539,
        ),
        (
            Some("k7/5p2/4p2P/3p2P1/2p2P2/1p2P2P/p2P2P1/2P2P2 w - - 0 1"),
            4,
            33781,
        ),
        (
            Some("4k3/7r/8/P7/2p1n2P/3p2P1/1P3P2/PPP1PPP1 w - - 0 1"),
            4,
            128809,
        ),
        (
            Some("rnbqkbnr/6p1/2p1Pp1P/P1PPPP2/Pp4PP/1p2PPPP/1P2PPPP/PP1nPPPP b kq a3 0 18"),
            4,
            197287,
        ),
    ] {
        let mut pos = match fen {
            Some(fen) => rules.position(fen).expect("the reference FEN loads"),
            None => rules.start_position(),
        };
        assert_eq!(
            perft(&mut pos, rules.as_ref(), depth),
            nodes,
            "horde reference row: {} depth {depth}",
            fen.unwrap_or("startpos")
        );
    }
}

#[test]
fn horde_pawns_double_step_from_ranks_one_and_two_only() {
    let rules = horde();
    let v = rules.variant();
    // Rank two steps to rank four and leaves the crossed square as the target.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/4P3/8 w - - 0 1")
        .expect("valid FEN");
    let double = find(rules.as_ref(), &pos, "e2", "e4");
    assert!(double.is_ep_candidate(), "a rank-two pawn double-steps");
    pos.make(double, v);
    assert_eq!(pos.ep, Some(pos.geom.parse_sq("e3").expect("square")));
    assert_eq!(pos.ep_victim, None, "the victim is the orthodox square");

    // Rank one steps to rank three, and leaves no target: the crossed square is rank two,
    // where the reference rules allow no en-passant capture.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/4P3 w - - 0 1")
        .expect("valid FEN");
    let double = find(rules.as_ref(), &pos, "e1", "e3");
    assert!(double.is_ep_candidate(), "a rank-one pawn double-steps");
    pos.make(double, v);
    assert_eq!(pos.ep, None, "no target after a rank-one double step");
    assert_eq!(pos.ep_victim, None);

    // A pawn that has left the start ranks can only step once.
    let third = rules
        .position("4k3/8/8/8/8/4P3/8/8 w - - 0 1")
        .expect("valid FEN");
    let mut moves = legal(rules.as_ref(), &mut third.clone());
    moves.retain(|mv| mv.from() == third.geom.parse_sq("e3").unwrap());
    let mut targets: Vec<String> = moves
        .iter()
        .map(|mv| third.geom.algebraic(mv.to()))
        .collect();
    targets.sort();
    assert_eq!(
        targets,
        vec!["e4".to_string()],
        "one square only from rank four"
    );
}

#[test]
fn black_wins_when_the_last_horde_piece_is_captured() {
    let rules = horde();
    // A queen takes the horde's last pawn. No king was captured — the horde has none — but the
    // pawn side is exterminated, which ends the game the moment it happens.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/4q3/4P3 b - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        rules.outcome(&pos),
        None,
        "the game is on while a pawn stands"
    );

    let capture = find(rules.as_ref(), &pos, "e2", "e1");
    pos.make(capture, rules.variant());
    assert!(pos.piece_squares(Side::White).is_empty());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::Black,
            reason: WinReason::Extinction,
        })
    );
}

#[test]
fn white_wins_by_checkmating_the_black_king() {
    let rules = horde();
    // The rook checks along the a-file; the three pawns cover a7, b7 and b8, so the king has
    // no flight square and cannot block. This is the horde's only way to win.
    let pos = rules
        .position("k7/2P5/1PP5/8/8/8/8/R7 b - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Checkmate,
        })
    );
}

#[test]
fn a_horde_side_with_no_move_is_stalemated() {
    let rules = horde();
    // The pawn on a1 is blocked by the black pawn on a2 and has nothing to capture on b2, so
    // the horde cannot move and is not in check: a draw, exactly as the rules say.
    let pos = rules
        .position("4k3/8/8/8/8/8/p7/P7 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Draw(DrawReason::Stalemate))
    );
}

#[test]
fn horde_pawns_promote_to_white_pieces() {
    let rules = horde();
    let v = rules.variant();
    let mut pos = rules
        .position("4k3/6P1/8/8/8/8/8/8 w - - 0 1")
        .expect("valid FEN");
    let from = pos.geom.parse_sq("g7").expect("square");
    let to = pos.geom.parse_sq("g8").expect("square");
    let choices = rules.promotions(&pos, from, to);
    assert_eq!(choices.len(), 4, "queen, rook, bishop and knight");

    let promotion = find(rules.as_ref(), &pos, "g7", "g8");
    assert!(
        promotion.is_promotion(),
        "a horde pawn promotes on the last rank"
    );
    pos.make(promotion, v);
    let placed = pos.square(to);
    assert_eq!(placed.side, Side::White as u8);
    let sym = v.piece(Side::White, placed.kind).sym;
    assert!(
        "qrbn".contains(sym),
        "a horde pawn promotes to a horde piece, got {sym:?}"
    );
    assert!(
        rules.outcome(&pos)
            != Some(Outcome::Win {
                winner: Side::White,
                reason: WinReason::Extinction
            }),
        "promotion keeps the horde alive"
    );
}

#[test]
fn only_black_has_castling_rights() {
    let rules = horde();
    let v = rules.variant();
    assert_eq!(v.castlings.len(), 2);
    assert!(
        v.castlings.iter().all(|spec| spec.side == Side::Black),
        "the horde has no king to castle with"
    );

    // Black's two castles still work in a horde position.
    let mut pos = rules
        .position("r3k2r/8/8/8/8/8/8/4P3 b kq - 0 1")
        .expect("valid FEN");
    let castle = find(rules.as_ref(), &pos, "e8", "g8");
    assert!(castle.is_castle(), "black castles kingside");
    pos.make(castle, v);
    let king = pos.geom.parse_sq("g8").expect("square");
    let rook = pos.geom.parse_sq("f8").expect("square");
    assert_eq!(v.piece(Side::Black, pos.square(king).kind).sym, 'k');
    assert_eq!(v.piece(Side::Black, pos.square(rook).kind).sym, 'r');

    // The start FEN grants Black's rights only; claiming a white castle is an error, because
    // there is no white castle to name.
    assert!(
        rules
            .position(
                "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w KQkq - 0 1"
            )
            .is_err(),
        "white cannot be granted castling rights"
    );
}

#[test]
fn a_horde_game_reaches_a_real_outcome() {
    let rules = horde();
    // A small horde endgame, so the game ends inside the ply budget: a lone pawn against a
    // king and a rook. Both sides search, so this is self-play, not a scripted line.
    let game = matches::play_game_record(
        rules.as_ref(),
        "4k2r/8/8/8/8/8/8/4P3 w - - 0 1",
        Player::Engine(angora::Limits::depth(2)),
        Player::Engine(angora::Limits::depth(2)),
        300,
    )
    .expect("the game plays");
    assert!(game.plies > 0, "the game made moves");
    match game.outcome {
        Some(Outcome::Win { reason, .. }) => assert!(
            matches!(reason, WinReason::Checkmate | WinReason::Extinction),
            "a horde win is a mate or an extermination, got {reason:?}"
        ),
        Some(Outcome::Draw(_)) => {}
        None => panic!("the horde game did not finish in {} plies", game.plies),
    }
}
