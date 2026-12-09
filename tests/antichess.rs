//! Antichess: compulsory captures, a capturable king, and losing everything to win.
//!
//! The perft numbers here are the referee's, committed as data with their source instead of
//! being fetched at test time: Fairy-Stockfish's own suite (`tests/perft.sh` in
//! `fairy-stockfish/Fairy-Stockfish`) pins
//!
//! ```text
//! antichess startpos 4 153299
//! giveaway "fen 8/1p6/8/8/8/8/P7/8 w - - 0 1" 4 3
//! giveaway "fen 8/2p5/8/8/8/8/P7/8 w - - 0 1" 12 2557
//! ```
//!
//! which is why promotion may also reach the non-royal king-move piece: no promotion set
//! with four targets reproduces 2557, and every field of that pawn race is a bare pawn push.

use std::time::Duration;

use angora::movegen;
use angora::perft::perft;
use angora::rules::{self, GameRules, Outcome, WinReason};
use angora::search::{self, Limits};
use angora::{uci, Position, Side};

fn antichess() -> Box<dyn GameRules> {
    rules::find("antichess").expect("antichess is a built-in")
}

fn position(rules: &dyn GameRules, fen: &str) -> Position {
    rules
        .position(fen)
        .unwrap_or_else(|e| panic!("{fen} should parse: {e}"))
}

fn moves(rules: &dyn GameRules, pos: &Position) -> Vec<angora::Move> {
    let mut out = Vec::new();
    movegen::generate_legal_into(&mut pos.clone(), rules, &mut out);
    out
}

fn move_texts(rules: &dyn GameRules, pos: &Position) -> Vec<String> {
    moves(rules, pos)
        .iter()
        .map(|mv| uci::move_text(pos, rules.variant(), *mv))
        .collect()
}

#[test]
fn fairy_stockfish_perft_numbers_agree() {
    let rules = antichess();
    let mut pos = rules.start_position();
    // Depth four is the referee's number; the three above it are this engine's own counts for
    // the same tree, pinned so a change in the compulsory-capture filter cannot hide there.
    for (depth, nodes) in [(1, 20), (2, 400), (3, 8_067), (4, 153_299)] {
        assert_eq!(
            perft(&mut pos, rules.as_ref(), depth),
            nodes,
            "antichess start position perft({depth})"
        );
    }

    let giveaway = position(rules.as_ref(), "8/1p6/8/8/8/8/P7/8 w - - 0 1");
    let mut copy = giveaway.clone();
    assert_eq!(perft(&mut copy, rules.as_ref(), 4), 3, "referee: depth 4");

    let race = position(rules.as_ref(), "8/2p5/8/8/8/8/P7/8 w - - 0 1");
    let mut copy = race.clone();
    assert_eq!(
        perft(&mut copy, rules.as_ref(), 12),
        2_557,
        "referee: depth 12"
    );
}

#[test]
fn captures_are_compulsory() {
    let rules = antichess();
    let fen = "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1";
    let pos = position(rules.as_ref(), fen);
    assert_eq!(
        move_texts(rules.as_ref(), &pos),
        vec!["e4d5"],
        "a side with a capture may only capture"
    );

    // With no capture available the quiet moves are back.
    let quiet = position(rules.as_ref(), "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    let texts = move_texts(rules.as_ref(), &quiet);
    assert!(texts.contains(&"e4e5".to_string()), "{texts:?}");
    assert!(texts.len() > 1, "{texts:?}");
}

#[test]
fn the_king_is_an_ordinary_capturable_piece() {
    let rules = antichess();
    let pos = position(rules.as_ref(), "k7/8/8/8/8/8/8/R3K3 w - - 0 1");
    let texts = move_texts(rules.as_ref(), &pos);
    assert_eq!(
        texts,
        vec!["a1a8"],
        "the only move is the compulsory capture of the king"
    );

    let mut after = pos.clone();
    let mv = moves(rules.as_ref(), &pos)[0];
    after.make(mv, rules.variant());
    assert_eq!(
        rules.outcome(&after),
        Some(Outcome::Win {
            winner: Side::Black,
            reason: WinReason::Extinction,
        }),
        "black lost its last piece, which is how black wins"
    );
}

#[test]
fn promotion_also_offers_the_king_move_piece() {
    let rules = antichess();
    let v = rules.variant();
    let pos = position(rules.as_ref(), "8/P7/8/8/7k/8/8/4K3 w - - 0 1");
    let from = pos.geom.parse_sq("a7").expect("a7");
    let to = pos.geom.parse_sq("a8").expect("a8");
    let choices: Vec<char> = rules
        .promotions(&pos, from, to)
        .iter()
        .map(|kind| v.piece(Side::White, *kind).sym)
        .collect();
    assert_eq!(choices.len(), 5, "five promotion targets: {choices:?}");
    for sym in ['q', 'r', 'b', 'n', 'j'] {
        assert!(choices.contains(&sym), "{sym} is missing from {choices:?}");
    }
    assert!(
        !choices.contains(&'k'),
        "the royal king is never a promotion"
    );

    // On the wire the promoted king-move piece is written `k`, Fairy-Stockfish's spelling, so
    // a match or a GUI can name the move without knowing the internal symbol.
    let texts = move_texts(rules.as_ref(), &pos);
    assert!(texts.contains(&"a7a8k".to_string()), "{texts:?}");
    assert!(!texts.contains(&"a7a8j".to_string()), "{texts:?}");
    let legal = moves(rules.as_ref(), &pos);
    let parsed = uci::parse_move(v, &pos, &legal, "a7a8k").expect("a7a8k is accepted");
    assert_eq!(
        v.piece(Side::White, parsed.promo()).sym,
        'j',
        "the wire letter k is the internal king-move piece"
    );
    let kinglet = legal
        .into_iter()
        .find(|mv| uci::move_text(&pos, v, *mv) == "a7a8k")
        .expect("a7a8k");
    let mut promoted = pos.clone();
    promoted.make(kinglet, v);
    let piece = promoted.square(to);
    assert_eq!(v.piece(Side::White, piece.kind).sym, 'j');
    assert!(
        !v.piece(Side::White, piece.kind).royal,
        "the promoted king-move piece is not royal"
    );
    // Black replies, and then the new piece is the one to look at.
    let reply = moves(rules.as_ref(), &promoted)[0];
    promoted.make(reply, v);
    let from_a8: Vec<String> = moves(rules.as_ref(), &promoted)
        .into_iter()
        .filter(|mv| mv.from() == to)
        .map(|mv| uci::move_text(&promoted, v, mv))
        .collect();
    assert_eq!(
        from_a8,
        vec!["a8a7", "a8b7", "a8b8"],
        "the new piece moves like a king"
    );
}

#[test]
fn having_no_legal_move_wins_too() {
    let rules = antichess();
    // Black's only piece is blocked and cannot capture, so black has no legal move and wins.
    let stuck = position(rules.as_ref(), "8/1p6/1P6/8/8/8/8/4K3 b - - 0 1");
    assert!(move_texts(rules.as_ref(), &stuck).is_empty());
    assert_eq!(
        rules.outcome(&stuck),
        Some(Outcome::Win {
            winner: Side::Black,
            reason: WinReason::Extinction,
        })
    );

    // The start position is not over, and an empty army is only a win once it is empty.
    assert_eq!(rules.outcome(&rules.start_position()), None);
}

#[test]
fn the_variant_has_no_castling_and_no_check_guards() {
    let rules = antichess();
    let v = rules.variant();
    assert!(v.castlings.is_empty(), "antichess has no castling");
    assert!(!rules.checks_apply(), "there is no check in antichess");
    assert!(!rules.allows_null_move(), "having to move is a liability");
    assert_eq!(
        rules.start_fen().split_whitespace().nth(2),
        Some("-"),
        "the start position carries no castling rights"
    );
}

#[test]
fn the_giveaway_score_is_the_default_and_reads_material_backwards() {
    let rules = antichess();
    let heavy = position(rules.as_ref(), "4k3/8/8/8/8/8/8/Q3K2R w - - 0 1");
    // The side with the army is the side that is losing: a queen and a rook still to lose.
    assert!(
        rules.evaluate(&heavy) < -1_000,
        "a big army must be a big liability, got {}",
        rules.evaluate(&heavy)
    );
    let light = position(rules.as_ref(), "4k3/8/8/8/8/8/8/Q3K2R b - - 0 1");
    assert!(
        rules.evaluate(&light) > 1_000,
        "the bare king is winning here, got {}",
        rules.evaluate(&light)
    );

    // The previous evaluator is kept for A/B matches, and it is the ordinary score negated.
    let baseline = angora::antichess::AntichessRules::baseline();
    let orth = rules::find("orthodox").expect("orthodox");
    let fen = "4k3/8/8/8/8/8/8/R3K2R w - - 0 1";
    let pos = orth.position(fen).expect("orthodox reads the FEN");
    assert_ne!(orth.evaluate(&pos), 0);
    assert_eq!(baseline.evaluate(&pos), -orth.evaluate(&pos));
    assert_ne!(
        baseline.evaluate(&pos),
        rules.evaluate(&pos),
        "the shipped antichess must not still be the negated ordinary score"
    );
}

#[test]
fn an_almost_empty_army_is_worth_more_than_its_material() {
    let rules = antichess();
    // Equal material (600 a side) but two pieces against six: the thinner army is ahead, which
    // material alone cannot say.
    let thin = position(rules.as_ref(), "4k3/ppppp3/8/8/8/8/8/R3K3 w - - 0 1");
    let score = rules.evaluate(&thin);
    assert!(
        score > 200,
        "an army of two against six equal pawns must be clearly better, got {score}"
    );
    // Swap the colours: the same board from the other side reads the other way.
    assert!(
        rules.evaluate(&position(
            rules.as_ref(),
            "4k3/ppppp3/8/8/8/8/8/R3K3 b - - 0 1"
        )) < -200
    );
}

#[test]
fn a_forced_capture_is_a_cost() {
    let rules = antichess();
    // The only difference is whether the rook attacks a black pawn: same material, same piece
    // counts, same everything else.
    let attacked = position(rules.as_ref(), "4k3/p7/8/8/8/8/8/R3K3 w - - 0 1");
    let quiet = position(rules.as_ref(), "4k3/1p6/8/8/8/8/8/R3K3 w - - 0 1");
    assert_eq!(
        rules.evaluate(&quiet) - rules.evaluate(&attacked),
        60,
        "an enemy piece I attack is a capture I will be made to take"
    );
}

#[test]
fn the_search_plays_antichess() {
    let rules = antichess();
    let mut start = rules.start_position();
    let result = search::search(&mut start, rules.as_ref(), Limits::depth(3));
    let best = result.best.expect("a move in the start position");
    assert!(result.nodes > 0);
    assert!(
        moves(rules.as_ref(), &start).contains(&best),
        "the search returned an illegal move"
    );

    // Where a capture is compulsory the engine must take it, not push.
    let mut must = position(rules.as_ref(), "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1");
    let result = search::search(&mut must, rules.as_ref(), Limits::depth(2));
    assert_eq!(
        result
            .best
            .map(|mv| uci::move_text(&must, rules.variant(), mv)),
        Some("e4d5".to_string())
    );
}

/// The referee, when it is installed. Set `FAIRY_STOCKFISH` to its path, or put
/// `fairy-stockfish` on `PATH`, to have it answer the antichess start position; the move it
/// returns must be legal under these rules. A full match is
/// `angora match --variant antichess --engine fairy-stockfish
/// --engine-option UCI_Variant=antichess --games 20 --depth 6`.
#[test]
fn fairy_stockfish_answers_in_antichess_when_it_is_installed() {
    let command =
        std::env::var("FAIRY_STOCKFISH").unwrap_or_else(|_| "fairy-stockfish".to_string());
    let options = vec![("UCI_Variant".to_string(), "antichess".to_string())];
    let Ok(mut engine) = uci::ForeignEngine::spawn_with_options(&command, &options) else {
        eprintln!(
            "skipping the referee check: {command} is not installed \
             (set FAIRY_STOCKFISH to its path to run it)"
        );
        return;
    };
    let rules = antichess();
    let pos = rules.start_position();
    let fen = pos.fen(rules.variant());
    let text = engine
        .best_move(&fen, &[], Limits::movetime(Duration::from_millis(200)))
        .expect("the referee answers")
        .expect("the referee has a move");
    assert!(
        move_texts(rules.as_ref(), &pos).contains(&text),
        "fairy-stockfish suggests {text}, which antichess here does not allow"
    );
}
