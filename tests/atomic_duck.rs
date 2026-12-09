//! The two rule-heavy variants: atomic chess and duck chess.
//!
//! Both are checked against something outside this engine rather than against themselves:
//!
//! - Atomic chess is pinned to Fairy-Stockfish's own perft (`UCI_Variant=atomic`, git master,
//!   `go perft N`): 20 / 400 / 8 902 / 197 326 / 4 864 979 from the start position, plus the
//!   hand-built positions below. The counts are committed as data with that citation; the
//!   suite never runs the referee. While the rules were being fixed, 450 positions drawn from
//!   random atomic self-play also matched the referee move for move at perft 2 and 3.
//! - Duck chess has no referee here, so its counts are hand-counted where they can be
//!   (a forced piece move, then a placement on every empty square) and engine regressions
//!   elsewhere.
//!
//! Every case is chosen so that ordinary chess rules would fail it: an exploding capturer,
//! a king that may not be left in check, kings that may touch, a duck that blocks and cannot
//! be taken, and a turn that is not over until the duck has been placed.

use angora::matches::Player;
use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, DrawReason, GameRules, Outcome, WinReason};
use angora::search::{self, Limits};
use angora::{Move, Position, Side};

fn variant(name: &str) -> Box<dyn GameRules> {
    rules::find(name).unwrap_or_else(|| panic!("{name} is not a built-in"))
}

fn legal_moves(rules: &dyn GameRules, pos: &mut Position) -> Vec<Move> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    moves
}

/// The legal move from `from` to `to`, if the position allows it.
fn find(rules: &dyn GameRules, pos: &mut Position, from: &str, to: &str) -> Option<Move> {
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    legal_moves(rules, pos)
        .into_iter()
        .find(|mv| !mv.is_drop() && mv.from() == from && mv.to() == to)
}

fn square(pos: &Position, name: &str) -> angora::Sq {
    pos.geom.parse_sq(name).expect("square")
}

/// Play the move named in coordinate form (`e2e4`, `X@e5`, `e5e6`), returning it.
fn play(rules: &dyn GameRules, pos: &mut Position, text: &str) -> Move {
    let moves = legal_moves(rules, pos);
    let mv = angora::uci::parse_move(rules.variant(), pos, &moves, text)
        .unwrap_or_else(|| panic!("{text} is not legal in {}", pos.fen(rules.variant())));
    pos.make(mv, rules.variant());
    mv
}

// ---------------------------------------------------------------- atomic chess

#[test]
fn atomic_start_position_matches_the_referee() {
    let rules = variant("atomic");
    let mut pos = rules.start_position();
    // No capture is possible before the third ply, so the first three plies are ordinary
    // chess; the fourth is where explosions and touchable kings start to matter. All four
    // numbers are Fairy-Stockfish's (`go perft N` under `UCI_Variant=atomic`).
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 20);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 400);
    assert_eq!(perft(&mut pos, rules.as_ref(), 3), 8_902);
    assert_eq!(perft(&mut pos, rules.as_ref(), 4), 197_326);
}

#[test]
fn atomic_capture_explodes_the_surrounding_pieces() {
    let rules = variant("atomic");
    let mut pos = rules
        .position("4k3/8/2n1b3/3p4/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    // Hand-checked: seven rook moves (b1, c1, a1, d2, d3, d4 and the capture on d5) and four
    // king moves (d2, e2, f1, f2). Both counts are also the referee's.
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 11);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 214);

    let mv = find(rules.as_ref(), &mut pos, "d1", "d5").expect("the rook takes the pawn");
    pos.make(mv, rules.variant());

    // The captured pawn, the knight on c6 and the bishop on e6 are all inside the blast, and
    // the rook that captured explodes with them.
    for name in ["d5", "c6", "e6", "d1"] {
        assert!(
            pos.square(square(&pos, name)).is_empty(),
            "{name} should have been removed by the explosion"
        );
    }
    assert_eq!(
        pos.piece_squares(Side::White),
        &[square(&pos, "e1")],
        "only the white king survives"
    );
    assert_eq!(pos.piece_squares(Side::Black), &[square(&pos, "e8")]);
    assert_eq!(rules.outcome(&pos), None, "both kings survived");
}

#[test]
fn atomic_pawn_capture_explodes_the_capturing_pawn() {
    let rules = variant("atomic");
    // e4xd5: the captured pawn and the capturing pawn both leave the board; the black pawn on
    // c6 is next to the blast but is a bystander, so it survives.
    let mut pos = rules
        .position("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 7);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 53);

    let mv = find(rules.as_ref(), &mut pos, "e4", "d5").expect("the pawn captures on d5");
    pos.make(mv, rules.variant());
    assert!(
        pos.square(square(&pos, "d5")).is_empty(),
        "the capturing pawn explodes with its victim"
    );
    assert!(pos.square(square(&pos, "e4")).is_empty());
    assert!(
        !pos.square(square(&pos, "c6")).is_empty(),
        "a pawn next to the blast is immune"
    );
    assert_eq!(
        pos.piece_squares(Side::White),
        &[square(&pos, "e1")],
        "white has no pawn left"
    );
}

#[test]
fn atomic_kings_may_touch_because_a_king_can_never_capture() {
    let rules = variant("atomic");
    let mut pos = rules
        .position("8/8/8/4k3/8/4K3/8/8 w - - 0 1")
        .expect("valid FEN");
    // Eight king moves, including e3-e4, which puts the kings side by side. In orthodox chess
    // the same position allows five, because a king may not stand next to another.
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 8);
    assert!(
        find(rules.as_ref(), &mut pos, "e3", "e4").is_some(),
        "the kings may stand next to each other"
    );
    let touching = rules
        .position("8/8/8/8/4k3/4K3/8/8 w - - 0 1")
        .expect("valid FEN");
    assert!(
        !movegen::in_check(&touching, Side::White, rules.variant()),
        "touching kings are not in check"
    );

    let orth = variant("orthodox");
    let mut same = orth
        .position("8/8/8/4k3/8/4K3/8/8 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(perft(&mut same, orth.as_ref(), 1), 5, "ordinary chess");
    assert_eq!(
        find(orth.as_ref(), &mut same, "e3", "e4"),
        None,
        "ordinary kings may not touch"
    );
}

#[test]
fn atomic_king_may_not_be_left_in_check() {
    let rules = variant("atomic");
    // The bishop is the only piece between the rook on d8 and the king on d1, so every bishop
    // move is illegal: atomic chess still has check, and a king may not be left in it.
    let mut pos = rules
        .position("3rk3/8/8/8/8/8/3B4/3K4 w - - 0 1")
        .expect("valid FEN");
    assert!(
        !movegen::in_check(&pos, Side::White, rules.variant()),
        "the bishop still blocks the rook, so white is not in check yet"
    );
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 52);
    let bishop_square = square(&pos, "d2");
    assert!(
        legal_moves(rules.as_ref(), &mut pos)
            .iter()
            .all(|mv| mv.from() != bishop_square),
        "a pinned bishop may not move"
    );

    // An attacked king may not capture its attacker either: a capturing king would explode
    // itself, so the check has to be answered some other way.
    let mut checked = rules
        .position("4k3/8/8/3p4/4K3/8/8/8 w - - 0 1")
        .expect("valid FEN");
    assert!(movegen::in_check(&checked, Side::White, rules.variant()));
    assert_eq!(
        find(rules.as_ref(), &mut checked, "e4", "d5"),
        None,
        "kings never capture"
    );
    assert!(
        !legal_moves(rules.as_ref(), &mut checked).is_empty(),
        "the king still has squares to run to"
    );
}

#[test]
fn atomic_exploding_the_enemy_king_wins_even_while_in_check() {
    let rules = variant("atomic");
    // The white king is in check down the a-file, but Rxg7 explodes the black king on h8
    // first: a lost king cannot answer a check, so the move is legal and the game is over.
    let mut pos = rules
        .position("r6k/6p1/8/8/8/8/8/K5R1 w - - 0 1")
        .expect("valid FEN");
    assert!(movegen::in_check(&pos, Side::White, rules.variant()));
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 34);
    let mv = find(rules.as_ref(), &mut pos, "g1", "g7").expect("the winning explosion is legal");
    pos.make(mv, rules.variant());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::KingCaptured,
        })
    );
}

#[test]
fn atomic_kings_never_capture_and_never_blow_themselves_up() {
    let rules = variant("atomic");

    // A king may not take the pawn in front of it: the explosion would destroy the king.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        find(rules.as_ref(), &mut pos, "e1", "e2"),
        None,
        "kings cannot capture"
    );

    // A rook capture whose blast would reach its own king is illegal, not losing.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R2pK3 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        find(rules.as_ref(), &mut pos, "a1", "d1"),
        None,
        "a capture that explodes the mover's own king is illegal"
    );
    // The same capture with the king out of the blast is legal, so the rule is about the
    // king and not about the capture itself.
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R2p3K w - - 0 1")
        .expect("valid FEN");
    assert!(
        find(rules.as_ref(), &mut pos, "a1", "d1").is_some(),
        "with the king on h1 the rook may take the pawn"
    );
}

#[test]
fn atomic_checkmates_a_king_whose_saving_capture_would_explode_it() {
    let rules = variant("atomic");
    // Qg7 checks the black king on h8. Taking the queen with the rook on g8 is legal in
    // ordinary chess, but the blast on g7 also covers h8, so the capture would explode the
    // black king and is illegal here. Black has no other reply, so this is checkmate.
    let fen = "6rk/6Q1/8/8/8/8/8/K7 b - - 0 1";
    let mut pos = rules.position(fen).expect("valid FEN");
    assert!(movegen::in_check(&pos, Side::Black, rules.variant()));
    assert_eq!(
        find(rules.as_ref(), &mut pos, "g8", "g7"),
        None,
        "the rook may not take the queen: the blast would reach its own king"
    );
    assert_eq!(
        perft(&mut pos, rules.as_ref(), 1),
        0,
        "black has no legal reply at all"
    );
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Checkmate,
        }),
        "a checked side with no legal move is mated"
    );

    // The same position in ordinary chess: the rook takes the queen, so it is not mate. This
    // is the atomic blast rule and nothing else.
    let orth = variant("orthodox");
    let mut same = orth.position(fen).expect("valid FEN");
    assert!(
        find(orth.as_ref(), &mut same, "g8", "g7").is_some(),
        "ordinary chess can take the checking queen"
    );
    assert_eq!(
        orth.outcome(&same),
        None,
        "ordinary chess is not mated in this position"
    );
}

#[test]
fn atomic_exploding_the_enemy_king_wins() {
    let rules = variant("atomic");
    let mut pos = rules
        .position("3rk3/8/8/8/8/8/8/3RK3 w - - 0 1")
        .expect("valid FEN");
    let mv = find(rules.as_ref(), &mut pos, "d1", "d8").expect("the rook takes the rook");
    pos.make(mv, rules.variant());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::KingCaptured,
        }),
        "the blast on d8 reaches the black king on e8"
    );
}

// ---------------------------------------------------------------- duck chess

#[test]
fn duck_blocks_a_sliding_piece_and_cannot_be_captured() {
    let rules = variant("duckchess");
    // A black duck (lowercase, it belongs to whoever last placed it) sits on a4.
    let mut pos = rules
        .position("4k3/8/8/8/x7/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    // Ten piece moves (five rook, five king) and then a placement on any of the 60 empty
    // squares, which is the hand-checked depth-two count.
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 10);
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 600);
    assert!(
        find(rules.as_ref(), &mut pos, "a1", "a2").is_some(),
        "the rook still moves up to the duck"
    );
    assert!(
        find(rules.as_ref(), &mut pos, "a1", "a3").is_some(),
        "a3 is in front of the duck"
    );
    assert_eq!(
        find(rules.as_ref(), &mut pos, "a1", "a4"),
        None,
        "the duck cannot be captured"
    );
    assert_eq!(
        find(rules.as_ref(), &mut pos, "a1", "a5"),
        None,
        "the duck blocks the file"
    );
}

#[test]
fn duck_placement_is_a_second_phase_of_every_turn() {
    let rules = variant("duckchess");
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    let start = pos.clone();
    assert_eq!(legal_moves(rules.as_ref(), &mut pos).len(), 15);

    // A piece move does not hand over the turn: it hands over to the duck.
    let rook = find(rules.as_ref(), &mut pos, "a1", "a2").expect("the rook moves");
    pos.make(rook, rules.variant());
    assert!(pos.duck_pending, "the duck is owed after the piece move");
    assert_eq!(
        pos.turn,
        Side::White,
        "the mover still has to place the duck"
    );
    let placements = legal_moves(rules.as_ref(), &mut pos);
    assert_eq!(
        placements.len(),
        61,
        "every empty square is a legal duck placement"
    );
    assert!(
        placements.iter().all(|mv| mv.is_drop()),
        "the first placement is a drop; nothing else may move while the duck is owed"
    );

    // Place the duck, which finally passes the turn.
    let duck = rules.variant().duck_kind.expect("a duck kind");
    let target = square(&pos, "e5");
    let placement = placements
        .into_iter()
        .find(|mv| mv.to() == target)
        .expect("e5 is an empty square");
    assert_eq!(placement.aux(), duck);
    pos.make(placement, rules.variant());
    assert!(!pos.duck_pending, "the phase is complete");
    assert_eq!(pos.turn, Side::Black);
    assert_eq!(pos.square(target).kind, duck, "the duck is on e5");

    // Black must move a piece: the duck is not Black's to move, and it cannot be captured.
    let replies = legal_moves(rules.as_ref(), &mut pos);
    assert!(
        replies
            .iter()
            .all(|mv| mv.from() != target && mv.to() != target),
        "the duck is inert on Black's piece move"
    );

    // A FEN of a pending position round-trips its phase.
    let mut pending = start;
    pending.make(rook, rules.variant());
    let fen = pending.fen(rules.variant());
    assert!(fen.ends_with(" +"), "pending is written in the FEN: {fen}");
    let reloaded = rules.position(&fen).expect("the pending FEN loads");
    assert!(reloaded.duck_pending);
    assert_eq!(reloaded.hash(), pending.hash(), "the phase is hashed");
}

#[test]
fn duck_a_missing_placement_blocks_every_other_move() {
    let rules = variant("duckchess");
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    let rook = find(rules.as_ref(), &mut pos, "a1", "a2").expect("the rook moves");
    pos.make(rook, rules.variant());

    // The turn is not over: the piece move that opened it is refused, and the mover cannot
    // simply pass, because a pass would skip the placement.
    assert!(
        !rules.move_allowed(&pos, rook),
        "a piece may not move while the duck is owed"
    );
    assert!(!rules.allows_null_move(), "a pass would skip the placement");
    // And the generator offers placements only.
    let moves = legal_moves(rules.as_ref(), &mut pos);
    assert!(!moves.is_empty());
    assert!(
        moves.iter().all(|mv| mv.is_drop()),
        "only placements are legal while the duck is owed"
    );
}

#[test]
fn duck_a_placement_may_not_land_on_an_occupied_square() {
    let rules = variant("duckchess");
    let duck = rules.variant().duck_kind.expect("a duck kind");
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    let rook = find(rules.as_ref(), &mut pos, "a1", "a2").expect("the rook moves");
    pos.make(rook, rules.variant());

    for name in ["a2", "e1", "e8"] {
        let occupied = square(&pos, name);
        assert!(
            !rules.move_allowed(&pos, Move::drop(duck, occupied)),
            "the duck may not be dropped on the occupied square {name}"
        );
        assert!(
            legal_moves(rules.as_ref(), &mut pos)
                .iter()
                .all(|mv| mv.to() != occupied),
            "no legal placement targets {name}"
        );
    }
    // The empty squares are exactly the possible placements: 64 minus the three occupied.
    assert_eq!(legal_moves(rules.as_ref(), &mut pos).len(), 61);

    // The same holds once the duck is on the board, when a placement becomes a move of the
    // duck: the black king on e7 is occupied, so the duck may not be moved onto it.
    play(rules.as_ref(), &mut pos, "X@d4");
    play(rules.as_ref(), &mut pos, "e8e7");
    assert!(pos.duck_pending);
    assert_eq!(pos.turn, Side::Black, "black still owes the placement");
    let occupied = square(&pos, "e7");
    assert!(
        legal_moves(rules.as_ref(), &mut pos)
            .iter()
            .all(|mv| mv.to() != occupied),
        "a duck move may not land on an occupied square"
    );
    assert!(
        legal_moves(rules.as_ref(), &mut pos)
            .iter()
            .all(|mv| pos.square(mv.from()).kind == duck),
        "the only pieces that may move now are the duck"
    );
}

#[test]
fn duck_moving_the_duck_may_not_expose_the_movers_king() {
    let rules = variant("duckchess");
    // The duck on e4 is all that stands between the black rook on e8 and the white king on
    // e1, so moving it off the file would put White in check. Ordinary check rules apply to
    // the duck phase too: the placement that exposes the mover's king is illegal.
    let mut pos = rules
        .position("4r1k1/8/8/8/4x3/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    assert!(
        !movegen::in_check(&pos, Side::White, rules.variant()),
        "the duck shields the white king"
    );
    play(rules.as_ref(), &mut pos, "a1a2");
    assert!(pos.duck_pending, "white owes the duck placement");

    let duck_square = square(&pos, "e4");
    let placements = legal_moves(rules.as_ref(), &mut pos);
    assert!(
        placements.iter().any(|mv| mv.from() == duck_square),
        "the duck itself is the piece that moves in this phase"
    );
    assert!(
        placements.iter().all(|mv| mv.to() != square(&pos, "d4")),
        "d4 would open the e-file and expose the white king"
    );
    let shield = placements
        .iter()
        .copied()
        .find(|mv| mv.to() == square(&pos, "e6"))
        .expect("e6 keeps the duck between the rook and the king");
    pos.make(shield, rules.variant());
    assert!(
        !movegen::in_check(&pos, Side::White, rules.variant()),
        "the duck still shields the king on e6"
    );
    assert_eq!(pos.turn, Side::Black, "the placement completed the turn");

    // With the phase complete the duck may not move again; only a piece move opens the next
    // placement, which is whose turn the duck belongs to.
    let duck_now = square(&pos, "e6");
    assert!(
        legal_moves(rules.as_ref(), &mut pos)
            .iter()
            .all(|mv| mv.from() != duck_now),
        "the duck only moves while it is owed"
    );
}

#[test]
fn duck_start_position_places_a_duck_after_every_move() {
    let rules = variant("duckchess");
    let mut pos = rules.start_position();
    assert_eq!(perft(&mut pos, rules.as_ref(), 1), 20);
    // 20 piece moves, each followed by a placement on any of the 32 empty squares.
    assert_eq!(perft(&mut pos, rules.as_ref(), 2), 20 * 32);
    // Engine counts for the deeper plies, kept as regressions: the duck blocks the odd move.
    assert_eq!(perft(&mut pos, rules.as_ref(), 3), 12_240);
    assert_eq!(perft(&mut pos, rules.as_ref(), 4), 379_440);
}

#[test]
fn duck_mate_ends_the_turn_before_the_placement() {
    let rules = variant("duckchess");
    // Qe8 is mate: the black king on g8 has no square left, and the placement that follows the
    // move cannot rescue it, so the game is over the moment the queen lands.
    let mut pos = rules
        .position("6k1/5ppp/8/8/8/8/8/4Q1K1 w - - 0 1")
        .expect("valid FEN");
    assert_eq!(rules.outcome(&pos), None);
    let mv = find(rules.as_ref(), &mut pos, "e1", "e8").expect("the queen reaches e8");
    pos.make(mv, rules.variant());
    assert!(
        pos.duck_pending,
        "the mover still owes a placement under ordinary rules"
    );
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Checkmate,
        }),
        "mate is decided by the piece move, before the duck is placed"
    );
}

#[test]
fn duck_stalemate_is_a_draw() {
    let rules = variant("duckchess");
    // The black king on h8 has no legal piece move and is not in check. A placement cannot be
    // played on its own, so this is stalemate rather than a move.
    let mut pos = rules
        .position("7k/8/6Q1/8/8/8/8/K7 b - - 0 1")
        .expect("valid FEN");
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Draw(DrawReason::Stalemate))
    );
    assert!(
        !movegen::has_legal_move(&mut pos, rules.as_ref()),
        "no piece move is left, and the duck may not be placed without one"
    );
}

#[test]
fn duck_placements_round_trip_through_move_text() {
    let rules = variant("duckchess");
    let mut pos = rules
        .position("4k3/8/8/8/8/8/8/R3K3 w - - 0 1")
        .expect("valid FEN");
    let rook = find(rules.as_ref(), &mut pos, "a1", "a2").expect("the rook moves");
    pos.make(rook, rules.variant());
    let moves = legal_moves(rules.as_ref(), &mut pos);
    let target = square(&pos, "e5");
    let placement = moves
        .iter()
        .copied()
        .find(|mv| mv.to() == target)
        .expect("e5 is empty");
    let text = angora::uci::move_text(&pos, rules.variant(), placement);
    assert_eq!(text, "X@e5");
    assert_eq!(
        angora::uci::parse_move(rules.variant(), &pos, &moves, &text),
        Some(placement)
    );
}

#[test]
fn duck_games_survive_a_pgn_save_and_replay() {
    let rules = variant("duckchess");
    let mut pos = rules.start_position();
    // A real duck game: every turn is a piece move and then the duck, first a drop and then a
    // relocation, so the saved text has to carry the phase as well as the moves.
    let moves: Vec<Move> = [
        "e2e4", "X@e5", "d7d5", "e5e6", "g1f3", "e6h4", "b8c6", "h4a4",
    ]
    .iter()
    .map(|text| play(rules.as_ref(), &mut pos, text))
    .collect();
    let game = angora::pgn::Game {
        tags: vec![("Event".into(), "duck round trip".into())],
        start_fen: rules.start_fen().into(),
        moves: moves.clone(),
        result: "*".into(),
    };
    let text = angora::pgn::write(&[game], rules.as_ref()).expect("the game is writable");
    // The piece move opens each turn and its placement follows without a number of its own.
    assert!(
        text.contains("1. e4 X@e5 1... d5 Xe6 2. Nf3 Xh4 2... Nc6 Xa4"),
        "duck movetext: {text}"
    );

    let games = angora::pgn::parse(&text, rules.as_ref()).expect("the saved game replays");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].moves, moves, "every move survives the round trip");

    // Replaying the parsed game has to land on the same board, duck square and phase.
    let mut replay = rules.position(&games[0].start_fen).expect("start position");
    for &mv in &games[0].moves {
        replay.make(mv, rules.variant());
    }
    assert_eq!(replay.fen(rules.variant()), pos.fen(rules.variant()));

    // A game can also begin in the middle of a duck turn; the FEN tag carries the phase.
    let mut pending = rules.start_position();
    play(rules.as_ref(), &mut pending, "e2e4");
    let start_fen = pending.fen(rules.variant());
    assert!(
        start_fen.ends_with(" +"),
        "pending phase in the FEN: {start_fen}"
    );
    let placement = play(rules.as_ref(), &mut pending, "X@d4");
    let game = angora::pgn::Game {
        tags: vec![("Event".into(), "duck from a pending FEN".into())],
        start_fen: start_fen.clone(),
        moves: vec![placement],
        result: "*".into(),
    };
    let text = angora::pgn::write(&[game], rules.as_ref()).expect("the pending game is writable");
    assert!(text.contains("1. X@d4"), "pending movetext: {text}");
    let games = angora::pgn::parse(&text, rules.as_ref()).expect("the pending game replays");
    assert_eq!(games[0].moves, vec![placement]);
    assert_eq!(games[0].start_fen, start_fen);
    let mut replay = rules
        .position(&games[0].start_fen)
        .expect("pending position");
    replay.make(placement, rules.variant());
    assert_eq!(replay.fen(rules.variant()), pending.fen(rules.variant()));
}

// ---------------------------------------------------------------- full games

/// Play a whole game with the engine on both sides, checking every move it chooses against the
/// legal list and scoring every position on the way. Returns the terminal outcome and the
/// number of plies played.
fn self_play_to_the_end(rules: &dyn GameRules, depth: u32, max_plies: usize) -> (Outcome, usize) {
    let mut pos = rules.start_position();
    for ply in 0..max_plies {
        // The evaluation runs at every leaf of the search, so calling it on every position the
        // engine reaches keeps a panic there a test failure rather than a crash mid-game.
        let _ = rules.evaluate(&pos);
        if let Some(outcome) = rules.outcome(&pos) {
            return (outcome, ply);
        }
        let mut legal = Vec::new();
        movegen::generate_legal_into(&mut pos, rules, &mut legal);
        assert!(
            !legal.is_empty(),
            "no legal move but no outcome in {} at {}",
            rules.name(),
            pos.fen(rules.variant())
        );
        let result = search::search(&mut pos, rules, Limits::depth(depth));
        let mv = result
            .best
            .unwrap_or_else(|| panic!("the search found no move in {}", rules.name()));
        assert!(
            legal.contains(&mv),
            "{} played an illegal move at {}",
            rules.name(),
            pos.fen(rules.variant())
        );
        pos.make(mv, rules.variant());
    }
    panic!(
        "{} did not reach a terminal position in {max_plies} plies",
        rules.name()
    );
}

#[test]
fn atomic_game_reaches_a_terminal_state_without_an_illegal_move() {
    let rules = variant("atomic");
    let (outcome, plies) = self_play_to_the_end(rules.as_ref(), 2, 400);
    assert!(
        matches!(outcome, Outcome::Win { .. } | Outcome::Draw(_)),
        "atomic game ended with {outcome:?} after {plies} plies"
    );
    assert!(plies > 4, "implausibly short game: {plies} plies");
}

#[test]
fn duck_game_reaches_a_terminal_state_without_an_illegal_move() {
    let rules = variant("duckchess");
    let (outcome, plies) = self_play_to_the_end(rules.as_ref(), 2, 1000);
    assert!(
        matches!(outcome, Outcome::Win { .. } | Outcome::Draw(_)),
        "duck game ended with {outcome:?} after {plies} plies"
    );
    assert!(plies > 4, "implausibly short game: {plies} plies");
}

#[test]
fn a_match_engine_plays_both_variants_to_a_result() {
    // The same path a real match takes: the search hands its move to the game loop, which
    // replays it and reports the outcome.
    for name in ["atomic", "duckchess"] {
        let rules = variant(name);
        let limits = Limits::depth(1);
        let (outcome, plies) = angora::matches::play_game(
            rules.as_ref(),
            rules.start_fen(),
            Player::Engine(limits),
            Player::Engine(limits),
            600,
        )
        .unwrap_or_else(|e| panic!("{name} match failed: {e}"));
        assert!(
            outcome.is_some(),
            "{name} match stopped without an outcome after {plies} plies"
        );
    }
}
