//! The one-off piece-weight match quoted in the README and the weights plan.
//!
//! The built-in match harness gives both colours the same rules, so a per-piece play weight
//! cannot be A/B tested through the CLI: one side must search with a different rules object.
//! This ignored test does that in-process and pins the documented 256-game result. It takes
//! about 70 seconds in release.
//!
//! ```sh
//! cargo test --release --test piece_weight_match -- --ignored --nocapture
//! ```

use angora::matches::{self, MatchStats, Player};
use angora::rules::Outcome;
use angora::search::Limits;
use angora::variant_file;
use angora::Side;

/// A custom 8x8 variant: the orthodox army with one knight replaced by an archbishop (BN).
const BASE: &str = r#"
[variant]
name = "warden"
start_fen = "rabqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RABQKBNR w KQkq - 0 1"

[board]
width = 8
height = 8

[rules]
double_push = true
en_passant = true
promotions = "qrbna"

[castling.kingside]
side = "white"
king_from = "e1"
king_to = "g1"
rook_from = "h1"
rook_to = "f1"

[castling.queenside]
side = "white"
king_from = "e1"
king_to = "c1"
rook_from = "a1"
rook_to = "d1"

[castling.kingside-black]
side = "black"
king_from = "e8"
king_to = "g8"
rook_from = "h8"
rook_to = "f8"

[castling.queenside-black]
side = "black"
king_from = "e8"
king_to = "c8"
rook_from = "a8"
rook_to = "d8"

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.queen]
symbol = "q"
betza = "Q"
value = 900

[pieces.rook]
symbol = "r"
betza = "R"
value = 500

[pieces.bishop]
symbol = "b"
betza = "B"
value = 330

[pieces.knight]
symbol = "n"
betza = "N"
value = 320

[pieces.pawn]
symbol = "p"
betza = "P"
value = 100

[pieces.archbishop]
symbol = "a"
betza = "BN"
value = 750
"#;

#[test]
#[ignore = "256-game fixed-node measurement (about 70 seconds in release)"]
fn the_documented_piece_weight_match_replays() {
    const GAMES: usize = 256;
    const NODES: u64 = 1_500;
    const SEED: u64 = 20_261_209;

    let base = variant_file::parse(BASE, "warden.toml").expect("the base variant parses");
    assert!(
        base.variant()
            .play_piece_bonus
            .iter()
            .all(|table| table.is_empty()),
        "the default side must have no piece row"
    );

    let weighted_text = format!("{BASE}\n[play.pieces]\narchbishop = 120\n");
    let weighted = variant_file::parse(&weighted_text, "warden-weighted.toml")
        .expect("the weighted variant parses");
    let (side, kind) = weighted.variant().kinds_named("archbishop")[0];
    assert_eq!(
        weighted.variant().play_piece_bonus[side][kind as usize],
        120,
        "the weighted side must carry the archbishop bonus"
    );

    let openings = matches::variant_openings(base.as_ref(), GAMES, SEED, 6);
    assert_eq!(openings.len(), 128, "the documented match used 128 starts");
    let opening_refs: Vec<&str> = openings.iter().map(String::as_str).collect();
    let pairs = matches::opening_pairs(&opening_refs, 0, GAMES);
    assert_eq!(pairs.len(), GAMES);

    let results = matches::play_games_parallel(GAMES, 8, |i| {
        let (fen, weighted_is_white) = pairs[i];
        let limits = Limits::nodes(NODES);
        let weighted = Player::EngineRules {
            limits,
            rules: variant_file::parse(&weighted_text, "warden-weighted.toml")
                .expect("the weighted variant parses"),
        };
        let (white, black) = if weighted_is_white {
            (weighted, Player::Engine(limits))
        } else {
            (Player::Engine(limits), weighted)
        };
        matches::play_game_record(base.as_ref(), fen, white, black, matches::MAX_PLIES)
    });

    let (mut wins, mut draws, mut losses) = (0usize, 0usize, 0usize);
    for (i, game) in results.into_iter().enumerate() {
        let game = game.expect("a game finishes");
        let weighted_side = if i % 2 == 0 { Side::White } else { Side::Black };
        match game.outcome {
            Some(Outcome::Win { winner, .. }) if winner == weighted_side => wins += 1,
            Some(Outcome::Win { .. }) => losses += 1,
            _ => draws += 1,
        }
    }

    let stats = MatchStats::new(wins, draws, losses);
    let (low, high) = stats.elo_interval_95();
    println!(
        "archbishop=120: {wins} wins {draws} draws {losses} losses, score {:.1}% ({:.3}), \
         elo {:+.0} (95% {:.0}..{:.0})",
        stats.score() * 100.0,
        stats.score(),
        stats.elo(),
        low,
        high
    );
    assert_eq!(
        (wins, draws, losses),
        (87, 72, 97),
        "the documented match changed; update README and the weights plan if this is real"
    );
}
