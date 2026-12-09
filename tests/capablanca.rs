//! Capablanca chess: a 10x8 board whose army adds an archbishop (bishop plus knight) and a
//! chancellor (rook plus knight).
//!
//! The board and the compound pieces are variant data, so these tests pin the rules the data
//! describes: the wider board, both halves of each compound piece, a rook half that cannot
//! jump, and a castle that moves the king across to the rook's side.

use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules};
use angora::Move;

fn capa() -> Box<dyn GameRules> {
    rules::find("capablanca").expect("capablanca is a built-in")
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
fn the_board_is_ten_files_wide_and_the_start_has_the_compound_pieces() {
    let rules = capa();
    let v = rules.variant();
    assert_eq!((v.width, v.height), (10, 8), "Capablanca is 10x8");
    let mut start = rules.start_position();
    assert_eq!(start.fen(v), rules::CAPABLANCA_FEN);

    // Ten pawns with a double step (20), two knights with two moves each (4), and the knight
    // half of each archbishop on c1 and h1 (4). The rooks, queen, bishops and king are boxed in.
    assert_eq!(
        perft(&mut start, rules.as_ref(), 1),
        28,
        "the start must have ten double-stepping pawns and four knight-half moves"
    );
}

#[test]
fn an_archbishop_moves_like_a_bishop_and_a_knight() {
    let rules = capa();
    let squares = targets(rules.as_ref(), "6k3/10/10/10/4A5/10/10/K9 w - - 0 1", "e4");
    assert_eq!(
        squares.len(),
        22,
        "14 bishop squares plus 8 knight jumps: {squares:?}"
    );
    for expected in ["i8", "a8", "h1", "b1", "g5", "c5", "f6", "d6"] {
        assert!(
            squares.iter().any(|sq| sq == expected),
            "{expected} is missing from the archbishop's moves: {squares:?}"
        );
    }
    assert!(
        !squares.iter().any(|sq| sq == "a4"),
        "an archbishop has no rook moves: {squares:?}"
    );
}

#[test]
fn a_chancellor_moves_like_a_rook_and_a_knight_and_cannot_jump() {
    let rules = capa();
    let squares = targets(rules.as_ref(), "6k3/10/10/10/4C5/10/10/K9 w - - 0 1", "e4");
    assert_eq!(
        squares.len(),
        24,
        "16 rook squares plus 8 knight jumps: {squares:?}"
    );
    assert!(squares.iter().any(|sq| sq == "g5"));
    assert!(
        !squares.iter().any(|sq| sq == "f5"),
        "a chancellor has no bishop moves: {squares:?}"
    );

    // One own pawn on e6 stops the rook half at e5; the knight half still jumps over it.
    let squares = targets(rules.as_ref(), "6k3/10/4P5/10/4C5/10/10/K9 w - - 0 1", "e4");
    assert_eq!(
        squares.len(),
        21,
        "13 rook squares (e6 blocked) plus the 8 knight jumps: {squares:?}"
    );
    assert!(
        !squares.iter().any(|sq| sq == "e7"),
        "the rook half may not jump the pawn: {squares:?}"
    );
}

#[test]
fn castling_moves_the_king_across_to_the_rook() {
    let rules = capa();
    let (mut pos, moves) = legal(rules.as_ref(), "6k3/10/10/10/10/10/10/5K3R w K - 0 1");
    let from = pos.geom.parse_sq("f1").expect("f1");
    let to = pos.geom.parse_sq("h1").expect("h1");
    let castle = moves
        .iter()
        .copied()
        .find(|mv| mv.from() == from && mv.to() == to)
        .expect("the kingside castle is legal with g1, h1 and i1 empty");
    assert!(castle.is_castle(), "the two-square king move is a castle");
    pos.make(castle, rules.variant());
    assert!(
        pos.fen(rules.variant())
            .starts_with("6k3/10/10/10/10/10/10/6RK2 b - -"),
        "the king lands on h1, the rook on g1 and the right is gone: {}",
        pos.fen(rules.variant())
    );
}
