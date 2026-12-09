//! Petit: the orthodox pieces on a 5x5 board, with no castling, no double push and promotion
//! on the last rank.
//!
//! The board and the pawn flags are variant data, so these tests pin the rules that data is
//! supposed to describe rather than the code that prints it.

use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules};
use angora::Move;

fn petit() -> Box<dyn GameRules> {
    rules::find("petit").expect("petit is a built-in")
}

fn legal(rules: &dyn GameRules, fen: &str) -> (angora::Position, Vec<Move>) {
    let mut pos = rules.position(fen).expect("valid FEN");
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules, &mut moves);
    (pos, moves)
}

/// Every square the piece on `from` can reach, sorted, as algebraic names.
fn targets(rules: &dyn GameRules, fen: &str, from: &str) -> Vec<String> {
    let (pos, moves) = legal(rules, fen);
    let from = pos.geom.parse_sq(from).expect("from square");
    let mut squares: Vec<String> = moves
        .iter()
        .filter(|mv| mv.from() == from)
        .map(|mv| pos.geom.algebraic(mv.to()))
        .collect();
    squares.sort();
    squares
}

#[test]
fn the_board_is_five_files_square_and_the_start_has_seven_moves() {
    let rules = petit();
    let v = rules.variant();
    assert_eq!((v.width, v.height), (5, 5), "petit is 5x5");
    let mut start = rules.start_position();
    assert_eq!(start.fen(v), rules::PETIT_FEN);
    assert!(
        v.castlings.is_empty(),
        "a 5x5 board has no castling in this variant"
    );

    // Five single pawn steps plus the b1 knight's two jumps: the start has no double step and
    // no room for anything else.
    assert_eq!(
        perft(&mut start, rules.as_ref(), 1),
        7,
        "five pawn steps and two knight jumps"
    );
}

#[test]
fn a_pawn_does_not_double_step() {
    let rules = petit();
    assert_eq!(
        targets(rules.as_ref(), rules::PETIT_FEN, "a2"),
        vec!["a3".to_string()],
        "the pawn moves one square: petit has no double step"
    );
}

#[test]
fn a_pawn_promotes_on_the_last_rank() {
    let rules = petit();
    // White pawn e4 one step from the fifth rank; the kings are far away.
    let (pos, moves) = legal(rules.as_ref(), "k4/4P/5/5/K4 w - - 0 1");
    let from = pos.geom.parse_sq("e4").expect("e4");
    let to = pos.geom.parse_sq("e5").expect("e5");
    let promotions: Vec<Move> = moves
        .iter()
        .copied()
        .filter(|mv| mv.from() == from && mv.to() == to && mv.is_promotion())
        .collect();
    assert_eq!(
        promotions.len(),
        4,
        "a pawn promotes to queen, rook, bishop or knight"
    );
}
