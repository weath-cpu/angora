use std::time::Duration;

use angora::rules::{self, GameRules};
use angora::search::{self, Limits};

fn search_fen(fen: &str, depth: u32) -> (Option<String>, i32) {
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.position(fen).expect("valid FEN");
    let result = search::search(&mut pos, rules.as_ref(), Limits::depth(depth));
    let best = result.best.map(|mv| {
        format!(
            "{}{}",
            pos.geom.algebraic(mv.from()),
            pos.geom.algebraic(mv.to())
        )
    });
    (best, result.score)
}

#[test]
fn finds_mate_in_one() {
    let (best, score) = search_fen("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", 3);
    assert_eq!(best.as_deref(), Some("a1a8"), "engine should play Ra8#");
    assert!(score > 29_000, "mate score expected, got {score}");
}

#[test]
fn finds_mate_in_one_at_a_quiescence_leaf() {
    // A depth-1 search leaves the reply after Ra8# at the quiescence horizon. Quiescence
    // must recognise the checkmate there instead of standing pat.
    let (best, score) = search_fen("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", 1);
    assert_eq!(best.as_deref(), Some("a1a8"), "engine should play Ra8#");
    assert!(
        score > 29_000,
        "mate score expected at depth 1, got {score}"
    );
}

#[test]
fn depth_six_search_tree_is_unchanged() {
    // The CLI's deterministic depth-6 benchmark. Pin-aware SEE and then the LMR check guard
    // changed the tree deliberately: 34,515 before SEE, 34,443 after SEE, and 34,681 after
    // checking moves were kept at full width. The single en-passant rule then removed a
    // mobility target that no pawn could use, so the tree is 33,405 (the score and move are
    // unchanged, because the start position marks no en-passant square).
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.start_position();
    let result = search::search(&mut pos, rules.as_ref(), Limits::depth(6));
    assert_eq!(result.nodes, 33_405, "depth-6 node count changed");
    assert_eq!(result.score, 10);
    let best = result.best.map(|mv| {
        format!(
            "{}{}",
            pos.geom.algebraic(mv.from()),
            pos.geom.algebraic(mv.to())
        )
    });
    assert_eq!(best.as_deref(), Some("e2e4"));
}

#[test]
fn promotes_to_win() {
    let (best, _) = search_fen("8/P6k/8/8/8/8/8/K7 w - - 0 1", 4);
    let best = best.expect("a move");
    assert!(
        best.starts_with("a7a8"),
        "engine should promote, got {best}"
    );
}

#[test]
fn handles_stalemate() {
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.position("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert!(
        matches!(
            rules.outcome(&pos),
            Some(angora::Outcome::Draw(angora::DrawReason::Stalemate))
        ),
        "this position is stalemate"
    );
    let result = search::search(&mut pos, rules.as_ref(), Limits::depth(3));
    assert!(result.best.is_none(), "no moves to play in a stalemate");
}

#[test]
fn stalemate_has_no_legal_move() {
    use angora::movegen;

    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.position("k7/8/1Q6/8/8/8/8/K7 b - - 0 1").unwrap();
    assert!(
        !movegen::has_legal_move(&mut pos, rules.as_ref()),
        "black is stalemated and has no legal move"
    );

    let mut pos = rules.start_position();
    assert!(
        movegen::has_legal_move(&mut pos, rules.as_ref()),
        "the start position has legal moves"
    );
}

#[test]
fn plays_every_builtin_variant() {
    for rules in rules::builtins() {
        let mut pos = rules.start_position();
        let result = search::search(
            &mut pos,
            rules.as_ref(),
            Limits::movetime(Duration::from_millis(100)),
        );
        assert!(
            result.best.is_some(),
            "{} should have a move in the start position",
            rules.name()
        );
        assert!(result.nodes > 0, "{} should search", rules.name());
        if let Some(mv) = result.best {
            if !rules.variant().drops {
                assert!(!mv.is_drop(), "non-drop variant generated a drop");
            }
        }
    }
}

#[test]
fn mate_outranks_material() {
    // White can take a queen but gets mated next move; the engine must defend instead.
    let (best, score) = search_fen("7k/5Qpp/8/8/8/8/6PP/5RK1 b - - 0 1", 4);
    assert!(best.is_some(), "black has moves");
    assert!(score <= 20_000, "black is not winning, got {score}");
}

#[test]
fn repetitions_count_earlier_occurrences() {
    use angora::movegen;
    use angora::Position;

    fn play(pos: &mut Position, rules: &dyn GameRules, from: &str, to: &str) {
        let from = pos.geom.parse_sq(from).expect("from square");
        let to = pos.geom.parse_sq(to).expect("to square");
        let mut legal = Vec::new();
        movegen::generate_legal_into(pos, rules, &mut legal);
        let mv = *legal
            .iter()
            .find(|mv| mv.from() == from && mv.to() == to)
            .expect("legal move");
        pos.make(mv, rules.variant());
    }

    // Knights out and back: the start position occurs once more, and twice after two
    // dances. Both repeats sit inside the halfmove window (every plie is reversible).
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.start_position();
    let start = pos.hash();
    for _ in 0..2 {
        for (from, to) in [("g1", "f3"), ("g8", "f6"), ("f3", "g1"), ("f6", "g8")] {
            play(&mut pos, rules.as_ref(), from, to);
        }
        assert_eq!(pos.hash(), start, "the start position repeated");
    }
    assert_eq!(pos.halfmove, 8, "every plie was reversible");
    assert_eq!(
        pos.repetitions(),
        2,
        "the start position occurred twice before"
    );
}

/// A rules wrapper that declares its variant zugzwang-prone, so the search must not pass.
struct NoNullMove(Box<dyn GameRules>);

impl GameRules for NoNullMove {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn variant(&self) -> &angora::Variant {
        self.0.variant()
    }

    fn start_fen(&self) -> &str {
        self.0.start_fen()
    }

    fn promotions(&self, pos: &angora::Position, from: angora::Sq, to: angora::Sq) -> Vec<u8> {
        self.0.promotions(pos, from, to)
    }

    fn move_allowed(&self, pos: &angora::Position, mv: angora::Move) -> bool {
        self.0.move_allowed(pos, mv)
    }

    fn max_halfmoves(&self) -> u32 {
        self.0.max_halfmoves()
    }

    fn outcome(&self, pos: &angora::Position) -> Option<angora::Outcome> {
        self.0.outcome(pos)
    }

    fn allows_null_move(&self) -> bool {
        false
    }

    fn variant_mut(&mut self) -> &mut angora::Variant {
        self.0.variant_mut()
    }
}

#[test]
fn zugzwang_variant_disables_null_move() {
    let rules = NoNullMove(rules::find("orthodox").unwrap());
    assert!(
        !rules.allows_null_move(),
        "a zugzwang-prone variant must disable the null move"
    );

    // The search still works without a null move, and still finds a mate in one.
    let mut pos = rules.start_position();
    let result = search::search(&mut pos, &rules, Limits::depth(4));
    assert!(result.best.is_some(), "a move in the start position");

    let mut pos = rules
        .position("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1")
        .expect("valid FEN");
    let result = search::search(&mut pos, &rules, Limits::depth(3));
    let best = result.best.expect("a move");
    assert_eq!(
        (
            pos.geom.algebraic(best.from()),
            pos.geom.algebraic(best.to())
        ),
        ("a1".to_string(), "a8".to_string()),
        "engine should play Ra8# without a null move"
    );
    assert!(result.score > 29_000, "mate score expected");
}

#[test]
fn aspiration_windows_find_a_mate() {
    // At depth 1 the score is a queen-like eval, so the window has to widen all the way to
    // the mate window to see Ra8#.
    let (best, score) = search_fen("7k/6pp/8/8/8/8/6PP/R6K w - - 0 1", 4);
    assert_eq!(best.as_deref(), Some("a1a8"), "engine should play Ra8#");
    assert!(
        score > 29_000,
        "mate score expected through the window, got {score}"
    );
}

#[test]
fn aspiration_windows_keep_a_negative_score() {
    // A bare king against a queen: the window must widen downwards as well, and the score
    // stays a real loss instead of being clamped to the window.
    let (best, score) = search_fen("4k3/8/8/8/8/8/8/Q3K3 b - - 0 1", 4);
    assert!(best.is_some(), "black has moves");
    assert!(score < -500, "black is lost and must know it, got {score}");
}
