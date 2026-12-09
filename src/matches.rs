//! Self-play and reference matches: the strength harness behind the Elo estimate.
//!
//! Node counts say how fast the search is; a match says how often it wins. At a fixed depth a
//! game is deterministic (no clock and the same table size), including the random reference,
//! which uses a seeded generator, so a run means the same thing on every machine; a
//! `--movetime` game sets a clock instead, so it varies but measures strength at a fixed
//! time, while fixed node limits measure work instead of wall time. The reference opponent
//! is this same search at a shallower depth; `Player::Uci` drives a foreign engine through
//! the UCI adapter. [`MatchStats`] turns the W/L/D counts into a score, Elo and an approximate
//! 95% interval, so a run is reported with its uncertainty instead of only a point estimate.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::movegen;
use crate::rules::{self, GameRules, Outcome};
use crate::search::{self, Limits};
use crate::uci;

/// Longest game a match plays. A longer game is scored as a draw, so an opponent that
/// neither mates nor repeats cannot hang the run.
pub const MAX_PLIES: usize = 300;

/// The fixed small opening set for matches, so runs are comparable. Each
/// opening is played once per colour, so games arrive in pairs.
pub const OPENINGS: [&str; 4] = [
    rules::ORTHODOX_FEN,
    "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
    "rnbqkb1r/ppp2ppp/4pn2/3p4/2PP4/2N5/PP2PPPP/R1BQKBNR w KQkq - 0 4",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
];

/// One side of a match.
pub enum Player {
    /// The engine, with the match's limits and the match's rules.
    Engine(Limits),
    /// The engine with a specific rules object, used by the Predator evaluator A/B.
    EngineRules {
        limits: Limits,
        rules: Box<dyn GameRules>,
    },
    /// The engine with explicit null/LMR tuning, used to compare threshold settings.
    EngineTuned {
        limits: Limits,
        tuning: search::SearchTuning,
    },
    /// The reference opponent: this same search at a shallower depth.
    Reference(u32),
    /// A uniformly random legal move, from a seeded generator. The seed advances as the
    /// game is played, so the same seed always replays the same game.
    Random(u64),
    /// A foreign UCI engine, with its limit per move.
    Uci {
        engine: uci::ForeignEngine,
        limits: Limits,
    },
}

/// The long opening set for fixed-node A/Bs: 64 held-out lines with distinct pawn
/// structures, with no repeat or transposition among them. Each is played from both
/// colours, so one pass of the set is 128 distinct games.
pub const LONG_OPENINGS: [&str; 128] = [
    // The four defaults, then four more that predate the 64-game matrix.
    OPENINGS[0],
    OPENINGS[1],
    OPENINGS[2],
    OPENINGS[3],
    "rnbqkb1r/pppppp1p/5np1/8/2PP4/8/PP2PPPP/RNBQKBNR w KQkq - 0 3",
    "rnbqkb1r/pppppppp/5n2/8/2P5/2N5/PP1PPPPP/R1BQKBNR b KQkq - 2 3",
    "rnbqkbnr/pppp1ppp/4p3/8/3PP3/8/PPP2PPP/RNBQKBNR b KQkq - 0 3",
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    // Sicilian (Najdorf, Dragon, Sveshnikov).
    "rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6",
    "rnbqkb1r/pp2pp1p/3p1np1/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6",
    "r1bqkb1r/pp1p1ppp/2n2n2/4p3/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq e6 0 6",
    // French (Advance, Winawer) and Caro-Kann (Advance, Classical).
    "r1bqkbnr/pp3ppp/2n1p3/2ppP3/3P4/2P5/PP3PPP/RNBQKBNR w KQkq - 1 5",
    "rnbqk1nr/pp3ppp/4p3/2ppP3/1b1P4/2N5/PPP2PPP/R1BQKBNR w KQkq c6 0 5",
    "rn1qkbnr/pp3ppp/2p1p3/3pPb2/3P4/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 5",
    "rn1qkbnr/pp2pppp/2p5/5b2/3PN3/8/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    // Pirc, Modern, Alekhine and the Scandinavian.
    "rnbqk2r/ppp1ppbp/3p1np1/8/3PP3/2N2N2/PPP2PPP/R1BQKB1R w KQkq - 2 5",
    "rnbqk1nr/1pp1ppbp/p2p2p1/8/3PP3/2N2N2/PPP2PPP/R1BQKB1R w KQkq - 0 5",
    "rnbqkb1r/ppp1pppp/1n1p4/4P3/2PP4/8/PP3PPP/RNBQKBNR w KQkq - 1 5",
    "rnb1kb1r/ppp1pppp/5n2/q7/3P4/2N5/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    // Indian defences: Nimzo, Queen's Indian, Grunfeld, King's Indian, Benoni, Benko.
    "rnbqk2r/p1pp1ppp/1p2pn2/8/1bPP4/2N1P3/PP3PPP/R1BQKBNR w KQkq - 0 5",
    "rn1qkb1r/pbpp1ppp/1p2pn2/8/2PP4/5NP1/PP2PP1P/RNBQKB1R w KQkq - 1 5",
    "rnbqkb1r/ppp1pp1p/6p1/8/3PP3/2n5/PP3PPP/R1BQKBNR w KQkq - 0 6",
    "rnbq1rk1/ppp2pbp/3p1np1/4p3/2PPP3/2N2N2/PP2BPPP/R1BQK2R w KQ e6 0 7",
    "rnbqkb1r/pp3ppp/3p1n2/2pP4/8/2N5/PP2PPPP/R1BQKBNR w KQkq - 0 6",
    "rnbqkb1r/3ppppp/p4n2/1PpP4/8/8/PP2PPPP/RNBQKBNR w KQkq - 0 5",
    // Dutch (Leningrad, Stonewall) and the Slav complex.
    "rnbqk2r/ppppp1bp/5np1/5p2/3P4/5NP1/PPP1PPBP/RNBQK2R w KQkq - 2 5",
    "rnbqkb1r/ppp3pp/4pn2/3p1p2/3P4/5NP1/PPP1PPBP/RNBQK2R w KQkq d6 0 5",
    "rnbqkb1r/pp2pppp/2p2n2/8/2pP4/2N2N2/PP2PPPP/R1BQKB1R w KQkq - 0 5",
    "r1bqkb1r/pp1n1ppp/2p1pn2/3p4/2PP4/2N1PN2/PP3PPP/R1BQKB1R w KQkq - 1 6",
    // London, Trompowsky and the open Ruy Lopez.
    "rnbqkb1r/pp3ppp/4pn2/2pp4/3P1B2/4PN2/PPP2PPP/RN1QKB1R w KQkq c6 0 5",
    "rnb1kb1r/pppp1pp1/4pq1p/8/3PP3/8/PPP2PPP/RN1QKBNR w KQkq - 0 5",
    "r1bqkb1r/1ppp1ppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 2 5",
    // Open games: Vienna, King's Gambit, Scotch, Petrov, Italian, Two Knights, Four Knights.
    "rnbqkb1r/ppp2ppp/8/3pP3/4n3/2N5/PPPP2PP/R1BQKBNR w KQkq - 0 5",
    "rnbqk1nr/pppp1pbp/8/6p1/2B1Pp2/5N2/PPPP2PP/RNBQK2R w KQkq - 2 5",
    "r1bqk1nr/pppp1ppp/2n5/2b5/3NP3/8/PPP2PPP/RNBQKB1R w KQkq - 1 5",
    "rnbqkb1r/ppp2ppp/3p4/8/4n3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 5",
    "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/2P2N2/PP1P1PPP/RNBQK2R w KQkq - 1 5",
    "r1bqkb1r/ppp2ppp/2n2n2/3pp1N1/2B1P3/8/PPPP1PPP/RNBQK2R w KQkq d6 0 5",
    "r1bqk2r/pppp1ppp/2n2n2/1B2p3/1b2P3/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 6 5",
    // English (symmetrical, reversed Sicilian), Reti, Catalan, Colle, Bird, KIA.
    "rnbqkb1r/pp1p1ppp/4pn2/8/2PN4/8/PP2PPPP/RNBQKB1R w KQkq - 0 5",
    "rnbqkb1r/ppp2ppp/8/3np3/8/2N3P1/PP1PPP1P/R1BQKBNR w KQkq - 0 5",
    "rnbqk2r/ppp1bppp/4pn2/3p4/2P5/5NP1/PP1PPPBP/RNBQK2R w KQkq - 3 5",
    "rnbq1rk1/ppp1bppp/4pn2/3p4/2PP4/5NP1/PP2PPBP/RNBQK2R w KQ - 4 6",
    "rnbqkb1r/pp3ppp/4pn2/2pp4/3P4/3BPN2/PPP2PPP/RNBQK2R w KQkq c6 0 5",
    "rnbqk2r/ppp1ppbp/5np1/3p4/5P2/4PN2/PPPPB1PP/RNBQK2R w KQkq - 3 5",
    "rnbq1rk1/ppp1ppbp/5np1/3p4/8/3P1NP1/PPP1PPBP/RNBQ1RK1 w - - 1 6",
    // Nimzo (Romanishin), Ragozin, Tarrasch, Albin, Budapest, Grunfeld Exchange, Samisch,
    // Old Indian and Dutch Classical.
    "rnbq1rk1/pppp1ppp/4pn2/8/1bPP4/2N5/PPQ1PPPP/R1B1KBNR w KQ - 4 5",
    "rnbqk2r/ppp2ppp/4pn2/3p4/1bPP4/2N2N2/PP2PPPP/R1BQKB1R w KQkq - 4 5",
    "rnbqkbnr/pp3ppp/8/2pp4/3P4/2N5/PP2PPPP/R1BQKBNR w KQkq - 0 5",
    "r1bqkbnr/ppp2ppp/2n5/4P3/2Pp4/5N2/PP2PPPP/RNBQKB1R w KQkq - 2 5",
    "r1bqkb1r/pppp1ppp/2n5/4P3/2P2Bn1/8/PP2PPPP/RN1QKBNR w KQkq - 3 5",
    "rnbqk2r/ppp1ppbp/6p1/8/3PP3/2P5/P4PPP/R1BQKBNR w KQkq - 1 7",
    "rnbq1rk1/ppp1ppbp/3p1np1/8/2PPP3/2N2P2/PP4PP/R1BQKBNR w KQ - 1 6",
    "r1bqkb1r/pppn1ppp/3p1n2/4p3/2PP4/2N2N2/PP2PPPP/R1BQKB1R w KQkq - 2 5",
    "rnbq1rk1/ppppb1pp/4pn2/5p2/3P4/5NP1/PPP1PPBP/RNBQ1RK1 w - - 4 6",
    // QGA, QG Exchange, Chigorin, KIA vs French, Rossolimo, Taimanov, Kan, French Tarrasch,
    // Caro-Kann Panov.
    "rnbqkb1r/ppp2ppp/4pn2/8/2pP4/4PN2/PP3PPP/RNBQKB1R w KQkq - 0 5",
    "rnbqkb1r/ppp2ppp/5n2/3p4/3P4/2N5/PP2PPPP/R1BQKBNR w KQkq - 0 5",
    "r2qkbnr/ppp1pppp/2n5/3P4/3P4/5b2/PP2PPPP/RNBQKB1R w KQkq - 0 5",
    "rnbqkb1r/pp3ppp/4pn2/2pp4/4P3/3P1N2/PPPN1PPP/R1BQKB1R w KQkq c6 0 5",
    "r1bqk1nr/pp1pppbp/2n3p1/1Bp5/4P3/5N2/PPPP1PPP/RNBQ1RK1 w kq - 2 5",
    "r1bqkbnr/pp1p1ppp/2n1p3/8/3NP3/8/PPP2PPP/RNBQKB1R w KQkq - 1 5",
    "rnbqkbnr/1p1p1ppp/p3p3/8/3NP3/8/PPP2PPP/RNBQKB1R w KQkq - 0 5",
    "rnbqkb1r/pppn1ppp/4p3/3pP3/3P4/8/PPPN1PPP/R1BQKBNR w KQkq - 1 5",
    "rnbqkb1r/pp2pppp/5n2/3p4/2PP4/8/PP3PPP/RNBQKBNR w KQkq - 1 5",
    // A second 64 held-out lines, all standard and none transposing with the set above.
    "r1bqkb1r/pppp1ppp/2n5/1B2p3/4n3/5N2/PPPP1PPP/RNBQ1RK1 w kq - 0 5",
    "r1bqk2r/1pppbppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQ1RK1 w kq - 4 6",
    "r1bq1rk1/2ppbppp/p1n2n2/1p2p3/4P3/1B3N2/PPPP1PPP/RNBQR1K1 w - - 2 8",
    "r1bqk1nr/pppp1ppp/2n5/b3p3/2B1P3/2P2N2/P2P1PPP/RNBQK2R w KQkq - 1 6",
    "r1bqkb1r/pppp1ppp/2n2n2/8/3NP3/8/PPP2PPP/RNBQKB1R w KQkq - 1 5",
    "r1bq1rk1/ppp2ppp/2np1n2/1B2p3/1b2P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 0 7",
    "rnbqkb1r/pppp1ppp/3n4/4p2Q/2B5/2N5/PPPP1PPP/R1B1K1NR w KQkq - 2 5",
    "rnbqkb1r/ppp2ppp/5n2/3P4/5p2/5N2/PPPP2PP/RNBQKB1R w KQkq - 1 5",
    "r1bqkbnr/pppp1ppp/2n5/8/3QP3/8/PPP2PPP/RNB1KBNR w KQkq - 1 4",
    "rnbqkbnr/pppp1ppp/8/8/2B1P3/8/PB3PPP/RN1QK1NR b KQkq - 0 5",
    "rnbqkb1r/pp3ppp/2p2n2/3pp3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq d6 0 5",
    "rnbqkb1r/1p3ppp/p2p1n2/4p3/3NP3/2N5/PPP1BPPP/R1BQK2R w KQkq e6 0 7",
    "rnbqkb1r/1p3ppp/p2p1n2/4p3/3NP3/2N1B3/PPP2PPP/R2QKB1R w KQkq e6 0 7",
    "rnbq1rk1/pp2ppbp/3p1np1/8/3NP3/2N1BP2/PPP3PP/R2QKB1R w KQ - 1 8",
    "rnbqk2r/pp2bppp/3ppn2/8/3NP3/2N5/PPP1BPPP/R1BQK2R w KQkq - 2 7",
    "r1bqkb1r/pp2pppp/2np1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 3 6",
    "r1bqkbnr/pp1ppp1p/2n3p1/8/3NP3/8/PPP2PPP/RNBQKB1R w KQkq - 0 5",
    "r1bqkbnr/pp1p1ppp/2n1p3/1Bp5/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4",
    "rnbqkb1r/pp1ppppp/8/3nP3/3p4/2P5/PP3PPP/RNBQKBNR w KQkq - 0 5",
    "r1bqk1nr/pp2ppbp/2np2p1/2p5/4P3/2NP2P1/PPP2PBP/R1BQK1NR w KQkq - 0 6",
    "r1bqkbnr/pp1ppppp/2n5/8/4P3/2N5/PP3PPP/R1BQKBNR w KQkq - 1 5",
    "rnbqkb1r/pppn1ppp/4p3/3pP3/3P4/2N5/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    "r1bqkbnr/pppn1ppp/4p3/8/3PN3/8/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    "rnbqkb1r/ppp2ppp/5n2/3p4/3P4/5N2/PPP2PPP/RNBQKB1R w KQkq - 2 5",
    "rnbqkb1r/pp1n1ppp/4p3/2ppP3/3P1P2/2N5/PPP3PP/R1BQKBNR w KQkq c6 0 6",
    "r1bqkbnr/pp2pppp/2n5/3p4/3P4/3B4/PPP2PPP/RNBQK1NR w KQkq - 2 5",
    "rn1qkbnr/pp2pppp/2p5/3p4/4P3/2N2b1P/PPPP1PP1/R1BQKB1R w KQkq - 0 5",
    "r1bqkbnr/pp1npppp/2p5/8/3PN3/8/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    "rnb1kb1r/ppp1pppp/3q1n2/8/3P4/2N5/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    "rnbqkb1r/ppp1pppp/1n6/4p3/2PP1P2/8/PP4PP/RNBQKBNR w KQkq - 0 6",
    "rnbq1rk1/ppp1ppbp/3p1np1/8/3PPP2/2N2N2/PPP3PP/R1BQKB1R w KQ - 3 6",
    "rn1qk1nr/ppp1ppbp/3p2p1/8/2PPP1b1/5N2/PP3PPP/RNBQKB1R w KQkq - 1 5",
    "r1bqkb1r/ppp2ppp/2n2n2/3pp3/2P5/2N2NP1/PP1PPP1P/R1BQKB1R w KQkq d6 0 5",
    "rnbq1rk1/pppp1ppp/5n2/4p3/1bP5/2N3P1/PP1PPPBP/R1BQK1NR w KQ - 3 5",
    "rnbqkb1r/ppp2ppp/4pn2/3p4/2P1P3/2N5/PP1P1PPP/R1BQKBNR w KQkq d6 0 4",
    "rnbqkb1r/ppp2ppp/4pn2/4P3/2Pp4/2N5/PP1P1PPP/R1BQKBNR w KQkq - 0 5",
    "rn1qkbnr/pp3ppp/2p1p3/3p1b2/2P5/1P3N2/PB1PPPPP/RN1QKB1R w KQkq - 0 5",
    "rnbqkb1r/ppp2ppp/4pn2/8/2B5/4PN2/PP1P1PPP/RNBQK2R w KQkq - 0 5",
    "rnbq1rk1/ppp1bppp/4pn2/3p2B1/2PP4/2N1P3/PP3PPP/R2QKBNR w KQ - 1 6",
    "rnbqk2r/ppp1bppp/5n2/3p2B1/3P4/2N5/PP2PPPP/R2QKBNR w KQkq - 2 6",
    "rnbqkb1r/pp3ppp/4pn2/2p5/2BP4/4PN2/PP3PPP/RNBQK2R w KQkq c6 0 6",
    "rnbqkb1r/p3pppp/2p2n2/1p6/2pP4/2N1PN2/PP3PPP/R1BQKB1R w KQkq b6 0 6",
    "rnbqkb1r/pp3ppp/2p1pn2/6B1/2pP4/2N2N2/PP2PPPP/R2QKB1R w KQkq - 0 6",
    "rnbq1rk1/pppp1ppp/4pn2/8/2PP4/P1b5/1PQ1PPPP/R1B1KBNR w KQ - 0 6",
    "rnbq1rk1/ppp2ppp/4pn2/3p4/1bPP4/2NBP3/PP3PPP/R1BQK1NR w KQ d6 0 6",
    "rn1qkb1r/pbpp1ppp/1p2pn2/8/2PP4/P4N2/1P2PPPP/RNBQKB1R w KQkq - 1 5",
    "rnb1k2r/ppppqppp/4pn2/8/1bPP4/5N2/PP1BPPPP/RN1QKB1R w KQkq - 4 5",
    "rnbqk2r/ppp1ppbp/5np1/8/2pP4/1QN2N2/PP2PPPP/R1B1KB1R w KQkq - 0 6",
    "rnbq1rk1/ppp1ppbp/3p1np1/8/2PPPP2/2N5/PP4PP/R1BQKBNR w KQ - 1 6",
    "rnbqkb1r/pp1p1p1p/5np1/2pP4/8/2N5/PP2PPPP/R1BQKBNR w KQkq - 0 6",
    "rnbqkb1r/1pp2ppp/p3pn2/8/2pP4/5NP1/PP2PPBP/RNBQK2R w KQkq - 0 6",
    "rnbqk2r/pppp2pp/4pn2/5p2/1bPP4/2N2N2/PP2PPPP/R1BQKB1R w KQkq - 2 5",
    "rnbqkb1r/pppp2pp/4pn2/6B1/3Pp3/2N5/PPP2PPP/R2QKBNR w KQkq - 0 5",
    "rn1qk1nr/pbpp1ppp/1p2p3/8/1b1PP3/2N2N2/PPP2PPP/R1BQKB1R w KQkq - 2 5",
    "rnbqkbnr/ppp1pppp/8/3P4/4p3/2N5/PPP2PPP/R1BQKBNR w KQkq - 1 5",
    "rnbqkb1r/pp2pp1p/3p1np1/2p5/4P3/3P1NP1/PPP2P1P/RNBQKB1R w KQkq - 0 5",
    "rnbqk2r/ppp1ppbp/3p1np1/8/3P1B2/4PN2/PPP2PPP/RN1QKB1R w KQkq - 0 5",
    "rnbqk2r/pp1pbppp/4pn2/2p3B1/3P4/2P2N2/PP2PPPP/RN1QKB1R w KQkq - 1 5",
    "rn1qkb1r/pb1p1ppp/1p2pn2/2p5/3P4/3BPN2/PPP2PPP/RNBQ1RK1 w kq - 2 6",
    "r1bqkb1r/pp2pppp/2n2n2/2pp4/3P1P2/2PBP3/PP4PP/RNBQK1NR b KQkq f3 0 5",
    "rn1qkb1r/ppp1pppp/5n2/3p1bB1/3P4/2N5/PPP1PPPP/R2QKBNR w KQkq - 4 4",
    "rnbqkb1r/ppp1pppp/5n2/8/3P4/2N2p2/PPP3PP/R1BQKBNR w KQkq - 0 5",
    "rnbqk2r/pppp1ppp/5n2/4B3/1b6/8/P1PPPPPP/RN1QKBNR w KQkq - 1 4",
    "r1bqk2r/ppp2ppp/2np1n2/2b1p3/2B1P3/2PP1N2/PP3PPP/RNBQK2R w KQkq - 0 6",
];

/// Identity of an opening position for deduplication: board, side to move, castling
/// rights and en-passant target. Lines that transposed share this key.
pub fn opening_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Distinct openings touched and distinct games played by a match that asks for `games`
/// from `openings` deduplicated lines. Each line is played from both colours, so games
/// beyond `2 * openings` repeat the set.
pub fn distinct_game_budget(openings: usize, games: usize) -> (usize, usize) {
    (openings.min(games.div_ceil(2)), games.min(openings * 2))
}

/// Keep the first of each distinct opening position, preserving order. A longer match
/// repeats the deduplicated set, so the distinct-game count is its length times two.
pub fn distinct_openings<'a>(fens: &[&'a str]) -> Vec<&'a str> {
    let mut seen = std::collections::HashSet::new();
    fens.iter()
        .copied()
        .filter(|fen| seen.insert(opening_key(fen)))
        .collect()
}

/// Build the game order for a match, starting at an opening offset. A batch can therefore
/// cover a different part of a long opening set without repeating the first openings.
pub fn opening_pairs<'a>(fens: &'a [&'a str], offset: usize, games: usize) -> Vec<(&'a str, bool)> {
    fens.iter()
        .cycle()
        .skip(offset)
        .flat_map(|fen| [(*fen, true), (*fen, false)])
        .take(games)
        .collect()
}

/// Seeded short random walks from a variant's start position.
///
/// A match on a variant without a fixed book would otherwise play one position over and over.
/// `--openings none` asks for this many distinct starts instead, each reached by a few random
/// legal moves: every game differs, both sides get a normal opening, and the set is
/// reproducible from the seed. Walks that reach a decided position are discarded.
pub fn variant_openings(
    rules: &dyn GameRules,
    games: usize,
    seed: u64,
    plies: usize,
) -> Vec<String> {
    let target = games.div_ceil(2).max(1);
    let mut state = seed | 1;
    let mut out: Vec<String> = Vec::new();
    let mut moves = Vec::new();
    for _ in 0..target * 40 {
        if out.len() >= target {
            break;
        }
        let mut pos = rules.start_position();
        let mut decided = false;
        for _ in 0..plies {
            moves.clear();
            movegen::generate_legal_into(&mut pos, rules, &mut moves);
            if moves.is_empty() {
                decided = true;
                break;
            }
            let pick = (next_random(&mut state) % moves.len() as u64) as usize;
            pos.make(moves[pick], rules.variant());
            if rules.outcome(&pos).is_some() {
                decided = true;
                break;
            }
        }
        if decided {
            continue;
        }
        let fen = pos.fen(rules.variant());
        if !out.contains(&fen) {
            out.push(fen);
        }
    }
    if out.is_empty() {
        out.push(rules.start_fen().to_string());
    }
    out
}

/// Advance a small seeded generator, so random games are reproducible without a
/// dependency.
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A finished game: its outcome, plies and UCI moves, so a match can be saved and replayed.
pub struct GameRecord {
    pub outcome: Option<Outcome>,
    pub plies: usize,
    pub moves: Vec<String>,
}

/// Play one game from `fen`, returning its outcome (`None` when `max_plies` is reached)
/// and the number of plies played.
pub fn play_game(
    rules: &dyn GameRules,
    fen: &str,
    white: Player,
    black: Player,
    max_plies: usize,
) -> Result<(Option<Outcome>, usize), String> {
    let game = play_game_record(rules, fen, white, black, max_plies)?;
    Ok((game.outcome, game.plies))
}

/// Play one game and keep its moves. The rules' outcome is checked before every move, so a
/// mate, a repetition or the halfmove rule ends the game as soon as it has happened.
pub fn play_game_record(
    rules: &dyn GameRules,
    fen: &str,
    white: Player,
    black: Player,
    max_plies: usize,
) -> Result<GameRecord, String> {
    let mut pos = rules.position(fen)?;
    let v = rules.variant();
    let mut players = [white, black];
    let mut history = Vec::new();
    // Only a random or UCI player needs the legal moves; a search generates its own.
    let mut legal = Vec::new();
    for ply in 0..max_plies {
        if let Some(outcome) = rules.outcome(&pos) {
            return Ok(GameRecord {
                outcome: Some(outcome),
                plies: ply,
                moves: history,
            });
        }
        let player = &mut players[pos.turn.idx()];
        let mv = match player {
            Player::Engine(limits) => search::search(&mut pos, rules, *limits).best,
            Player::EngineRules {
                limits,
                rules: player_rules,
            } => search::search(&mut pos, player_rules.as_ref(), *limits).best,
            Player::EngineTuned { limits, tuning } => {
                search::search_with_tuning(&mut pos, rules, *limits, *tuning).best
            }
            Player::Reference(depth) => search::search(&mut pos, rules, Limits::depth(*depth)).best,
            Player::Random(seed) => {
                movegen::generate_legal_into(&mut pos, rules, &mut legal);
                // `outcome` has cleared the stalemate, so there is a legal move.
                Some(legal[(next_random(seed) % legal.len() as u64) as usize])
            }
            Player::Uci { engine, limits } => {
                let text = engine.best_move(fen, &history, *limits)?;
                let Some(text) = text else {
                    return Ok(GameRecord {
                        outcome: None,
                        plies: ply,
                        moves: history,
                    });
                };
                movegen::generate_legal_into(&mut pos, rules, &mut legal);
                let mv = uci::parse_move(v, &pos, &legal, &text).ok_or_else(|| {
                    format!(
                        "foreign engine gave illegal move {text:?} in {}",
                        pos.fen(v)
                    )
                })?;
                Some(mv)
            }
        };
        let Some(mv) = mv else {
            return Ok(GameRecord {
                outcome: None,
                plies: ply,
                moves: history,
            });
        };
        history.push(uci::move_text(&pos, v, mv));
        pos.make(mv, v);
    }
    Ok(GameRecord {
        outcome: None,
        plies: max_plies,
        moves: history,
    })
}

/// Play `games` games concurrently and return one result per game in input order.
///
/// `play` is called with the game index and must construct its own players, search state
/// and RNG inside the call. No game shares a searcher, a transposition table or a generator
/// with another (the search's table cache is thread-local), so scheduling only decides which
/// worker runs a game, never its result. With one thread this is exactly the serial loop.
pub fn play_games_parallel<F>(
    games: usize,
    threads: usize,
    play: F,
) -> Vec<Result<GameRecord, String>>
where
    F: Fn(usize) -> Result<GameRecord, String> + Sync,
{
    if games == 0 {
        return Vec::new();
    }
    let threads = threads.max(1).min(games);
    if threads == 1 {
        return (0..games).map(play).collect();
    }
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<Result<GameRecord, String>>>> =
        (0..games).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= games {
                    break;
                }
                *results[index].lock().expect("match result slot poisoned") = Some(play(index));
            });
        }
    });
    results
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .expect("match result slot poisoned")
                .expect("every game result is filled")
        })
        .collect()
}

/// Counts and derived statistics for one match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchStats {
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
}

impl MatchStats {
    pub fn new(wins: usize, draws: usize, losses: usize) -> MatchStats {
        MatchStats {
            games: wins + draws + losses,
            wins,
            draws,
            losses,
        }
    }

    /// Fraction of the available points, counting a draw as half a point.
    pub fn score(&self) -> f64 {
        if self.games == 0 {
            return 0.0;
        }
        (self.wins as f64 + self.draws as f64 / 2.0) / self.games as f64
    }

    pub fn elo(&self) -> f64 {
        elo(self.score())
    }

    /// Standard error of the mean game score from the observed W/L/D spread. This treats
    /// each game as an independent observation, which is right for the paired opening set
    /// because each line is played once from each colour.
    pub fn score_error(&self) -> f64 {
        if self.games < 2 {
            return 0.0;
        }
        let score = self.score();
        let squared = self.wins as f64 * (1.0 - score).powi(2)
            + self.draws as f64 * (0.5 - score).powi(2)
            + self.losses as f64 * score.powi(2);
        (squared / (self.games as f64 - 1.0) / self.games as f64).sqrt()
    }

    /// Approximate 95% interval for the Elo difference. A Wilson score interval is used
    /// before the logistic mapping because a normal approximation can put a bound past
    /// 1.0 at a near-shutout score; clamping that bound then produces an Elo upper bound
    /// below the point estimate. Wilson bounds stay ordered around the observed score.
    pub fn elo_interval_95(&self) -> (f64, f64) {
        if self.games == 0 {
            let point = elo(self.score());
            return (point, point);
        }
        let score = self.score();
        let n = self.games as f64;
        let z = 1.96;
        let denominator = 1.0 + z * z / n;
        let center = (score + z * z / (2.0 * n)) / denominator;
        let half = z * (score * (1.0 - score) / n + z * z / (4.0 * n * n)).sqrt() / denominator;
        let low = elo((center - half).clamp(0.0, 1.0));
        let high = elo((center + half).clamp(0.0, 1.0));
        (low, high)
    }
}

/// Elo difference implied by a match score in `[0, 1]`, clamped to `±800` so a shutout
/// still gives a number instead of an infinity.
pub fn elo(score: f64) -> f64 {
    if score <= 0.0 {
        -800.0
    } else if score >= 1.0 {
        800.0
    } else {
        let elo = -400.0 * (1.0 / score - 1.0).log10();
        // An even score is elo 0, not -0, so the printed estimate reads cleanly.
        if elo == 0.0 {
            0.0
        } else {
            elo
        }
    }
}
