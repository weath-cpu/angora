//! Static evaluation: material, piece squares, mobility, pawn structure and simple king
//! safety.
//!
//! Everything is variant-blind: mobility walks the same atom traversal as move generation, and
//! the king safety term only needs to know which pieces are royal and where a side's pawns
//! start, both of which are variant data.

use crate::board::{Position, MAX_SQ};
use crate::movegen;
use crate::piece::Side;
use crate::variant::Variant;

/// Bonus for having the move.
const TEMPO: i32 = 10;
/// Centipawns per extra reachable move (capped, so huge boards cannot dominate).
const MOBILITY_WEIGHT: i32 = 2;
const MOBILITY_CAP: i32 = 40;
/// Centipawns per enemy attack into the 3x3 area around a royal piece.
const KING_DANGER_WEIGHT: i32 = 4;
/// Centipawns per own pawn directly in front of a royal piece.
const SHIELD_WEIGHT: i32 = 5;
/// Centipawns off per extra pawn stacked on a file (doubled pawns).
const DOUBLED_WEIGHT: i32 = 10;
/// Centipawns off per pawn with no friendly pawn on an adjacent file (isolated pawns).
const ISOLATED_WEIGHT: i32 = 12;
/// Centipawns on per rank a passed pawn has advanced from its start row.
const PASSED_WEIGHT: i32 = 10;
/// The passed-pawn advance is capped at this many ranks, so a tall board cannot
/// dominate the score (a seventh-rank passer is then worth 60, the conventional bonus).
const PASSED_ADVANCE_CAP: u8 = 6;
/// Sentinel for `pawn_min_y`: no pawn of that side on the file, so it never blocks a
/// passed pawn.
const NO_PAWN: u8 = u8::MAX;
/// Non-pawn material at which king pressure is at full strength; below it fades to a quarter.
const FULL_PHASE_MATERIAL: i32 = 6000;

/// Everything the evaluator needs, gathered in one pass over the board.
struct Analysis {
    /// `attacks[side][square]`: how many non-royal pieces of `side` reach that square.
    attacks: [[u16; MAX_SQ]; 2],
    /// `mobility[side]`: total target squares reached by `side`'s non-royal pieces.
    mobility: [i32; 2],
    /// `pawns_per_file[side][x]`: how many of `side`'s pawns stand on file `x`.
    pawns_per_file: [[u16; MAX_SQ]; 2],
    /// `pawn_min_y[side][x]`: lowest rank of `side`'s pawns on file `x` (`NO_PAWN` when
    /// none, which is never below a pawn).
    pawn_min_y: [[u8; MAX_SQ]; 2],
    /// `pawn_max_y[side][x]`: highest rank of `side`'s pawns on file `x` (0 when none,
    /// which is never above a pawn).
    pawn_max_y: [[u8; MAX_SQ]; 2],
    /// Total non-pawn, non-royal material on the board (both sides), for the phase.
    non_pawn_material: i32,
    /// Material plus piece-square values, white-positive.
    material: i32,
    /// Material held in each side's hand, white-positive.
    hand_material: i32,
}

/// Walk every piece once, collecting material, attack counts, mobility and phase.
fn analyze(pos: &Position, v: &Variant) -> Analysis {
    let mut analysis = Analysis {
        attacks: [[0; MAX_SQ]; 2],
        mobility: [0; 2],
        pawns_per_file: [[0; MAX_SQ]; 2],
        pawn_min_y: [[NO_PAWN; MAX_SQ]; 2],
        pawn_max_y: [[0; MAX_SQ]; 2],
        non_pawn_material: 0,
        material: 0,
        hand_material: 0,
    };
    for side in Side::ALL {
        let s = side.idx();
        let sign = if side == Side::White { 1 } else { -1 };
        for &sq in pos.piece_squares(side) {
            let piece = pos.square(sq);
            let spec = &v.pieces[s][piece.kind as usize];
            analysis.material += sign * (spec.value + v.pst[s][piece.kind as usize][sq as usize]);
            let pawn = v.pawn_kinds[s] == Some(piece.kind);
            let (x, y) = pos.geom.xy(sq);
            if !spec.royal && !pawn {
                analysis.non_pawn_material += spec.value;
            }
            if pawn {
                // Pawn structure, per file: how many pawns, and the lowest/highest rank.
                let f = x as usize;
                analysis.pawns_per_file[s][f] += 1;
                analysis.pawn_min_y[s][f] = analysis.pawn_min_y[s][f].min(y);
                analysis.pawn_max_y[s][f] = analysis.pawn_max_y[s][f].max(y);
            }
            if spec.royal {
                continue;
            }
            for atom in &spec.atoms {
                movegen::for_each_target_at(pos, v, x, y, piece, atom, |to, _| {
                    analysis.attacks[s][to as usize] += 1;
                    analysis.mobility[s] += 1;
                });
            }
        }
        // Held pieces are real material even though they are not on the board.
        for (kind, spec) in v.pieces[s].iter().enumerate().skip(1) {
            analysis.hand_material += sign * pos.hand_count(side, kind as u8) as i32 * spec.value;
        }
    }
    analysis
}

/// Mobility of both sides (white, black): total target squares of their non-royal pieces.
pub fn mobility(pos: &Position, v: &Variant) -> [i32; 2] {
    analyze(pos, v).mobility
}

/// King safety, white-positive: pawn shield minus enemy pressure around royal pieces.
pub fn king_safety(pos: &Position, v: &Variant) -> i32 {
    king_safety_term(pos, v, &analyze(pos, v))
}

fn king_safety_term(pos: &Position, v: &Variant, analysis: &Analysis) -> i32 {
    // Pressure runs at full strength in the middlegame and fades to a quarter in the endgame,
    // where activity matters more than shelter. `phase` is per-mille.
    let phase = (analysis.non_pawn_material / (FULL_PHASE_MATERIAL / 1000)).clamp(250, 1000);

    let mut totals = [0i32; 2];
    for side in Side::ALL {
        let s = side.idx();
        let enemy = side.flip().idx();
        for &sq in pos.royal_squares(side) {
            let (x, y) = pos.geom.xy(sq);
            let mut danger = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(n) = pos.geom.sq_on(x as i32 + dx, y as i32 + dy) {
                        danger += analysis.attacks[enemy][n as usize] as i32;
                    }
                }
            }
            let mut shield = 0;
            if let Some(pawn_kind) = v.pawn_kinds[s] {
                let dir: i32 = if side == Side::White { 1 } else { -1 };
                for dx in -1..=1 {
                    if let Some(n) = pos.geom.sq_on(x as i32 + dx, y as i32 + dir) {
                        let p = pos.square(n);
                        if !p.is_empty() && p.side == s as u8 && p.kind == pawn_kind {
                            shield += 1;
                        }
                    }
                }
            }
            let pressure = danger * KING_DANGER_WEIGHT * phase / 1000;
            totals[s] += shield * SHIELD_WEIGHT - pressure;
        }
    }
    totals[0] - totals[1]
}

/// Pawn structure, white-positive: doubled and isolated pawns off, passed pawns on.
pub fn pawn_structure(pos: &Position, v: &Variant) -> i32 {
    pawn_structure_term(pos, v, &analyze(pos, v))
}

/// Is a `side` pawn on `(x, y)` passed, i.e. unblocked by an enemy pawn ahead on this
/// or an adjacent file? Only the per-file front ranks are needed, so no board scan.
fn is_passed(analysis: &Analysis, side: Side, width: u8, x: u8, y: u8) -> bool {
    let enemy = side.flip().idx();
    let lo = x.saturating_sub(1) as usize;
    let hi = (x + 1).min(width - 1) as usize;
    match side {
        // A white pawn is passed when no black pawn is ahead of it (a higher rank).
        Side::White => (lo..=hi).all(|f| analysis.pawn_max_y[enemy][f] <= y),
        // A black pawn is passed when no white pawn is ahead of it (a lower rank).
        Side::Black => (lo..=hi).all(|f| analysis.pawn_min_y[enemy][f] >= y),
    }
}

fn pawn_structure_term(pos: &Position, v: &Variant, analysis: &Analysis) -> i32 {
    let width = pos.geom.w as usize;
    let mut totals = [0i32; 2];
    for side in Side::ALL {
        let s = side.idx();
        let mut total = 0;
        for x in 0..width {
            let count = analysis.pawns_per_file[s][x];
            if count == 0 {
                continue;
            }
            // Every pawn beyond the first on a file is doubled.
            total -= DOUBLED_WEIGHT * (count as i32 - 1);
            // With no friendly pawn on either adjacent file, every pawn here is isolated.
            let left = x > 0 && analysis.pawns_per_file[s][x - 1] > 0;
            let right = x + 1 < width && analysis.pawns_per_file[s][x + 1] > 0;
            if !left && !right {
                total -= ISOLATED_WEIGHT * count as i32;
            }
        }
        // Passed pawns: walk only this side's pawns, the per-file front ranks already
        // say whether an enemy pawn can block them.
        if let Some(pawn_kind) = v.pawn_kinds[s] {
            let start = v.pawn_start_rows[s];
            for &sq in pos.piece_squares(side) {
                if pos.square(sq).kind != pawn_kind {
                    continue;
                }
                let (x, y) = pos.geom.xy(sq);
                if !is_passed(analysis, side, v.width, x, y) {
                    continue;
                }
                let advance = if side == Side::White {
                    y.saturating_sub(start)
                } else {
                    start.saturating_sub(y)
                };
                total += PASSED_WEIGHT * advance.min(PASSED_ADVANCE_CAP) as i32;
            }
        }
        totals[s] = total;
    }
    totals[0] - totals[1]
}

/// Evaluate `pos` from the side to move's point of view.
pub fn evaluate(pos: &Position, v: &Variant) -> i32 {
    let analysis = analyze(pos, v);
    let mobility_term = (analysis.mobility[0] - analysis.mobility[1])
        .clamp(-MOBILITY_CAP, MOBILITY_CAP)
        * MOBILITY_WEIGHT;
    let white_score = analysis.material
        + analysis.hand_material
        + mobility_term
        + pawn_structure_term(pos, v, &analysis)
        + king_safety_term(pos, v, &analysis);
    let from_side = if pos.turn == Side::White {
        white_score
    } else {
        -white_score
    };
    from_side + TEMPO
}
