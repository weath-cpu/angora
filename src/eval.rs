//! Static evaluation: material, piece squares, mobility, pawn structure and simple king
//! safety.
//!
//! Everything is variant-blind: mobility walks the same atom traversal as move generation, and
//! the king safety term only needs to know which pieces are royal and where a side's pawns
//! start, both of which are variant data.
//!
//! The weights are variant data too. [`EvalWeights`] carries every tunable term, a
//! [`crate::variant::Variant`] holds one, and a variant file can retune it through its `[eval]`
//! section. [`EvalWeights::default`] is the shipped evaluation, so a variant that says nothing
//! scores exactly as before. [`PlayWeights`] is the companion set for the *choice* of move:
//! its `[play]` section bonuses are added to root moves by the search, so they change what the
//! engine plays without changing what it thinks a position is worth. They cover the opening
//! (`develop`), an attacking style (`check`) and a willingness to give material (`sacrifice`),
//! beside the material and pawn-move knobs.

use crate::board::{Move, Position, MAX_SQ};
use crate::movegen;
use crate::piece::Side;
use crate::rules::GameRules;
use crate::variant::Variant;

/// The weight schema is written once, here, and everything else is generated from it: the
/// fields, `Default`, the key/range table that both the variant file and UCI validate against,
/// and the `get`/`set` accessors. A key cannot be spelled in one place and missing from
/// another: `KEYS`, `get` and `set` all grow from the same list.
macro_rules! weight_schema {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            section: $section:literal;
            $(
                $(#[$field_meta:meta])*
                $field:ident: $default:expr, $low:expr, $high:expr;
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name {
            $(
                $(#[$field_meta])*
                pub $field: i32,
            )*
        }

        impl Default for $name {
            fn default() -> $name {
                $name {
                    $( $field: $default, )*
                }
            }
        }

        impl $name {
            /// Every weight a variant file may set, with its accepted range, in field order.
            /// Anything not listed here is rejected, so a typo fails at load time instead of
            /// being silently ignored.
            pub const KEYS: &'static [(&'static str, i32, i32)] = &[
                $( (stringify!($field), $low, $high), )*
            ];

            /// One weight by its variant-file name, or `None` for a name that is not a weight.
            /// [`set`](Self::set) rejects exactly the names this returns `None` for, so `get`
            /// and `set` agree about what exists.
            pub fn get(&self, key: &str) -> Option<i32> {
                match key {
                    $( stringify!($field) => Some(self.$field), )*
                    _ => None,
                }
            }

            /// Set one weight by its variant-file name, rejecting unknown names and
            /// out-of-range values. This is the only way a variant file or a GUI changes the
            /// weights. One `match` finds the field together with the range it must obey, so
            /// the storage, the range and the key table cannot disagree.
            pub fn set(&mut self, key: &str, value: i64) -> Result<(), String> {
                let (field, low, high) = match key {
                    $( stringify!($field) => (&mut self.$field, $low, $high), )*
                    _ => {
                        let names: Vec<&str> =
                            Self::KEYS.iter().map(|(name, _, _)| *name).collect();
                        return Err(format!(
                            "unknown {} weight {key:?} (known: {})",
                            $section,
                            names.join(", ")
                        ));
                    }
                };
                if value < low as i64 || value > high as i64 {
                    return Err(format!(
                        "{} {key} must be between {low} and {high}, got {value}",
                        $section
                    ));
                }
                *field = value as i32;
                Ok(())
            }
        }
    };
}

weight_schema! {
    /// Every tunable term of the static evaluation. Weights are plain centipawn multipliers; the
    /// caps and the phase threshold are here too, because they decide how much a term can matter.
    ///
    /// A variant file may override any of them by name in its `[eval]` section; unknown names
    /// and out-of-range values are errors, never silent defaults.
    pub struct EvalWeights {
        section: "[eval]";

        /// Bonus for having the move.
        tempo: 10, -1_000, 1_000;
        /// Centipawns per extra reachable move (capped, so huge boards cannot dominate).
        mobility: 2, 0, 100;
        /// The mobility difference is clamped to ±this before it is weighted.
        mobility_cap: 40, 0, 1_000;
        /// Centipawns per enemy attack into the 3x3 area around a royal piece.
        king_danger: 4, 0, 100;
        /// Centipawns per own pawn directly in front of a royal piece.
        shield: 5, 0, 100;
        /// Centipawns off per extra pawn stacked on a file (doubled pawns).
        doubled: 10, 0, 100;
        /// Centipawns off per pawn with no friendly pawn on an adjacent file (isolated pawns).
        isolated: 12, 0, 100;
        /// Centipawns on per rank a passed pawn has advanced from its start row.
        passed: 10, 0, 100;
        /// The passed-pawn advance stops counting after this many ranks, so a tall board cannot
        /// dominate the score.
        passed_cap: 6, 0, 32;
        /// Non-pawn material at which king pressure is at full strength; below it the pressure
        /// term fades to a quarter.
        phase_material: 6_000, 500, 100_000;
    }
}

weight_schema! {
    /// Play weights: centipawn bonuses for the *kind* of move the engine is about to make.
    ///
    /// These are not part of the static score — a position is worth what it is worth — the
    /// search adds them to the value of a root move, so a configured weight makes the engine
    /// choose that kind of move more often (or, with a negative value, less often). Every
    /// field defaults to zero, which leaves the shipped choice untouched, and a variant file
    /// sets them in its `[play]` section. Each knob is capped at ±500, so the sum of all of
    /// them stays far under the mate window and no bonus can turn a score into a mate.
    pub struct PlayWeights {
        section: "[play]";

        /// Bonus for making a capture.
        capture: 0, -500, 500;
        /// Bonus for promoting.
        promotion: 0, -500, 500;
        /// Bonus for castling.
        castle: 0, -500, 500;
        /// Bonus for advancing a pawn.
        pawn_push: 0, -500, 500;
        /// Bonus for developing: a non-pawn, non-royal piece leaving its own back rank (rank
        /// one for White, the last rank for Black). The opening knob: a high value brings the
        /// pieces out before the pawns.
        develop: 0, -500, 500;
        /// Bonus for a move that gives check. An attacking style knob; in a variant where
        /// check is not a rule it is neutral.
        check: 0, -500, 500;
        /// Bonus for a capture whose static exchange value is negative: giving material for
        /// activity. This is the sacrifice knob.
        sacrifice: 0, -500, 500;
        /// Bonus for a capture whose static exchange value is non-negative: an even or winning
        /// trade. Positive seeks exchanges, negative avoids them; `sacrifice` keeps the
        /// separate negative-SEE meaning, so the two never pay the same capture.
        trade: 0, -500, 500;
    }
}

/// The bonus a variant's play weights give `mv` in `pos`: a centipawn preference for the kind
/// of move. A move can match more than one feature (a pawn capture earns `capture` and
/// `pawn_push`); a promotion earns `promotion` rather than `pawn_push`, and a drop or a state
/// change earns only the castle and promotion terms, so the knobs stay independent.
///
/// `pos` must be the position *before* the move and is left exactly as it was found: it is
/// only read, except that a `check` weight is tested by making and unmaking the move. All-zero
/// weights return zero without touching the position, so the shipped play costs nothing.
pub fn play_bonus(pos: &mut Position, rules: &dyn GameRules, mv: Move) -> i32 {
    let v = rules.variant();
    let play = v.play;
    let per_piece = &v.play_piece_bonus;
    if play == PlayWeights::default() && per_piece[0].is_empty() && per_piece[1].is_empty() {
        return 0;
    }
    let side = pos.turn;
    let mut bonus = 0;
    if mv.is_castle() {
        bonus += play.castle;
    }
    if mv.is_promotion() {
        bonus += play.promotion;
    }
    if mv.is_drop() || mv.is_state_change() {
        return bonus;
    }
    let moved = pos.square(mv.from());
    let is_pawn = v.pawn_kinds[side.idx()] == Some(moved.kind);
    if let Some(&value) = per_piece[side.idx()].get(moved.kind as usize) {
        bonus += value;
    }
    // A castle's destination can hold its own rook (Chess960), which is not a capture.
    let capture = !mv.is_castle() && (mv.is_en_passant() || !pos.square(mv.to()).is_empty());
    if capture {
        bonus += play.capture;
        if play.sacrifice != 0 || play.trade != 0 {
            let see = crate::see::see_with_rules(pos, v, mv, rules.checks_apply());
            if see < 0 {
                bonus += play.sacrifice;
            } else {
                bonus += play.trade;
            }
        }
    }
    if is_pawn && !mv.is_promotion() {
        bonus += play.pawn_push;
    }
    // Developing means leaving the mover's own back rank with a piece that is neither a pawn
    // nor royal; a capture there is a raid, not development, and is left to `capture`.
    let back_rank = if side == Side::White {
        0
    } else {
        pos.geom.h - 1
    };
    let developing = !capture
        && !mv.is_promotion()
        && !moved.is_empty()
        && moved.side == side as u8
        && !is_pawn
        && !v.piece(moved.side(), moved.kind).royal
        && pos.geom.xy(mv.from()).1 == back_rank;
    if developing {
        bonus += play.develop;
    }
    if play.check != 0 && rules.checks_apply() {
        // The move is made only to ask whether the enemy royal is attacked; unmake restores
        // the position, so the root loop sees exactly what it had.
        pos.make(mv, v);
        let gives_check = movegen::in_check(pos, side.flip(), v);
        pos.unmake(mv, v);
        if gives_check {
            bonus += play.check;
        }
    }
    bonus
}

/// Sentinel for `pawn_min_y`: no pawn of that side on the file, so it never blocks a
/// passed pawn.
const NO_PAWN: u8 = u8::MAX;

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
        // A side with no piece deltas skips the table for every piece, so the shipped
        // variants pay only this one check.
        let has_delta = !v.eval_piece_delta[s].is_empty();
        for &sq in pos.piece_squares(side) {
            let piece = pos.square(sq);
            let spec = &v.pieces[s][piece.kind as usize];
            let delta = if has_delta {
                v.eval_piece_delta[s]
                    .get(piece.kind as usize)
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            analysis.material +=
                sign * (spec.value + v.pst[s][piece.kind as usize][sq as usize] + delta);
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
    let weights = v.weights;
    // Pressure runs at full strength in the middlegame and fades to a quarter in the endgame,
    // where activity matters more than shelter. `phase` is per-mille.
    let step = (weights.phase_material / 1000).max(1);
    let phase = (analysis.non_pawn_material / step).clamp(250, 1000);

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
            let pressure = danger * weights.king_danger * phase / 1000;
            totals[s] += shield * weights.shield - pressure;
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
    let weights = v.weights;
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
            total -= weights.doubled * (count as i32 - 1);
            // With no friendly pawn on either adjacent file, every pawn here is isolated.
            let left = x > 0 && analysis.pawns_per_file[s][x - 1] > 0;
            let right = x + 1 < width && analysis.pawns_per_file[s][x + 1] > 0;
            if !left && !right {
                total -= weights.isolated * count as i32;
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
                total += weights.passed * (advance as i32).min(weights.passed_cap);
            }
        }
        totals[s] = total;
    }
    totals[0] - totals[1]
}

/// Evaluate `pos` from the side to move's point of view, using the variant's weights.
pub fn evaluate(pos: &Position, v: &Variant) -> i32 {
    let analysis = analyze(pos, v);
    let weights = v.weights;
    let mobility_term = (analysis.mobility[0] - analysis.mobility[1])
        .clamp(-weights.mobility_cap, weights.mobility_cap)
        * weights.mobility;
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
    from_side + weights.tempo
}
