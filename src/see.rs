//! Static exchange evaluation.
//!
//! The exchange is simulated on a reusable scratch board, cheapest attacker first, so any
//! piece any variant defines (hoppers included) works. Royal pieces never join an exchange, a
//! recapture by a pinned piece is skipped (leaving its pin line would expose its own royal),
//! and the simulation terminates on its own: every step removes one piece from the board.
//!
//! Only an enemy slider along one of the eight straight lines (rank, file and both diagonals)
//! can pin, which is every direction the built-in pieces slide along. A custom slider with an
//! exotic direction (a nightrider's `(1, 2)`) is not modelled, which only makes the exchange
//! score optimistic: SEE orders and prunes moves, it never decides whether a move is legal.
//! A hop's capture depends on its screen, so moving the screen can be safe or not, and hops
//! are deliberately not modelled as pinners either.

use crate::board::{insert_square, remove_square, Geometry, Move, Piece, Position, Sq};
use crate::movegen;
use crate::piece::{AtomKind, Cap, Side};
use crate::variant::Variant;

fn value(v: &Variant, piece: Piece) -> i32 {
    if piece.is_empty() {
        0
    } else {
        v.pieces[piece.side as usize][piece.kind as usize].value
    }
}

/// The eight lines a pin can run along (rank, file and both diagonals).
const LINE_DIRS: [(i8, i8); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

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

/// The first occupied square strictly beyond `(x, y)` along `(dx, dy)`, and how many steps it
/// is away.
fn first_piece(
    squares: &[Piece],
    geom: Geometry,
    x: u8,
    y: u8,
    dx: i8,
    dy: i8,
) -> Option<(Sq, i32)> {
    let mut steps = 1i32;
    loop {
        let (tx, ty) = (x as i32 + dx as i32 * steps, y as i32 + dy as i32 * steps);
        let sq = geom.sq_on(tx, ty)?;
        if !squares[sq as usize].is_empty() {
            return Some((sq, steps));
        }
        steps += 1;
    }
}

/// Is the piece on `sq` pinned to a royal of its own side, so that capturing away from the
/// pin line would expose that royal?
///
/// Walking both ways along each of the eight straight lines finds the pattern
/// `pinner - piece - royal`: the first piece toward the royal must be that royal, and the
/// first piece the other way must be an enemy slider whose ray reaches the royal through `sq`
/// within its range.
pub(crate) fn is_pinned(squares: &[Piece], geom: Geometry, v: &Variant, sq: Sq) -> bool {
    let side = squares[sq as usize].side as usize;
    let (x, y) = geom.xy(sq);
    LINE_DIRS.iter().any(|&(dx, dy)| {
        let Some((royal, toward)) = first_piece(squares, geom, x, y, dx, dy) else {
            return false;
        };
        let royal_piece = squares[royal as usize];
        if royal_piece.side as usize != side || !v.pieces[side][royal_piece.kind as usize].royal {
            return false;
        }
        let Some((pinner, away)) = first_piece(squares, geom, x, y, -dx, -dy) else {
            return false;
        };
        let pinner_piece = squares[pinner as usize];
        if pinner_piece.side as usize == side {
            return false;
        }
        let distance = away + toward;
        v.pieces[pinner_piece.side as usize][pinner_piece.kind as usize]
            .atoms
            .iter()
            .any(|atom| {
                atom.cap != Cap::Not
                    && atom.kind == AtomKind::Slide
                    && atom.dx == dx
                    && atom.dy == dy
                    && (atom.range == 0 || distance <= atom.range as i32)
            })
    })
}

/// The least valuable non-royal piece of `side` that can legally capture on `target`.
///
/// The side's piece list is board-ordered and only its own pieces are visited, replacing the
/// old scan of every square on the board. Strict `<` keeps the first (lowest-square) piece on
/// a value tie, exactly as the scan did.
fn least_attacker(
    scratch: &SeeScratch,
    geom: Geometry,
    v: &Variant,
    target: Sq,
    side: Side,
) -> Option<Sq> {
    let s = side.idx();
    let mut best: Option<(i32, Sq)> = None;
    for &sq in &scratch.pieces[s] {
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
        // A pinned piece can only move along its pin line (the squares between its pinner
        // and its royal are empty), so it cannot capture here.
        if is_pinned(&scratch.squares, geom, v, sq) {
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
) -> i32 {
    let Some(from) = least_attacker(scratch, geom, v, target, side) else {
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

    let reply = recapture_value(scratch, geom, v, target, side.flip());
    (captured_value - reply).max(0)
}

/// Static exchange value of `mv`, in centipawns, from the mover's point of view.
///
/// Returns 0 for quiet moves, drops and castling. En passant and promotions are handled on
/// the landing square, which is where any recapture would happen. The scratch board is a copy,
/// so the caller's position is never touched.
pub fn see(pos: &Position, v: &Variant, mv: Move) -> i32 {
    let mut scratch = SeeScratch::default();
    see_with_scratch(pos, v, mv, &mut scratch)
}

/// [`see`] using caller-owned scratch buffers, so a search can reuse one across moves.
pub(crate) fn see_with_scratch(
    pos: &Position,
    v: &Variant,
    mv: Move,
    scratch: &mut SeeScratch,
) -> i32 {
    if mv.is_drop() || mv.is_castle() {
        return 0;
    }
    let side = pos.turn;
    let victim_sq = if mv.is_en_passant() {
        match movegen::en_passant_victim(pos, mv) {
            Some(sq) => sq,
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
    gain - recapture_value(scratch, pos.geom, v, mv.to(), side.flip())
}
