use angora::movegen;
use angora::piece::Side;
use angora::predator::PredatorRules;
use angora::rules::{self, DrawReason, GameRules, Outcome, WinReason};
use angora::search::{self, Limits};
use angora::{Move, Position};

fn predator() -> Box<dyn GameRules> {
    rules::find("predator").expect("predator is a built-in")
}

fn position(rules: &dyn GameRules, fen: &str) -> Position {
    rules.position(fen).expect("valid predator FEN")
}

fn legal(pos: &Position, rules: &dyn GameRules) -> Vec<Move> {
    let mut pos = pos.clone();
    let mut moves = Vec::new();
    movegen::generate_legal_into(&mut pos, rules, &mut moves);
    moves
}

fn find_move(pos: &Position, rules: &dyn GameRules, from: &str, to: &str) -> Option<Move> {
    let from = pos.geom.parse_sq(from).expect("from square");
    let to = pos.geom.parse_sq(to).expect("to square");
    legal(pos, rules)
        .into_iter()
        .find(|mv| mv.from() == from && mv.to() == to)
}

#[test]
fn predator_is_a_builtin() {
    let rules = predator();
    assert_eq!(rules.name(), "predator");
    assert!(!rules.checks_apply());
    assert!(!rules.allows_null_move());
    assert!(rules.start_position().squares.iter().any(|p| !p.is_empty()));
}

#[test]
fn king_can_be_attacked_but_not_captured() {
    let rules = predator();
    // White's king is attacked by the e2 rook, but the position is not a check or mate.
    let pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/4r3/1P2K3 w - - 0 1");
    assert!(movegen::in_check(&pos, Side::White, rules.variant()));
    assert!(rules.outcome(&pos).is_none(), "checks are not terminal");

    // A king may step into an attacked square; only capturing a king is forbidden.
    let pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/3r4/1P2K3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "e1", "d1").is_some(),
        "the king can move into the rook's attack"
    );

    let pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/4R3/1P2K3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "e2", "e8").is_none(),
        "the king is never capturable"
    );
}

#[test]
fn only_a_king_may_capture_the_queen() {
    let rules = predator();
    let pos = position(rules.as_ref(), "3qk3/7p/8/8/8/8/P7/3RK3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d8").is_none(),
        "a rook may not capture the queen"
    );

    let pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/4q3/1P2K3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "e1", "e2").expect("king takes queen");
    let mut pos = pos;
    pos.make(mv, rules.variant());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::QueenCaptured,
        })
    );
}

#[test]
fn queen_must_take_a_non_rook_capture() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/7p/8/3p4/8/8/P7/3QK3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d5").is_some(),
        "the queen's capture is available"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d2").is_none(),
        "a quiet queen move is illegal while a non-rook capture exists"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "a2", "a3").is_none(),
        "a pawn may not move while the queen has a capture"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "e1", "e2").is_none(),
        "the king may not move while the queen has a capture"
    );
}

#[test]
fn queen_cannot_capture_a_rook() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/7p/8/3r4/8/8/P7/3QK3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d5").is_none(),
        "a queen may never capture a rook"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d2").is_some(),
        "a rook is not a capture that forces the queen"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "a2", "a3").is_some(),
        "other pieces may move when the only queen capture is illegal"
    );

    // A rook and a pawn are both on queen lines: the pawn is forced, the rook is still off.
    let pos = position(rules.as_ref(), "4k3/7p/8/3p3r/8/8/P7/3QK3 w - - 0 1");
    assert!(find_move(&pos, rules.as_ref(), "d1", "d5").is_some());
    assert!(find_move(&pos, rules.as_ref(), "d1", "h5").is_none());
    assert!(find_move(&pos, rules.as_ref(), "d1", "d2").is_none());
}

#[test]
fn queen_may_choose_between_captures() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/7p/8/3p3p/8/8/P7/3QK3 w - - 0 1");
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d5").is_some(),
        "the pawn on the file is a legal queen capture"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "h5").is_some(),
        "the pawn on the diagonal is a legal queen capture"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "d1", "d2").is_none(),
        "a quiet queen move is illegal while either capture exists"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "a2", "a3").is_none(),
        "no other piece may move while either capture exists"
    );
}

#[test]
fn queen_must_capture_even_when_the_king_recaptures() {
    let rules = predator();
    // Qxd7 is mandatory, although the e8 king can recapture the queen and win. The h7
    // pawn keeps Black from losing by named-piece extinction immediately after Qxd7.
    let pos = position(rules.as_ref(), "4k3/3p3p/8/8/8/8/P7/3QK3 w - - 0 1");
    let queen_takes = find_move(&pos, rules.as_ref(), "d1", "d7").expect("Qxd7 is legal");
    assert!(
        find_move(&pos, rules.as_ref(), "a2", "a3").is_none(),
        "the pawn cannot wait while Qxd7 is available"
    );
    assert!(
        find_move(&pos, rules.as_ref(), "e1", "e2").is_none(),
        "the king cannot wait while Qxd7 is available"
    );

    let mut pos = pos;
    pos.make(queen_takes, rules.variant());
    let king_takes = find_move(&pos, rules.as_ref(), "e8", "d7").expect("Kxd7 recaptures");
    pos.make(king_takes, rules.variant());
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::Black,
            reason: WinReason::QueenCaptured,
        })
    );
}

#[test]
fn predator_pawns_only_underpromote() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/P6p/8/8/8/8/8/4K3 w - - 0 1");
    let promotions: Vec<char> = legal(&pos, rules.as_ref())
        .into_iter()
        .filter(|mv| mv.is_promotion())
        .map(|mv| {
            rules
                .variant()
                .piece(Side::White, mv.promo())
                .sym
                .to_ascii_lowercase()
        })
        .collect();
    assert_eq!(
        promotions,
        vec!['r', 'b', 'n'],
        "the only legal promotions are rook, bishop and knight"
    );
    assert!(
        !promotions.contains(&'q'),
        "queen promotion is forbidden in Predator"
    );
}

#[test]
fn named_piece_extinction_wins() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/8/8/8/8/8/P7/4K3 w - - 0 1");
    assert_eq!(
        rules.outcome(&pos),
        Some(Outcome::Win {
            winner: Side::White,
            reason: WinReason::Extinction,
        })
    );
}

#[test]
fn predator_start_has_no_immediate_outcome() {
    let rules = predator();
    assert_eq!(rules.outcome(&rules.start_position()), None);
    assert!(!matches!(
        rules.outcome(&rules.start_position()),
        Some(Outcome::Draw(DrawReason::Stalemate))
    ));
}

#[test]
fn predator_leaf_eval_scores_terminal_wins() {
    let rules = predator();
    let pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/4q3/1P2K3 w - - 0 1");
    let mv = find_move(&pos, rules.as_ref(), "e1", "e2").expect("king takes queen");
    let mut pos = pos;
    pos.make(mv, rules.variant());
    assert!(
        rules.evaluate(&pos) < -20_000,
        "the losing side must see a terminal score"
    );
    assert!(
        PredatorRules::baseline().evaluate(&pos) > -20_000,
        "the baseline evaluator must remain the ordinary evaluator"
    );
    assert!(
        PredatorRules::new().terminal_score(&pos, 3).unwrap() < -20_000,
        "the terminal score survives after the capture is no longer the last move"
    );

    let extinct = position(rules.as_ref(), "4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    assert!(
        rules.evaluate(&extinct) < -20_000,
        "named-piece extinction is terminal at a leaf too"
    );
}

#[test]
fn forced_queen_captures_are_not_bonused_at_a_leaf() {
    // The forced-capture leaf bonus was measured as noise and cut; the rule still forces
    // the capture, but the evaluator no longer pays for it.
    let pos = position(predator().as_ref(), "4k3/7p/8/3p4/8/8/PP6/3QK3 w - - 0 1");
    assert_eq!(
        PredatorRules::new().evaluate(&pos),
        PredatorRules::terminal().evaluate(&pos),
        "no leaf term separates the default from terminal scoring here"
    );
}

#[test]
fn exposed_queens_are_not_scored_at_a_leaf() {
    // The queen-safety leaf term did not clear the 95% rule at both budgets and was cut;
    // the shipped evaluator is terminal scoring plus the ordinary evaluator.
    let pos = position(predator().as_ref(), "1n2k3/4Q3/8/8/8/8/P7/4K3 w - - 0 1");
    assert_eq!(
        PredatorRules::new().evaluate(&pos),
        PredatorRules::terminal().evaluate(&pos),
        "no leaf term separates the default from terminal scoring here"
    );
}

#[test]
fn predator_search_takes_the_winning_queen_capture() {
    let mut rules = predator();
    let mut pos = position(rules.as_ref(), "4k3/7p/8/8/8/8/4q3/1P2K3 w - - 0 1");
    let result = search::search(&mut pos, rules.as_mut(), Limits::depth(2));
    let best = result.best.expect("a move");
    assert_eq!((best.from(), best.to()), {
        let from = pos.geom.parse_sq("e1").unwrap();
        let to = pos.geom.parse_sq("e2").unwrap();
        (from, to)
    });
}

#[test]
fn predator_disables_null_move() {
    assert!(!PredatorRules::new().allows_null_move());
}
