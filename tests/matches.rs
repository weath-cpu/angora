use std::process::Command;

use angora::matches::{self, Player};
use angora::rules::{self, Outcome};
use angora::search::Limits;
use angora::Side;

#[test]
fn random_games_are_reproducible() {
    let rules = rules::find("orthodox").unwrap();
    let first = matches::play_game(
        rules.as_ref(),
        rules::ORTHODOX_FEN,
        Player::Random(7),
        Player::Random(11),
        60,
    )
    .unwrap();
    let again = matches::play_game(
        rules.as_ref(),
        rules::ORTHODOX_FEN,
        Player::Random(7),
        Player::Random(11),
        60,
    )
    .unwrap();
    assert_eq!(first.1, again.1, "the same seeds must replay the same game");
    assert_eq!(first.0, again.0, "the same seeds must end the same way");
}

#[test]
fn self_play_replays_identically() {
    let rules = rules::find("orthodox").unwrap();
    let a = matches::play_game(
        rules.as_ref(),
        rules::ORTHODOX_FEN,
        Player::Engine(Limits::depth(3)),
        Player::Engine(Limits::depth(3)),
        8,
    )
    .unwrap();
    let b = matches::play_game(
        rules.as_ref(),
        rules::ORTHODOX_FEN,
        Player::Engine(Limits::depth(3)),
        Player::Engine(Limits::depth(3)),
        8,
    )
    .unwrap();
    assert_eq!(a.0, b.0, "self-play must be deterministic");
    assert_eq!(a.1, b.1);
}

#[test]
fn engine_finds_a_mate_in_one() {
    let rules = rules::find("orthodox").unwrap();
    let (outcome, _) = matches::play_game(
        rules.as_ref(),
        "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
        Player::Engine(Limits::depth(3)),
        Player::Reference(1),
        10,
    )
    .unwrap();
    assert!(
        matches!(
            outcome,
            Some(Outcome::Win {
                winner: Side::White,
                ..
            })
        ),
        "the engine must mate, got {outcome:?}"
    );
}

#[test]
fn games_flag_plays_exactly_the_requested_count() {
    // A longer match repeats the opening set, so `--games 17` must write 17
    // games, not silently stop at the complete set (`fens.len() * 2`).
    let path = std::env::temp_dir().join(format!("angora-games-{}.txt", std::process::id()));
    let path_text = path.to_str().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "match",
            "--games",
            "17",
            "--depth",
            "1",
            "--ref-depth",
            "1",
            "--save",
            path_text,
        ])
        .output()
        .expect("the angora binary runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record = std::fs::read_to_string(&path).unwrap();
    let games = record.lines().filter(|line| !line.starts_with('#')).count();
    assert_eq!(games, 17, "{record}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn long_openings_are_distinct_and_legal() {
    let rules = rules::find("orthodox").unwrap();
    assert_eq!(matches::LONG_OPENINGS.len(), 128);
    let distinct = matches::distinct_openings(&matches::LONG_OPENINGS);
    assert_eq!(distinct.len(), 128, "no repeats, mirrors or transpositions");
    for fen in &distinct {
        rules.position(fen).unwrap_or_else(|e| panic!("{fen}: {e}"));
    }
    assert_eq!(distinct.len() * 2, 256, "a full pass is 256 distinct games");
}

#[test]
fn reported_distinct_games_follow_the_budget() {
    // Only the openings a match reaches are counted as used, and a repeated set reports
    // the number of distinct games actually played.
    assert_eq!(matches::distinct_game_budget(128, 64), (32, 64));
    assert_eq!(matches::distinct_game_budget(128, 128), (64, 128));
    assert_eq!(matches::distinct_game_budget(128, 256), (128, 256));
    assert_eq!(matches::distinct_game_budget(64, 64), (32, 64));
    assert_eq!(matches::distinct_game_budget(128, 4), (2, 4));
    assert_eq!(matches::distinct_game_budget(4, 32), (4, 8));
}

#[test]
fn duplicate_opening_positions_collapse() {
    let a = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let b = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 5 9";
    assert_eq!(matches::distinct_openings(&[a, b]), vec![a]);
}

#[test]
fn opening_offset_starts_a_batch_after_the_requested_opening() {
    let openings = ["a", "b", "c"];
    assert_eq!(
        matches::opening_pairs(&openings, 1, 4),
        vec![("b", true), ("b", false), ("c", true), ("c", false)]
    );
    assert_eq!(
        matches::opening_pairs(&openings, 2, 4),
        vec![("c", true), ("c", false), ("a", true), ("a", false)],
        "a batch wraps around the opening set"
    );
}

#[test]
fn match_stats_reports_score_and_error() {
    let stats = matches::MatchStats::new(40, 3, 53);
    assert_eq!(stats.games, 96);
    assert!((stats.score() - 0.4323).abs() < 1e-4);
    assert!((stats.elo() + 47.2).abs() < 0.2);
    let (low, high) = stats.elo_interval_95();
    assert!(low < stats.elo() && stats.elo() < high);
    assert!(low < -110.0 && high > 15.0, "interval {low}..{high}");
}

#[test]
fn elo_interval_brackets_a_near_shutout() {
    let stats = matches::MatchStats::new(254, 1, 1);
    assert!((stats.score() - 0.994140625).abs() < 1e-12);
    assert!((stats.elo() - 891.84).abs() < 0.1);
    let (low, high) = stats.elo_interval_95();
    assert!(
        low < stats.elo() && stats.elo() < high,
        "point Elo {} escapes interval {low}..{high}",
        stats.elo()
    );
    assert!((low - 636.6).abs() < 0.2, "lower bound {low}");
    assert!((high - 1147.1).abs() < 0.2, "upper bound {high}");

    assert_eq!(
        matches::MatchStats::new(0, 0, 0).elo_interval_95(),
        (-800.0, -800.0),
        "an empty match still brackets its point estimate"
    );
}

#[test]
fn elo_estimate_matches_the_score() {
    assert_eq!(matches::elo(0.5), 0.0);
    assert!(
        matches::elo(0.5).is_sign_positive(),
        "an even score prints +0, not -0"
    );
    assert!((matches::elo(0.75) - 190.85).abs() < 0.1);
    assert_eq!(matches::elo(1.0), 800.0);
    assert_eq!(matches::elo(0.0), -800.0);
}

/// The serial output for four self-play games at 2,000 nodes. Re-baselined after the
/// null-move pawn-ending guard, the LMR check guard and the single en-passant rule (an
/// en-passant mark no pawn can use is no longer a mobility target) changed the deterministic
/// search.
const SELF: &str = concat!(
    "match: engine 2000 nodes/move vs itself over 4 games from 2 distinct openings (4 distinct games)\n",
    "game  1: opening 1 engine as white: draw in 77 plies (Draw(Repetition))\n",
    "game  2: opening 1 engine as black: draw in 77 plies (Draw(Repetition))\n",
    "game  3: opening 2 engine as white: win in 139 plies (Win { winner: White, reason: Checkmate })\n",
    "game  4: opening 2 engine as black: loss in 139 plies (Win { winner: White, reason: Checkmate })\n",
            "games 4: 1 wins 2 draws 1 losses, score 50.0% (0.50), elo +0 (95% -301..301)\n",
);

/// The pre-parallel serial output against the fixed-seed random mover.
const RANDOM: &str = concat!(
    "match: engine 2000 nodes/move vs a random mover over 4 games from 2 distinct openings (4 distinct games)\n",
    "game  1: opening 1 engine as white: win in 7 plies (Win { winner: White, reason: Checkmate })\n",
    "game  2: opening 1 engine as black: win in 22 plies (Win { winner: Black, reason: Checkmate })\n",
    "game  3: opening 2 engine as white: win in 9 plies (Win { winner: White, reason: Checkmate })\n",
    "game  4: opening 2 engine as black: win in 12 plies (Win { winner: Black, reason: Checkmate })\n",
            "games 4: 4 wins 0 draws 0 losses, score 100.0% (1.00), elo +800 (95% 7..800)\n",
);

#[test]
fn stats_command_prints_recorded_comparison_tallies() {
    for (tally, expected) in [
        (
            ["stats", "246", "0", "10"],
            "games 256: 246 wins 0 draws 10 losses, score 96.1% (0.96), elo +556 (95% 448..664)",
        ),
        (
            ["stats", "254", "1", "1"],
            "games 256: 254 wins 1 draws 1 losses, score 99.4% (0.99), elo +892 (95% 637..1147)",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_angora"))
            .args(tally)
            .output()
            .expect("run angora stats");
        assert!(output.status.success(), "stats command failed: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(expected),
            "unexpected stats output:\n{stdout}\nexpected to contain:\n{expected}"
        );
    }
}

fn match_output(opponent: &str, threads: usize) -> Vec<u8> {
    let threads = threads.to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "match",
            "--opponent",
            opponent,
            "--games",
            "4",
            "--nodes",
            "2000",
            "--openings",
            "default",
            "--threads",
            &threads,
        ])
        .env_remove("ANGORA_TT_MB")
        .output()
        .expect("run angora match");
    assert!(
        output.status.success(),
        "match failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn stable_output(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter(|line| !line.starts_with("elapsed "))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn fixed_matches_are_identical_across_thread_counts() {
    for (opponent, expected) in [("self", SELF), ("random", RANDOM)] {
        let serial = match_output(opponent, 1);
        assert_eq!(
            stable_output(&serial),
            expected,
            "{opponent} output at one thread differs from the pre-parallel baseline"
        );
        for threads in [2usize, 4] {
            let parallel = match_output(opponent, threads);
            assert_eq!(
                stable_output(&parallel),
                expected,
                "{opponent} output differs at {threads} threads"
            );
        }
    }
}

#[test]
fn fixed_seed_and_openings_replay_identically() {
    let first = match_output("random", 2);
    let second = match_output("random", 2);
    assert_eq!(
        stable_output(&first),
        stable_output(&second),
        "a fixed seed and opening set must replay the same match"
    );
    assert!(
        matches::MatchStats::new(4, 0, 0).elo_interval_95().1 == 800.0,
        "a shutout reports the clamped upper bound"
    );
}
