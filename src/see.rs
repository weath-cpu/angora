//! Static exchange evaluation.
//!
//! The exchange is simulated on a reusable scratch board, cheapest attacker first, so any
//! piece any variant defines (hoppers included) works. Royal pieces never join an exchange and
//! the simulation terminates on its own: every step removes one piece from the board.
//!
//! A recapture is only considered when it would leave its own royals safe. That legality test
//! runs on the scratch board through the same attack traversal move generation uses, so a pin
//! by a slider in any direction, by a hopper, or by a screen that is uncovered when a piece
//! moves is handled without a second pin detector. Pinned pieces are not blanket-excluded: a
//! capture that stays on the pin line is still legal.

use crate::board::{insert_square, remove_square, Geometry, Move, Piece, Position, Sq};
use crate::movegen;
use crate::piece::{Cap, Side};
use crate::variant::Variant;

fn value(v: &Variant, piece: Piece) -> i32 {
    if piece.is_empty() {
        0
    } else {
        v.pieces[piece.side as usize][piece.kind as usize].value
    }
}

/// Reusable buffers for one static exchange evaluation.
///
/// The square array is copied from the position for every call (rays need the whole board),
/// but its allocation and the two board-ordered piece lists are reused. The lists hold the
/// same squares, in the same order, that a full-board scan of the side would visit, so the
/// least attacker and its tie-breaking are identical to the old scan.
#[derive(Default)]
pub(crate) struct SeeScratch {
    squares: Vec<Piece>,
    pieces: [Vec<Sq>; 2],
}

impl SeeScratch {
    fn prepare(&mut self, pos: &Position) {
        self.squares.clear();
        self.squares.extend_from_slice(&pos.squares);
        for side in [Side::White, Side::Black] {
            let list = &mut self.pieces[side.idx()];
            list.clear();
            list.extend_from_slice(pos.piece_squares(side));
        }
    }
}

/// Remove the piece on `sq` from the scratch board and its side's list.
fn take(scratch: &mut SeeScratch, sq: Sq) -> Piece {
    let piece = scratch.squares[sq as usize];
    if piece.is_empty() {
        return piece;
    }
    scratch.squares[sq as usize] = Piece::EMPTY;
    let removed = remove_square(&mut scratch.pieces[piece.side as usize], sq);
    debug_assert!(removed, "square {sq} missing from the SEE piece list");
    piece
}

/// Put `piece` on the empty square `sq` and insert it into its side's list.
fn put(scratch: &mut SeeScratch, sq: Sq, piece: Piece) {
    debug_assert!(scratch.squares[sq as usize].is_empty());
    scratch.squares[sq as usize] = piece;
    insert_square(&mut scratch.pieces[piece.side as usize], sq);
}

/// Does a capture from `from` to `target` leave `side`'s royals safe? The scratch board is
/// mutated for the capture and restored in place, so the test allocates nothing. It is the
/// scratch-board counterpart of `movegen`'s make / test / unmake legality rule.
fn capture_is_legal(
    scratch: &mut SeeScratch,
    geom: Geometry,
    v: &Variant,
    from: Sq,
    target: Sq,
    side: Side,
) -> bool {
    let attacker = take(scratch, from);
    let victim = take(scratch, target);
    put(scratch, target, attacker);
    let safe = !movegen::royal_attacked_on(&scratch.squares, geom, v, &scratch.pieces, side);
    let landed = take(scratch, target);
    debug_assert_eq!(landed, attacker);
    put(scratch, from, attacker);
    if !victim.is_empty() {
        put(scratch, target, victim);
    }
    safe
}

/// The least valuable non-royal piece of `side` that can legally capture on `target`.
///
/// The side's piece list is board-ordered and only its own pieces are visited, replacing the
/// old scan of every square on the board. Strict `<` keeps the first (lowest-square) piece on
/// a value tie, exactly as the scan did. A capturing piece must still leave its royals safe;
/// that is the only pin/legality rule, taken from the shared attack traversal.
fn least_attacker(
    scratch: &mut SeeScratch,
    geom: Geometry,
    v: &Variant,
    target: Sq,
    side: Side,
    checks_apply: bool,
) -> Option<Sq> {
    let s = side.idx();
    let mut best: Option<(i32, Sq)> = None;
    // The candidate test restores the scratch board exactly, so these indices stay valid.
    for i in 0..scratch.pieces[s].len() {
        let sq = scratch.pieces[s][i];
        if sq == target {
            continue;
        }
        let piece = scratch.squares[sq as usize];
        if piece.is_empty() || piece.side != s as u8 {
            continue;
        }
        let spec = &v.pieces[s][piece.kind as usize];
        if spec.royal {
            continue;
        }
        let attacks = spec.atoms.iter().any(|atom| {
            atom.cap != Cap::Not && movegen::atom_attacks(&scratch.squares, geom, sq, atom, target)
        });
        if !attacks {
            continue;
        }
        if checks_apply && !capture_is_legal(scratch, geom, v, sq, target, side) {
            continue;
        }
        if best.is_none_or(|(best_value, _)| spec.value < best_value) {
            best = Some((spec.value, sq));
        }
    }
    best.map(|(_, sq)| sq)
}

/// Best net material `side` can gain (or 0 by declining) by capturing on `target`.
///
/// No depth cap is needed: every recapture removes two pieces from the scratch board, so the
/// recursion ends on its own.
fn recapture_value(
    scratch: &mut SeeScratch,
    geom: Geometry,
    v: &Variant,
    target: Sq,
    side: Side,
    checks_apply: bool,
) -> i32 {
    let Some(from) = least_attacker(scratch, geom, v, target, side, checks_apply) else {
        return 0;
    };
    let captured = scratch.squares[target as usize];
    if captured.is_empty() || v.pieces[captured.side as usize][captured.kind as usize].royal {
        return 0;
    }
    let captured_value = value(v, captured);
    let attacker = take(scratch, from);
    let _captured_again = take(scratch, target);
    debug_assert_eq!(_captured_again, captured);
    put(scratch, target, attacker);

    let reply = recapture_value(scratch, geom, v, target, side.flip(), checks_apply);
    (captured_value - reply).max(0)
}

/// Static exchange value of `mv`, in centipawns, from the mover's point of view.
///
/// Returns 0 for quiet moves, drops and castling. En passant and promotions are handled on
/// the landing square, which is where any recapture would happen. The scratch board is a copy,
/// so the caller's position is never touched.
pub fn see(pos: &Position, v: &Variant, mv: Move) -> i32 {
    see_with_rules(pos, v, mv, true)
}

/// [`see`] with the rule layer's `checks_apply`: a variant where check is not a rule never
/// treats a pinned piece as unable to recapture, so a capture must not look losing because of
/// a pin that could not occur there.
pub fn see_with_rules(pos: &Position, v: &Variant, mv: Move, checks_apply: bool) -> i32 {
    let mut scratch = SeeScratch::default();
    see_with_scratch(pos, v, mv, &mut scratch, checks_apply)
}

/// [`see`] using caller-owned scratch buffers, so a search can reuse one across moves.
/// `checks_apply` is the rule layer's answer: variants without check rule never treat a
/// pinned piece as unable to move.
pub(crate) fn see_with_scratch(
    pos: &Position,
    v: &Variant,
    mv: Move,
    scratch: &mut SeeScratch,
    checks_apply: bool,
) -> i32 {
    if mv.is_drop() || mv.is_castle() {
        return 0;
    }
    let side = pos.turn;
    // The victim comes from the position's one en-passant rule, so a Berolina diagonal
    // double step is valued for the pawn it really took.
    let victim_sq = if mv.is_en_passant() {
        match pos.ep_capture(v, side) {
            Some((_, victim)) => victim,
            None => return 0,
        }
    } else {
        mv.to()
    };
    let victim = pos.square(victim_sq);
    let attacker = pos.square(mv.from());
    if victim.is_empty() || attacker.is_empty() {
        return 0;
    }

    scratch.prepare(pos);
    let victim = take(scratch, victim_sq);
    // A state change may name the same square twice; then the piece only moves off and back.
    let attacker = if mv.from() == victim_sq {
        victim
    } else {
        take(scratch, mv.from())
    };
    let landed = if mv.is_promotion() {
        Piece::new(side, mv.promo())
    } else {
        attacker
    };
    put(scratch, mv.to(), landed);

    // What the initial capture wins, including the promotion's value change.
    let gain = if mv.is_promotion() {
        value(v, victim) + value(v, landed) - value(v, attacker)
    } else {
        value(v, victim)
    };
    gain - recapture_value(scratch, pos.geom, v, mv.to(), side.flip(), checks_apply)
}
