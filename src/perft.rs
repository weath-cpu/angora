//! Reference node counting, used to verify move generation against published numbers.

use crate::board::{Move, Position};
use crate::movegen;
use crate::piece::Side;
use crate::rules::GameRules;

/// Has a royal piece already disappeared in a variant where that ends the game? Atomic chess
/// explodes kings, and a reference engine counts no nodes beyond the explosion, so neither do
/// we. Variants that count positions without a king (the pawn-only reference positions of
/// antichess) keep the plain walk.
fn royal_has_fallen(pos: &Position, rules: &dyn GameRules) -> bool {
    if !rules.perft_stops_without_royal() {
        return false;
    }
    let v = rules.variant();
    Side::ALL
        .iter()
        .any(|&side| v.pieces[side.idx()].iter().any(|p| p.royal) && !pos.has_royal(side))
}

pub fn perft(pos: &mut Position, rules: &dyn GameRules, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    if royal_has_fallen(pos, rules) {
        return 0;
    }
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    if depth == 1 {
        return moves.len() as u64;
    }
    let v = rules.variant();
    let mut nodes = 0;
    for mv in moves {
        pos.make(mv, v);
        nodes += perft(pos, rules, depth - 1);
        pos.unmake(mv, v);
    }
    nodes
}

/// Per-root-move node counts, for debugging move generation.
pub fn perft_divide(pos: &mut Position, rules: &dyn GameRules, depth: u32) -> Vec<(Move, u64)> {
    let mut moves = Vec::new();
    movegen::generate_legal_into(pos, rules, &mut moves);
    let v = rules.variant();
    let mut out = Vec::new();
    for mv in moves {
        pos.make(mv, v);
        let count = perft(pos, rules, depth.saturating_sub(1));
        pos.unmake(mv, v);
        out.push((mv, count));
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}
