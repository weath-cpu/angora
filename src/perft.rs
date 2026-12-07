//! Reference node counting, used to verify move generation against published numbers.

use crate::board::{Move, Position};
use crate::movegen;
use crate::rules::GameRules;

pub fn perft(pos: &mut Position, rules: &dyn GameRules, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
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
