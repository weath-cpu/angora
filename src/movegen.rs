//! Generic move generation and attack detection for any variant.

use crate::board::{Geometry, Move, Piece, Position, Sq, MOVE_EN_PASSANT};
use crate::piece::{Atom, AtomKind, Cap, Side};
use crate::rules::GameRules;
use crate::see;
use crate::variant::Variant;

/// Number of whole `(dx, dy)` steps from `a` to the atom direction `(ax, ay)`, or 0 if not aligned.
fn steps(dx: i32, dy: i32, ax: i32, ay: i32) -> i32 {
    if ax == 0 {
        if dx != 0 || ay == 0 || dy % ay != 0 {
            return 0;
        }
        let k = dy / ay;
        if k > 0 {
            k
        } else {
            0
        }
    } else if ay == 0 {
        if dy != 0 || dx % ax != 0 {
            return 0;
        }
        let k = dx / ax;
        if k > 0 {
            k
        } else {
            0
        }
    } else {
        if dx % ax != 0 || dy % ay != 0 {
            return 0;
        }
        let kx = dx / ax;
        let ky = dy / ay;
        if kx == ky && kx > 0 {
            kx
        } else {
            0
        }
    }
}

fn is_ep_square(pos: &Position, v: &Variant, piece: Piece, to: Sq) -> bool {
    v.en_passant && pos.ep == Some(to) && Some(piece.kind) == v.pawn_kinds[piece.side as usize]
}

fn push_normal(pos: &Position, rules: &dyn GameRules, from: Sq, to: Sq, out: &mut Vec<Move>) {
    let choices = rules.promotions(pos, from, to);
    if choices.is_empty() {
        out.push(Move::normal(from, to));
    } else {
        for kind in choices {
            out.push(Move::promotion(from, to, kind));
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Call `f(to, is_en_passant)` for every square `piece` reaches with one atom.
///
/// This is the single traversal shared by move generation, attack maps and the evaluator's
/// mobility term, so all three agree about screens, ranges and capture restrictions.
pub fn for_each_target<F: FnMut(Sq, bool)>(
    pos: &Position,
    v: &Variant,
    from: Sq,
    piece: Piece,
    atom: &Atom,
    f: F,
) {
    let (x, y) = pos.geom.xy(from);
    for_each_target_at(pos, v, x, y, piece, atom, f);
}

/// [`for_each_target`] with the origin coordinates already known, so a piece with
/// several atoms does not divide its square for each one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn for_each_target_at<F: FnMut(Sq, bool)>(
    pos: &Position,
    v: &Variant,
    x: u8,
    y: u8,
    piece: Piece,
    atom: &Atom,
    mut f: F,
) {
    let side = piece.side;
    let geo = pos.geom;
    let (x, y) = (x as i32, y as i32);

    match atom.kind {
        AtomKind::Leap => {
            let (tx, ty) = (x + atom.dx as i32, y + atom.dy as i32);
            let Some(to) = geo.sq_on(tx, ty) else { return };
            let target = pos.squares[to as usize];
            if !target.is_empty() && target.side == side {
                return;
            }
            let ep = target.is_empty() && is_ep_square(pos, v, piece, to) && atom.cap != Cap::Not;
            if target.is_empty() && !ep && atom.cap == Cap::Only {
                return;
            }
            if !target.is_empty() && atom.cap == Cap::Not {
                return;
            }
            f(to, ep);
        }
        AtomKind::Slide => {
            let (dx, dy) = (atom.dx as i32, atom.dy as i32);
            let mut k = 1i32;
            loop {
                if atom.range != 0 && k > atom.range as i32 {
                    break;
                }
                let (tx, ty) = (x + dx * k, y + dy * k);
                let Some(to) = geo.sq_on(tx, ty) else { break };
                let target = pos.squares[to as usize];
                if !target.is_empty() {
                    if target.side != side && atom.cap != Cap::Not {
                        f(to, false);
                    }
                    break;
                }
                if atom.cap != Cap::Only {
                    f(to, is_ep_square(pos, v, piece, to));
                }
                k += 1;
            }
        }
        AtomKind::Hop => {
            let (dx, dy) = (atom.dx as i32, atom.dy as i32);
            let mut screen: Option<i32> = None;
            let mut k = 1i32;
            while geo.on(x + dx * k, y + dy * k) {
                if atom.range != 0 && k > atom.range as i32 {
                    break;
                }
                let sq = geo.sq((x + dx * k) as u8, (y + dy * k) as u8);
                if !pos.squares[sq as usize].is_empty() {
                    screen = Some(k);
                    break;
                }
                k += 1;
            }
            let Some(screen) = screen else { return };
            let limit = if atom.range == 0 {
                i32::MAX
            } else {
                screen + atom.range as i32
            };
            let mut k2 = screen + 1;
            while k2 <= limit && geo.on(x + dx * k2, y + dy * k2) {
                let to = geo.sq((x + dx * k2) as u8, (y + dy * k2) as u8);
                let target = pos.squares[to as usize];
                if !target.is_empty() {
                    if target.side != side && atom.cap != Cap::Not {
                        f(to, false);
                    }
                    break;
                }
                if atom.cap != Cap::Only {
                    f(to, false);
                }
                k2 += 1;
            }
        }
    }
}

fn gen_atom(
    pos: &Position,
    rules: &dyn GameRules,
    v: &Variant,
    from: Sq,
    atom: &Atom,
    out: &mut Vec<Move>,
) {
    let piece = pos.square(from);
    let (x, y) = pos.geom.xy(from);
    for_each_target_at(pos, v, x, y, piece, atom, |to, is_ep| {
        if is_ep {
            out.push(Move::en_passant(from, to));
        } else {
            push_normal(pos, rules, from, to, out);
        }
    });
}

/// All pseudo-legal moves for the side to move (may leave the mover's royals attacked).
pub fn generate_pseudo(pos: &Position, rules: &dyn GameRules, out: &mut Vec<Move>) {
    let v = rules.variant();
    let side = pos.turn;
    let s_idx = side.idx();
    let geo = pos.geom;
    for &sq in pos.piece_squares(side) {
        let piece = pos.square(sq);
        let spec = &v.pieces[s_idx][piece.kind as usize];
        let (x, y) = geo.xy(sq);
        for atom in &spec.atoms {
            gen_atom(pos, rules, v, sq, atom, out);
        }
        if v.double_push && v.pawn_kinds[s_idx] == Some(piece.kind) {
            let dir: i32 = if side == Side::White { 1 } else { -1 };
            if y as i32 == v.pawn_start_rows[s_idx] as i32 {
                let (x, y) = (x as i32, y as i32);
                let (y1, y2) = (y + dir, y + 2 * dir);
                if geo.on(x, y1) && geo.on(x, y2) {
                    let mid = geo.sq(x as u8, y1 as u8);
                    let dst = geo.sq(x as u8, y2 as u8);
                    if pos.squares[mid as usize].is_empty() && pos.squares[dst as usize].is_empty()
                    {
                        out.push(Move::normal(sq, dst).with_data(1));
                    }
                }
            }
        }
    }

    rules.extra_moves(pos, out);

    if v.drops {
        // A held piece can be placed on any empty square the rules allow. Drops are quiet
        // moves; the normal legality filter then rejects a drop that does not answer a check.
        let hand = pos.hand(side);
        for kind in 1..32u8 {
            if hand[kind as usize] == 0 {
                continue;
            }
            for sq in 0..geo.size() {
                let to = sq as Sq;
                if pos.squares[sq].is_empty() && rules.drop_allowed(pos, kind, to) {
                    out.push(Move::drop(kind, to));
                }
            }
        }
    }

    for (idx, spec) in v.castlings.iter().enumerate() {
        if spec.side != side {
            continue;
        }
        if pos.castling[s_idx] & (1u64 << idx) == 0 {
            continue;
        }
        let king = pos.square(spec.king_from);
        if king.is_empty() || king.side != s_idx as u8 || !v.pieces[s_idx][king.kind as usize].royal
        {
            continue;
        }
        let rook = pos.square(spec.rook_from);
        if rook.is_empty() || rook.side != s_idx as u8 {
            continue;
        }
        if spec.clean.iter().any(|&s| !pos.square(s).is_empty()) {
            continue;
        }
        if rules.checks_apply()
            && spec
                .safe
                .iter()
                .any(|&s| is_attacked(pos, s, side.flip(), v))
        {
            continue;
        }
        out.push(Move::castle(spec.king_from, spec.king_to, idx as u8));
    }
}

/// Does a piece on `from` attack `target` with this atom, on any board slice?
pub(crate) fn atom_attacks(
    squares: &[Piece],
    geo: Geometry,
    from: Sq,
    atom: &Atom,
    target: Sq,
) -> bool {
    let (fx, fy) = geo.xy(from);
    let (tx, ty) = geo.xy(target);
    let dx = tx as i32 - fx as i32;
    let dy = ty as i32 - fy as i32;
    match atom.kind {
        AtomKind::Leap => dx == atom.dx as i32 && dy == atom.dy as i32,
        AtomKind::Slide => {
            let k = steps(dx, dy, atom.dx as i32, atom.dy as i32);
            if k <= 0 {
                return false;
            }
            if atom.range != 0 && k > atom.range as i32 {
                return false;
            }
            for s in 1..k {
                let sq = geo.sq(
                    (fx as i32 + atom.dx as i32 * s) as u8,
                    (fy as i32 + atom.dy as i32 * s) as u8,
                );
                if !squares[sq as usize].is_empty() {
                    return false;
                }
            }
            true
        }
        AtomKind::Hop => {
            let k = steps(dx, dy, atom.dx as i32, atom.dy as i32);
            if k <= 1 {
                return false;
            }
            let mut screen = 0;
            let mut occupied = 0;
            for s in 1..k {
                let sq = geo.sq(
                    (fx as i32 + atom.dx as i32 * s) as u8,
                    (fy as i32 + atom.dy as i32 * s) as u8,
                );
                if !squares[sq as usize].is_empty() {
                    occupied += 1;
                    if screen == 0 {
                        screen = s;
                    }
                }
            }
            if occupied != 1 {
                return false;
            }
            if atom.range != 0 && k - screen > atom.range as i32 {
                return false;
            }
            true
        }
    }
}

/// Is `sq` attacked by any piece of `by`?
pub fn is_attacked(pos: &Position, sq: Sq, by: Side, v: &Variant) -> bool {
    let b = by.idx();
    for &from in pos.piece_squares(by) {
        if from == sq {
            continue;
        }
        let piece = pos.square(from);
        let spec = &v.pieces[b][piece.kind as usize];
        for atom in &spec.atoms {
            if atom.cap == Cap::Not {
                continue;
            }
            if atom_attacks(&pos.squares, pos.geom, from, atom, sq) {
                return true;
            }
        }
    }
    false
}

/// Are any of `side`'s royal pieces attacked?
pub fn in_check(pos: &Position, side: Side, v: &Variant) -> bool {
    pos.royal_squares(side)
        .iter()
        .any(|&sq| is_attacked(pos, sq, side.flip(), v))
}

/// Play `mv`, report whether the mover's royals are still safe, then undo it. This is the
/// one legality test every filter needs, so the make / test / unmake triple lives here once.
fn leaves_mover_safe(pos: &mut Position, v: &Variant, mover: Side, mv: Move) -> bool {
    pos.make(mv, v);
    let safe = !in_check(pos, mover, v);
    pos.unmake(mv, v);
    safe
}

/// Does `see::is_pinned` cover every piece that could pin in this variant? It models straight
/// sliders only. A hopper, or a slider in an exotic direction, can also expose a royal when
/// the piece it screened moves, so the quiet-move fast path must fall back to make/unmake.
fn pin_model_is_exact(v: &Variant) -> bool {
    !v.pieces.iter().flatten().any(|spec| {
        spec.atoms.iter().any(|atom| {
            atom.cap != Cap::Not
                && (atom.kind == AtomKind::Hop
                    || (atom.kind == AtomKind::Slide
                        && !matches!(
                            (atom.dx, atom.dy),
                            (1, 0)
                                | (-1, 0)
                                | (0, 1)
                                | (0, -1)
                                | (1, 1)
                                | (1, -1)
                                | (-1, 1)
                                | (-1, -1)
                        )))
        })
    })
}

/// Is a non-tactical move legal? A quiet move by a non-royal, unpinned piece cannot expose
/// its own royal, so it needs no make/unmake; a royal move, a pinned piece, or a variant
/// whose pinners the pin model does not cover falls back to the full test.
fn quiet_move_is_legal(
    pos: &mut Position,
    rules: &dyn GameRules,
    mv: Move,
    exact_pins: bool,
) -> bool {
    if !rules.move_allowed(pos, mv) {
        return false;
    }
    let v = rules.variant();
    if !rules.checks_apply() || mv.is_state_change() {
        return true;
    }
    if mv.is_drop() {
        // A drop cannot expose a royal, but it can be illegal while in check unless it
        // blocks; only the real make/unmake test knows.
        return leaves_mover_safe(pos, v, pos.turn, mv);
    }
    let from = mv.from();
    if pos.royal_squares(pos.turn).contains(&from) {
        return leaves_mover_safe(pos, v, pos.turn, mv);
    }
    if exact_pins && !see::is_pinned(&pos.squares, pos.geom, v, from) {
        return true;
    }
    leaves_mover_safe(pos, v, pos.turn, mv)
}

/// Keep only the legal moves in `out`, compacted in place (no second buffer).
///
/// With `tactics_only`, a move is screened as a tactic *before* the make/unmake test, so a
/// quiet move is not played merely to be discarded. The return value still reports whether
/// *any* legal move exists: when there is no legal tactic, quiet moves are tested until one
/// is legal, which lets quiescence tell a stalemate leaf from a position that merely has
/// nothing tactical to search. `out` is left holding exactly the legal tactics.
fn retain_legal(
    pos: &mut Position,
    rules: &dyn GameRules,
    out: &mut Vec<Move>,
    tactics_only: bool,
) -> bool {
    let v = rules.variant();
    let mover = pos.turn;
    let checks_apply = rules.checks_apply();
    let pseudo_len = out.len();
    let mut write = 0;
    for read in 0..pseudo_len {
        let mv = out[read];
        if tactics_only && !is_tactical(pos, mv) {
            continue;
        }
        if rules.move_allowed(pos, mv) && (!checks_apply || leaves_mover_safe(pos, v, mover, mv)) {
            out[write] = mv;
            write += 1;
        }
    }
    if !tactics_only || write > 0 {
        out.truncate(write);
        return write > 0;
    }
    // No legal tactic, and `write == 0` means no slot was overwritten: `out` still holds the
    // full pseudo-legal list. Test its quiet moves (castling and state changes included)
    // until one is legal. No legal move at all is a stalemate, which the caller can score
    // as a draw instead of stand-patting.
    let exact_pins = pin_model_is_exact(v);
    for read in 0..pseudo_len {
        let mv = out[read];
        if is_tactical(pos, mv) {
            continue;
        }
        if quiet_move_is_legal(pos, rules, mv, exact_pins) {
            out.clear();
            return true;
        }
    }
    out.clear();
    false
}

/// Generate fully legal moves for the side to move, clearing `out` first.
pub fn generate_legal_into(pos: &mut Position, rules: &dyn GameRules, out: &mut Vec<Move>) {
    out.clear();
    generate_pseudo(pos, rules, out);
    retain_legal(pos, rules, out, false);
}

/// Generate only legal captures and promotions, clearing `out` first. Returns whether the
/// side has any legal move at all, so quiescence can detect a stalemate leaf.
pub fn generate_legal_tactical_into(
    pos: &mut Position,
    rules: &dyn GameRules,
    out: &mut Vec<Move>,
) -> bool {
    out.clear();
    generate_pseudo(pos, rules, out);
    retain_legal(pos, rules, out, true)
}

/// Does the side to move have at least one legal move? Stops at the first one found.
///
/// The search asks only after a null-move search fails high: a pass can report a cutoff
/// at a node with no legal moves (a stalemate), where the rule says draw. The rule layer
/// also uses this to distinguish checkmate and stalemate. Generating stops early, so the
/// test normally costs one make/unmake.
pub fn has_legal_move(pos: &mut Position, rules: &dyn GameRules) -> bool {
    let v = rules.variant();
    let mover = pos.turn;
    let checks_apply = rules.checks_apply();
    let mut pseudo = Vec::with_capacity(64);
    generate_pseudo(pos, rules, &mut pseudo);
    pseudo.into_iter().any(|mv| {
        rules.move_allowed(pos, mv) && (!checks_apply || leaves_mover_safe(pos, v, mover, mv))
    })
}

/// Is this move a capture or a promotion (a tactical move for quiescence)?
pub fn is_tactical(pos: &Position, mv: Move) -> bool {
    !mv.is_state_change()
        && (mv.is_en_passant() || mv.is_promotion() || !pos.square(mv.to()).is_empty())
}

/// Square of the pawn captured by an en passant move.
pub fn en_passant_victim(pos: &Position, mv: Move) -> Option<Sq> {
    if mv.kind() != MOVE_EN_PASSANT {
        return None;
    }
    let side = pos.turn;
    let dir: i32 = if side == Side::White { 1 } else { -1 };
    let (tx, ty) = pos.geom.xy(mv.to());
    pos.geom.sq_on(tx as i32, ty as i32 - dir)
}
