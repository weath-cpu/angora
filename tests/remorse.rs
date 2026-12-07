use angora::board::{Move, STATE_CLEAN};
use angora::movegen;
use angora::remorse::GUILTY;
use angora::rules::{self, GameRules};
use angora::search::{self, Limits};
use angora::Side;

fn remorse() -> Box<dyn GameRules> {
    rules::find("remorse").expect("remorse is a built-in")
}

fn position(rules: &dyn GameRules, fen: &str) -> angora::Position {
    rules.position(fen).expect("valid remorse FEN")
}

fn legal(pos: &angora::Position, rules: &dyn GameRules) -> Vec<Move> {
    let mut pos = pos.clone();
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules, &mut moves);
    moves
}

fn find_move(pos: &angora::Position, rules: &dyn GameRules, from: &str, to: &str) -> Option<Move> {
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    legal(pos, rules)
        .into_iter()
        .find(|mv| mv.from() == from && mv.to() == to)
}

fn piece_at(pos: &angora::Position, sq: &str) -> angora::Piece {
    pos.square(pos.geom.parse_sq(sq).expect("square"))
}

#[test]
fn remorse_is_a_builtin_with_the_orthodox_army() {
    let rules = remorse();
    assert_eq!(rules.name(), "remorse");
    assert_eq!(rules.variant().capture_state, Some(GUILTY));
    assert!(rules.checks_apply());
}

#[test]
fn capturing_makes_the_capturer_guilty() {
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/8/8/3RK3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "d1", "d4").expect("rook takes the pawn");
    pos.make(mv, rules.variant());
    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
}

#[test]
fn a_guilty_piece_cannot_capture_but_may_still_move() {
    let rules = remorse();
    // Rxd4 makes the rook guilty; ...Kf8 gives it a second pawn on d6 to try to take.
    let mut pos = position(rules.as_ref(), "4k3/8/3p4/8/3p4/8/8/3RK3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "d1", "d4").expect("rook takes the pawn");
    pos.make(mv, rules.variant());
    let mv = find_move(&pos, rules.as_ref(), "e8", "f8").expect("king steps aside");
    pos.make(mv, rules.variant());

    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
    assert!(
        find_move(&pos, rules.as_ref(), "d4", "d6").is_none(),
        "a guilty rook may not capture"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d4", "e4").is_some(),
        "a guilty rook may still move quietly"
    );
    let mv = find_move(&pos, rules.as_ref(), "d4", "e4").expect("quiet move");
    pos.make(mv, rules.variant());
    assert_eq!(
        piece_at(&pos, "e4").state,
        GUILTY,
        "a quiet move must not absolve the piece"
    );
}

#[test]
fn a_guilt_free_bishop_absolves_an_adjacent_piece() {
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "d1", "d4").expect("rook takes the pawn");
    pos.make(mv, rules.variant());
    let mv = find_move(&pos, rules.as_ref(), "e8", "f8").expect("king steps aside");
    pos.make(mv, rules.variant());

    let bless = find_move(&pos, rules.as_ref(), "c3", "d4").expect("bishop absolves the rook");
    assert!(bless.is_state_change() && bless.new_state() == STATE_CLEAN);
    let bishop = piece_at(&pos, "c3");
    pos.make(bless, rules.variant());
    assert_eq!(piece_at(&pos, "d4").state, STATE_CLEAN);
    assert_eq!(
        piece_at(&pos, "c3"),
        bishop,
        "absolution costs the turn, not the bishop's square"
    );
    let mv = find_move(&pos, rules.as_ref(), "f8", "g8").expect("black king move");
    pos.make(mv, rules.variant());
    assert!(
        find_move(&pos, rules.as_ref(), "d4", "d5").is_some(),
        "the absolved rook moves freely again"
    );
}

#[test]
fn a_guilty_bishop_cannot_move_but_can_absolve_itself() {
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/4K3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "c3", "d4").expect("bishop takes the pawn");
    pos.make(mv, rules.variant());
    let mv = find_move(&pos, rules.as_ref(), "e8", "f8").expect("king steps aside");
    pos.make(mv, rules.variant());

    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
    let d4 = pos.geom.parse_sq("d4").unwrap();
    assert!(
        legal(&pos, rules.as_ref())
            .iter()
            .all(|&m| m.from() != d4 || (m.is_state_change() && m.to() == d4)),
        "a guilty bishop may only absolve itself"
    );
    let bless = find_move(&pos, rules.as_ref(), "d4", "d4").expect("self-absolution");
    assert!(bless.is_state_change() && bless.new_state() == STATE_CLEAN);
    pos.make(bless, rules.variant());
    assert_eq!(piece_at(&pos, "d4").state, STATE_CLEAN);
    let mv = find_move(&pos, rules.as_ref(), "f8", "g8").expect("black king move");
    pos.make(mv, rules.variant());
    assert!(
        legal(&pos, rules.as_ref()).iter().any(|&m| m.from() == d4),
        "an absolved bishop moves again"
    );
}

#[test]
fn guilt_still_gives_check() {
    let rules = remorse();
    // After Rxd4 the guilty rook attacks the king down the d-file, so black is in check.
    let mut pos = position(rules.as_ref(), "3k4/8/8/8/3p4/8/8/3RK3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "d1", "d4").expect("rook takes the pawn");
    pos.make(mv, rules.variant());
    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
    assert!(
        movegen::in_check(&pos, Side::Black, rules.variant()),
        "a guilty piece still attacks the king"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d8", "d7").is_none(),
        "the king may not step onto the guilty rook's file"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d8", "c8").is_some(),
        "the king may still step off the file"
    );
}

#[test]
fn bless_round_trips_through_make_and_unmake() {
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "d1", "d4").expect("capture");
    pos.make(mv, rules.variant());
    let mv = find_move(&pos, rules.as_ref(), "e8", "f8").expect("king move");
    pos.make(mv, rules.variant());
    let hash = pos.hash();
    let fen = pos.fen(rules.variant());
    let bless = find_move(&pos, rules.as_ref(), "c3", "d4").expect("bless");
    pos.make(bless, rules.variant());
    pos.unmake(bless, rules.variant());
    assert_eq!(pos.hash(), hash, "bless must restore the hash");
    assert_eq!(pos.fen(rules.variant()), fen, "bless must restore the FEN");
    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
}

#[test]
fn guilt_survives_a_move_list_replay() {
    // The path `angora move` and UCI `position ... moves` use: parse text against the legal
    // moves, then make. Guilt is rebuilt from the moves, not carried in the FEN.
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1");
    for text in ["d1d4", "e8f8"] {
        let mut legal = Vec::new();
        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let mv = angora::uci::parse_move(rules.variant(), &pos, &legal, text)
            .expect("recorded move parses");
        pos.make(mv, rules.variant());
    }
    assert_eq!(piece_at(&pos, "d4").state, GUILTY);
    assert_eq!(
        pos.last_captured(),
        None,
        "the replay has no current capture"
    );
}

#[test]
fn remorse_rejects_a_state_change_that_is_not_absolution() {
    // The move kind is generic; the rule layer decides which states it may set.
    let rules = remorse();
    let pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1");
    let c3 = pos.geom.parse_sq("c3").unwrap();
    let d4 = pos.geom.parse_sq("d4").unwrap();
    assert!(
        !rules.move_allowed(&pos, Move::state_change(c3, d4, STATE_CLEAN)),
        "the rook is not guilty yet"
    );
    assert!(
        !rules.move_allowed(&pos, Move::state_change(c3, d4, GUILTY)),
        "remorse only absolves, it never marks"
    );
}

#[test]
fn a_bless_is_not_a_capture() {
    let rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1");
    for (from, to) in [("d1", "d4"), ("e8", "f8")] {
        let mv = find_move(&pos, rules.as_ref(), from, to).expect("legal");
        pos.make(mv, rules.variant());
    }
    let bless = find_move(&pos, rules.as_ref(), "c3", "d4").expect("bless");
    pos.make(bless, rules.variant());
    assert_eq!(pos.last_captured(), None);
    assert_eq!(
        pos.last_moved().map(|piece| piece.kind),
        Some(piece_at(&pos, "c3").kind),
        "the bishop is what moved"
    );
}

#[test]
fn search_runs_with_a_bless_move_on_the_board() {
    let mut rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/2B5/8/4K3 w - - 0 1");
    // Bxd4 leaves a guilty bishop whose only move is self-absolution; ...Kf8 returns the turn.
    for (from, to) in [("c3", "d4"), ("e8", "f8")] {
        let mv = find_move(&pos, rules.as_ref(), from, to).expect("legal");
        pos.make(mv, rules.variant());
    }
    let moves = legal(&pos, rules.as_ref());
    assert!(
        moves
            .iter()
            .any(|mv| mv.is_state_change() && mv.from() == mv.to()),
        "the guilty bishop can absolve itself"
    );
    let result = search::search(&mut pos, rules.as_mut(), Limits::depth(3));
    let best = result.best.expect("a move");
    assert!(moves.contains(&best), "search returned an illegal move");
    assert!(
        result.score.abs() < 20_000,
        "quiescence must not invent a terminal score"
    );
}

#[test]
fn search_finds_a_capture_with_a_guilt_free_piece() {
    let mut rules = remorse();
    let mut pos = position(rules.as_ref(), "4k3/8/8/8/3p4/8/8/3RK3 w - - 0 1");
    let result = search::search(&mut pos, rules.as_mut(), Limits::depth(2));
    let best = result.best.expect("a move");
    assert_eq!(
        (best.from(), best.to()),
        (
            pos.geom.parse_sq("d1").unwrap(),
            pos.geom.parse_sq("d4").unwrap()
        ),
        "the engine should take the free pawn"
    );
}
