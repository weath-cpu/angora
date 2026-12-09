//! Chess960: the orthodox pieces on a shuffled back rank, with castling described as king and
//! rook destinations instead of fixed files.
//!
//! The interesting cases are the ones orthodox chess never produces: the rook lands on the
//! square the king left, the move is written as the king's origin plus the rook's origin, and
//! the rights field may be X-FEN (`KQkq`) or Shredder (`HAha`).

use angora::matches::{self, Player};
use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules, Outcome, WinReason};
use angora::uci;
use angora::{Move, Position, Side};

fn nine() -> Box<dyn GameRules> {
    rules::find("chess960").expect("chess960 is a built-in")
}

fn legal(rules: &dyn GameRules, pos: &mut Position) -> Vec<Move> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    moves
}

fn castles(rules: &dyn GameRules, pos: &Position) -> Vec<Move> {
    let mut copy = pos.clone();
    legal(rules, &mut copy)
        .into_iter()
        .filter(|mv| mv.is_castle())
        .collect()
}

/// The castle from `from` to `to`; a plain king step can share the same squares in Chess960,
/// so the castle is selected by kind rather than by destination.
fn castle(rules: &dyn GameRules, pos: &Position, from: &str, to: &str) -> Move {
    let from_sq = pos.geom.parse_sq(from).expect("from square");
    let to_sq = pos.geom.parse_sq(to).expect("to square");
    castles(rules, pos)
        .into_iter()
        .find(|mv| mv.from() == from_sq && mv.to() == to_sq)
        .unwrap_or_else(|| panic!("no castle {from} -> {to} here"))
}

/// A Chess960 start with the king's and kingside rook's neighbours cleared.
const KINGSIDE_READY: &str = "rnbbqk1r/pppppppp/8/8/8/8/PPPPPPPP/RNBBQK1R w KQkq - 0 1";
/// The same with the queen's side cleared as well.
const BOTH_READY: &str = "r4k1r/pppppppp/8/8/8/8/PPPPPPPP/R4K1R w KQkq - 0 1";

#[test]
fn the_start_position_is_a_legal_chess960_shuffle() {
    let rules = nine();
    let v = rules.variant();
    let pos = rules.start_position();
    let row: String = (0u8..8)
        .map(|x| v.piece(Side::White, pos.square(pos.geom.sq(x, 0)).kind).sym)
        .collect();
    assert_eq!(row, "rnbbqknr", "the shuffled back rank");
    assert_eq!(pos.piece_squares(Side::White).len(), 16);

    // Bishops on opposite colours and the king between the rooks: the two placement rules.
    let colour = |x: u8| x & 1;
    assert_ne!(
        colour(2),
        colour(3),
        "bishops on c1 and d1 differ in colour"
    );
    let rooks: Vec<u8> = row
        .char_indices()
        .filter(|(_, ch)| *ch == 'r')
        .map(|(x, _)| x as u8)
        .collect();
    let king = row.find('k').expect("a king") as u8;
    assert_eq!(rooks, vec![0, 7]);
    assert!(rooks[0] < king && king < rooks[1], "the king sits between");

    assert_eq!(v.castlings.len(), 4, "two castles per side");
    assert_eq!(pos.fen(v), rules::CHESS960_FEN);
}

#[test]
fn castling_sends_the_rook_to_the_king_square() {
    let rules = nine();
    let v = rules.variant();
    let mut pos = rules.position(KINGSIDE_READY).expect("valid FEN");
    let mv = castle(rules.as_ref(), &pos, "f1", "g1");
    assert_eq!(
        uci::move_text(&pos, v, mv),
        "f1h1",
        "the move is written as the king's origin and the rook's origin"
    );
    let moves = legal(rules.as_ref(), &mut pos.clone());
    assert_eq!(
        uci::parse_move(v, &pos, &moves, "f1h1"),
        Some(mv),
        "the king-to-rook form parses back to the same move"
    );

    pos.make(mv, v);
    let king = pos.geom.parse_sq("g1").expect("square");
    let rook = pos.geom.parse_sq("f1").expect("square");
    let h1 = pos.geom.parse_sq("h1").expect("square");
    assert_eq!(v.piece(Side::White, pos.square(king).kind).sym, 'k');
    assert_eq!(
        v.piece(Side::White, pos.square(rook).kind).sym,
        'r',
        "the rook lands on the square the king left"
    );
    assert!(pos.square(h1).is_empty(), "the rook's origin is empty");
    assert_eq!(
        pos.fen(v),
        "rnbbqk1r/pppppppp/8/8/8/8/PPPPPPPP/RNBBQRK1 b kq - 1 1",
        "moving the king gives up both of White's castles"
    );
}

#[test]
fn the_long_castle_also_moves_the_rook_across() {
    let rules = nine();
    let v = rules.variant();
    let mut pos = rules.position(BOTH_READY).expect("valid FEN");
    assert_eq!(
        castles(rules.as_ref(), &pos).len(),
        2,
        "both castles are available"
    );
    let mv = castle(rules.as_ref(), &pos, "f1", "c1");
    pos.make(mv, v);
    let king = pos.geom.parse_sq("c1").expect("square");
    let rook = pos.geom.parse_sq("d1").expect("square");
    assert_eq!(v.piece(Side::White, pos.square(king).kind).sym, 'k');
    assert_eq!(v.piece(Side::White, pos.square(rook).kind).sym, 'r');
    assert!(pos
        .square(pos.geom.parse_sq("a1").expect("square"))
        .is_empty());
}

#[test]
fn xfen_and_shredder_rights_describe_the_same_castling() {
    let rules = nine();
    let v = rules.variant();
    let xfen = rules.position(KINGSIDE_READY).expect("X-FEN loads");
    let shredder = rules
        .position("rnbbqk1r/pppppppp/8/8/8/8/PPPPPPPP/RNBBQK1R w HAha - 0 1")
        .expect("Shredder-FEN loads");
    assert_eq!(xfen.castling, shredder.castling, "the same four rights");
    assert_eq!(xfen.hash(), shredder.hash(), "and the same position hash");
    assert_eq!(xfen.fen(v), shredder.fen(v));
    assert_eq!(
        castles(rules.as_ref(), &xfen),
        castles(rules.as_ref(), &shredder)
    );
}

#[test]
fn an_illegal_castle_is_refused() {
    let rules = nine();

    // The right is set, but the knight still stands on the king's destination.
    let blocked = rules.start_position();
    assert!(
        castles(rules.as_ref(), &blocked).is_empty(),
        "g1 is occupied"
    );

    // The king may not cross an attacked square: a black rook on g8 covers g1, so the short
    // castle is illegal while the king and the right are otherwise ready.
    let attacked = rules
        .position("rnbbqkr1/pppppp1p/8/8/8/8/PPPPPP1P/RNBBQK1R w KQkq - 0 1")
        .expect("valid FEN");
    assert!(
        castles(rules.as_ref(), &attacked).is_empty(),
        "castling through check is refused"
    );

    // A right that names a square with no rook on it is never acted on: the FEN keeps the bit,
    // and the generator simply finds no rook to move.
    let queenless = rules
        .position("rnbbqk1r/pppppppp/8/8/8/8/PPPPPPPP/RNBBQK2 w KQkq - 0 1")
        .expect("valid FEN");
    assert!(
        castles(rules.as_ref(), &queenless).is_empty(),
        "the kingside right needs a rook on h1"
    );
}

#[test]
fn perft_pins_the_shuffled_start_geometry() {
    let rules = nine();
    let mut pos = rules.start_position();
    // Twenty moves, as in orthodox chess, because the same pieces are on the board — but the
    // third ply already differs, which is what makes this position and not the other one.
    for (depth, nodes) in [(1u32, 20u64), (2, 400), (3, 8984)] {
        assert_eq!(
            perft(&mut pos, rules.as_ref(), depth),
            nodes,
            "chess960 perft({depth})"
        );
    }
}

#[test]
fn a_chess960_game_reaches_a_real_outcome() {
    let rules = nine();
    let game = matches::play_game_record(
        rules.as_ref(),
        rules.start_fen(),
        Player::Random(41),
        Player::Random(43),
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
