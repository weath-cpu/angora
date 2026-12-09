//! Randomized self-play invariants for every built-in variant.
//!
//! One seeded walk plays full games from each variant's start position and, after every
//! move, checks the incremental Zobrist hash against a fresh scan, each side's maintained
//! piece/royal lists against a fresh square scan, and that make/unmake restores the exact
//! hash and lists. Failures name the variant, game, ply and move, and every walk uses a
//! fixed seed, so a failure is reproducible.
//!
//! The per-variant tests only assert what that variant can actually reach: a ply count and
//! at least one capture for all of them, state-change moves and marked pieces only for
//! Remorse (the sole variant that marks captures), and a finished game only where random
//! play reliably produces one.

use angora::board::STATE_CLEAN;
use angora::movegen;
use angora::rules::{self, GameRules};
use angora::{Move, Position, Side, Sq, Variant};

/// SplitMix64: deterministic, dependency-free, good enough to shuffle legal moves.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick(&mut self, len: usize) -> usize {
        (self.next() % len as u64) as usize
    }
}

#[derive(Debug, Default)]
struct Walk {
    games: usize,
    plies: usize,
    captures: usize,
    /// Positions where at least one piece carried a non-clean rule state.
    marked_plies: usize,
    /// State-change moves (absolution, in-place upgrades) that were played.
    state_changes: usize,
    /// Drop moves that were played.
    drops: usize,
    /// Promotion moves that were played.
    promotions: usize,
    /// Castling moves that were played.
    castles: usize,
    /// Games that ended in an outcome instead of hitting the ply cap.
    finished: usize,
}

/// The maintained lists, recomputed from the square array.
fn expected_lists(pos: &Position) -> Vec<Vec<Sq>> {
    Side::ALL
        .iter()
        .map(|&side| {
            pos.squares
                .iter()
                .enumerate()
                .filter(|(_, piece)| !piece.is_empty() && piece.side == side as u8)
                .map(|(sq, _)| sq as Sq)
                .collect()
        })
        .collect()
}

fn check_invariants(pos: &Position, variant: &Variant, context: &str) {
    assert_eq!(
        pos.hash(),
        pos.computed_hash(),
        "incremental hash broke at {context}"
    );
    let lists = expected_lists(pos);
    for (i, side) in Side::ALL.iter().enumerate() {
        assert_eq!(
            pos.piece_squares(*side),
            lists[i].as_slice(),
            "piece list for {side:?} broke at {context}"
        );
        let royals: Vec<Sq> = lists[i]
            .iter()
            .copied()
            .filter(|&sq| variant.pieces[side.idx()][pos.square(sq).kind as usize].royal)
            .collect();
        assert_eq!(
            pos.royal_squares(*side),
            royals.as_slice(),
            "royal list for {side:?} broke at {context}"
        );
    }
}

/// Play `games` seeded games of `rules` from its start position.
fn walk(rules: &dyn GameRules, seed: u64, games: usize, max_plies: usize) -> Walk {
    walk_from(rules, rules.start_fen(), seed, games, max_plies)
}

/// How a walk chooses among the legal moves.
#[derive(Clone, Copy)]
enum Pick {
    /// Every legal move is equally likely.
    Uniform,
    /// Captures and promotions are weighted up (castling a little), because those are the
    /// rare paths a uniform walk almost never reaches.
    Weighted,
}

/// A biased pick: captures and promotions exercise the rare paths, so they carry weight.
fn pick_weighted(rng: &mut Rng, pos: &Position, moves: &[Move]) -> usize {
    let weights: Vec<u32> = moves
        .iter()
        .map(|mv| {
            let capture = !pos.square(mv.to()).is_empty() || mv.is_en_passant();
            1 + 7 * u32::from(capture)
                + 7 * u32::from(mv.is_promotion())
                + 3 * u32::from(mv.is_castle())
        })
        .collect();
    let total: u32 = weights.iter().sum();
    let mut roll = (rng.next() % total as u64) as u32;
    for (i, weight) in weights.iter().enumerate() {
        if roll < *weight {
            return i;
        }
        roll -= *weight;
    }
    moves.len() - 1
}

/// Play `games` seeded games from `fen` and hold every position to the board invariants.
fn walk_from(rules: &dyn GameRules, fen: &str, seed: u64, games: usize, max_plies: usize) -> Walk {
    walk_from_with(rules, fen, seed, games, max_plies, Pick::Uniform)
}

/// Play `games` seeded games from `fen`, choosing moves with `pick`.
fn walk_from_with(
    rules: &dyn GameRules,
    fen: &str,
    seed: u64,
    games: usize,
    max_plies: usize,
    pick: Pick,
) -> Walk {
    let variant = rules.variant();
    let mut rng = Rng(seed);
    let mut walk = Walk::default();
    let mut moves = Vec::new();

    for game in 0..games {
        let mut pos = rules
            .position(fen)
            .expect("the walk's start FEN must be valid");
        walk.games += 1;
        for ply in 0..max_plies {
            moves.clear();
            movegen::generate_legal_into(&mut pos, rules, &mut moves);
            if moves.is_empty() {
                break;
            }
            let mv = match pick {
                Pick::Uniform => moves[rng.pick(moves.len())],
                Pick::Weighted => moves[pick_weighted(&mut rng, &pos, &moves)],
            };
            let context = format!(
                "{} game {game} ply {ply} move {}",
                rules.name(),
                describe(&pos, mv)
            );

            let hash_before = pos.hash();
            let lists_before = expected_lists(&pos);

            pos.make(mv, variant);
            walk.plies += 1;
            walk.captures += usize::from(pos.last_captured().is_some());
            walk.state_changes += usize::from(mv.is_state_change());
            walk.drops += usize::from(mv.is_drop());
            walk.promotions += usize::from(mv.is_promotion());
            walk.castles += usize::from(mv.is_castle());
            if pos.squares.iter().any(|piece| piece.state != STATE_CLEAN) {
                walk.marked_plies += 1;
            }
            check_invariants(&pos, variant, &context);

            // A position reached by moves must hash exactly like the same FEN re-loaded.
            // Variants that mark pieces omit this: FEN does not carry rule state.
            if variant.capture_state.is_none()
                || pos.squares.iter().all(|piece| piece.state == STATE_CLEAN)
            {
                let loaded = Position::from_fen(&pos.fen(variant), variant)
                    .expect("the position's own FEN must load");
                assert_eq!(
                    loaded.hash(),
                    pos.hash(),
                    "FEN reload hash differs at {context}"
                );
            }

            // The move must also unwind exactly, hash and lists included.
            pos.unmake(mv, variant);
            assert_eq!(
                pos.hash(),
                hash_before,
                "unmake restored the wrong hash at {context}"
            );
            assert_eq!(
                expected_lists(&pos),
                lists_before,
                "unmake restored the wrong lists at {context}"
            );
            pos.make(mv, variant);

            if rules.outcome(&pos).is_some() {
                walk.finished += 1;
                break;
            }
        }
    }
    walk
}

fn builtin(name: &str) -> Box<dyn GameRules> {
    rules::find(name).unwrap_or_else(|| panic!("{name} is not a built-in variant"))
}

/// Short, readable move description for assertion messages.
fn describe(pos: &Position, mv: angora::Move) -> String {
    let mut text = format!(
        "{}{}",
        pos.geom.algebraic(mv.from()),
        pos.geom.algebraic(mv.to())
    );
    if mv.is_state_change() {
        text.push_str(&format!("(state {})", mv.new_state()));
    }
    text
}

#[test]
fn weighted_walk_reaches_castles_and_promotions() {
    // Both start positions are one ply away from the rare move, so the weighting makes the
    // paths cheap to reach while every ply still gets the hash/list/unmake checks.
    let castling = walk_from_with(
        builtin("orthodox").as_ref(),
        "r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w KQkq - 0 1",
        0xCA57_1208,
        4,
        200,
        Pick::Weighted,
    );
    assert!(
        castling.castles >= 1,
        "weighted play never castled: {castling:?}"
    );

    let promoting = walk_from_with(
        builtin("orthodox").as_ref(),
        "7k/PPPPPPPP/8/8/8/8/PPPPPPPP/K7 w - - 0 1",
        0x9A0A_1208,
        2,
        100,
        Pick::Weighted,
    );
    assert!(
        promoting.promotions >= 1,
        "weighted play never promoted: {promoting:?}"
    );
}

#[test]
fn atomic_self_play_keeps_board_invariants() {
    // Explosions remove several pieces at once, so the incremental hash, the piece lists and
    // unmake are the things this walk is really checking.
    let walk = walk(builtin("atomic").as_ref(), 0xA70C_1208, 6, 1_000);
    // Atomic games end in an explosion, by the fifty-move rule or by repetition, so the walk
    // is expected to finish every game rather than to fill the cap.
    assert_eq!(walk.finished, walk.games, "every game should end: {walk:?}");
    assert!(walk.plies >= 400, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn duck_self_play_keeps_board_invariants() {
    // Every other ply is a duck placement, so a phase bug shows up as a broken FEN, hash or
    // piece list long before the game ends.
    let walk = walk(builtin("duckchess").as_ref(), 0xD0CC_1208, 3, 300);
    assert!(walk.plies >= 300, "too few plies: {walk:?}");
    assert!(walk.drops >= 1, "the duck was never placed: {walk:?}");
}

#[test]
fn orthodox_self_play_keeps_board_invariants() {
    let walk = walk(builtin("orthodox").as_ref(), 0x0A17_0D0C_2026, 6, 300);
    assert!(walk.plies >= 600, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn capablanca_self_play_keeps_board_invariants() {
    let walk = walk(builtin("capablanca").as_ref(), 0xCA9A_B1A2_2026, 6, 300);
    assert!(walk.plies >= 600, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn petit_self_play_keeps_board_invariants() {
    let walk = walk(builtin("petit").as_ref(), 0x9E7_1206, 8, 300);
    assert!(walk.plies >= 300, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn cannons_self_play_keeps_board_invariants() {
    let walk = walk(builtin("cannons").as_ref(), 0xCA11_0205, 6, 300);
    assert!(walk.plies >= 600, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn maharaja_self_play_keeps_board_invariants() {
    let walk = walk(builtin("maharaja").as_ref(), 0x3A4A_1206, 6, 300);
    assert!(walk.plies >= 300, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
}

#[test]
fn predator_self_play_keeps_board_invariants() {
    // Predator games end by extinction or a king taking the queen, so random play finishes
    // quickly; the walk still checks every position before the game ends.
    let walk = walk(builtin("predator").as_ref(), 0x9ED2_1206, 8, 300);
    assert!(walk.plies >= 300, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
    assert!(
        walk.finished >= 1,
        "no Predator game reached a terminal outcome"
    );
}

#[test]
fn crazyhouse_self_play_keeps_board_invariants() {
    let walk = walk(builtin("crazyhouse").as_ref(), 0xC4A2_1206, 8, 300);
    assert!(walk.plies >= 500, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture, so no hand could begin");
    assert!(walk.drops >= 1, "no drop was played: {walk:?}");
}

#[test]
fn crazyhouse_promoted_flow_keeps_board_invariants() {
    // Start with a promoted queen, an enemy rook on its file and a pawn in hand, so a
    // capture, a drop, and the promoted-identity FEN round-trip are all reachable.
    let walk = walk_from(
        builtin("crazyhouse").as_ref(),
        "3rk3/8/8/8/3Q4/8/8/4K3 w - - 0 1 P d4",
        0x9D0D_1206,
        6,
        300,
    );
    assert!(walk.plies >= 300, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture: {walk:?}");
    assert!(walk.drops >= 1, "no drop: {walk:?}");
}

#[test]
fn remorse_self_play_keeps_board_invariants() {
    let walk = walk(builtin("remorse").as_ref(), 0x5EED_2026_1206, 8, 300);
    assert!(walk.plies >= 500, "too few plies: {walk:?}");
    assert!(walk.captures >= 1, "no capture, so guilt never began");
    assert!(
        walk.state_changes >= 1,
        "no state change was played: {walk:?}"
    );
    assert!(walk.marked_plies >= 1, "no position carried a marked piece");
}

/// A position reached by moves and the same position loaded from FEN must hash identically,
/// and the side-to-move key must be part of the hash.
///
/// This pins the regression where `make` (and `make_null`) XORed the side key twice: the
/// incremental hash then omitted the side to move, so the FEN reload differed and a position
/// hashed the same as its side-flipped twin.
#[test]
fn hash_matches_fen_reload_and_includes_side_to_move() {
    let rules = builtin("orthodox");
    let variant = rules.variant();

    // A short seeded line, replayed move by move into the same start.
    let mut rng = Rng(0x1DE_A1206);
    let mut pos = rules.start_position();
    let mut moves = Vec::new();
    for ply in 0..40 {
        moves.clear();
        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut moves);
        let mv = moves[rng.pick(moves.len())];
        pos.make(mv, variant);
        assert_eq!(
            pos.hash(),
            pos.computed_hash(),
            "incremental hash broke at ply {ply}"
        );
        let loaded = Position::from_fen(&pos.fen(variant), variant).expect("valid FEN");
        assert_eq!(
            loaded.hash(),
            pos.hash(),
            "a move-reached position and its FEN reload must hash the same (ply {ply})"
        );
    }

    // The same placement with the other side to move is a different position.
    let white =
        Position::from_fen("4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1", variant).expect("valid FEN");
    let black =
        Position::from_fen("4k3/8/8/8/3p4/2B5/8/3RK3 b - - 0 1", variant).expect("valid FEN");
    assert_ne!(
        white.hash(),
        black.hash(),
        "the side to move must be part of the hash"
    );

    // Null moves flip the side and must keep the two hashes distinct too.
    let mut pos = rules.start_position();
    pos.make_null();
    assert_eq!(
        pos.hash(),
        pos.computed_hash(),
        "the null move must keep the incremental hash consistent"
    );
    assert_ne!(
        pos.hash(),
        rules.start_position().hash(),
        "the null move must change the hash"
    );
}
