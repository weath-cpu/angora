//! Generic move generation and attack detection for any variant.

use crate::board::{Geometry, Move, Piece, Position, Sq};
use crate::piece::{Atom, AtomKind, Cap, Side};
use crate::rules::GameRules;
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

/// The square the position's en-passant rule offers `piece`'s side, if this piece is a pawn.
///
/// `Position::ep_capture` is the one rule: it returns the target only when the capture is
/// real, so a mark that no pawn can use is not a target for move generation, attack maps or
/// the evaluator's mobility. The piece test keeps a slider's leap or slide onto the marked
/// square a normal move, which is what it would be.
fn ep_target(pos: &Position, v: &Variant, side: Side, kind: u8) -> Option<Sq> {
    match v.pawn_kinds[side.idx()] {
        Some(pawn) if pawn == kind => pos.ep_capture(v, side),
        _ => None,
    }
    .map(|(target, _)| target)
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
    let ep_square = ep_target(pos, v, piece.side(), piece.kind);

    match atom.kind {
        AtomKind::Leap => {
            let (tx, ty) = (x + atom.dx as i32, y + atom.dy as i32);
            let Some(to) = geo.sq_on(tx, ty) else { return };
            let target = pos.squares[to as usize];
            if !target.is_empty() && target.side == side {
                return;
            }
            let ep = target.is_empty() && atom.cap != Cap::Not && ep_square == Some(to);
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
                    f(to, ep_square == Some(to));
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
        // The double step is the pawn's own quiet step taken twice, so it is straight ahead
        // for an orthodox pawn and diagonal for a Berolina one, from any rank the variant
        // allows.
        if v.double_push
            && v.pawn_kinds[s_idx] == Some(piece.kind)
            && v.double_push_rows[s_idx] & (1u16 << y) != 0
        {
            for atom in &spec.atoms {
                if atom.kind != AtomKind::Leap || atom.cap != Cap::Not || atom.dy.abs() != 1 {
                    continue;
                }
                let (mx, my) = (x as i32 + atom.dx as i32, y as i32 + atom.dy as i32);
                let (tx, ty) = (x as i32 + 2 * atom.dx as i32, y as i32 + 2 * atom.dy as i32);
                let (Some(mid), Some(dst)) = (geo.sq_on(mx, my), geo.sq_on(tx, ty)) else {
                    continue;
                };
                if pos.squares[mid as usize].is_empty() && pos.squares[dst as usize].is_empty() {
                    out.push(Move::normal(sq, dst).with_data(1));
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

/// Is `sq` attacked by any piece whose square is listed in `from_squares`? This is the one
/// attack traversal; `is_attacked` and SEE's scratch-board legality test both call it.
pub(crate) fn is_attacked_on(
    squares: &[Piece],
    geom: Geometry,
    v: &Variant,
    from_squares: &[Sq],
    sq: Sq,
) -> bool {
    is_attacked_on_opt(squares, geom, v, from_squares, sq, false)
}

/// As [`is_attacked_on`], but `skip_royal` leaves out attackers that are royal. A variant whose
/// king can never capture (atomic chess) uses that for check detection, so two touching kings
/// are not in check.
pub(crate) fn is_attacked_on_opt(
    squares: &[Piece],
    geom: Geometry,
    v: &Variant,
    from_squares: &[Sq],
    sq: Sq,
    skip_royal: bool,
) -> bool {
    for &from in from_squares {
        if from == sq {
            continue;
        }
        let piece = squares[from as usize];
        if piece.is_empty() {
            continue;
        }
        let spec = &v.pieces[piece.side as usize][piece.kind as usize];
        if skip_royal && spec.royal {
            continue;
        }
        for atom in &spec.atoms {
            if atom.cap == Cap::Not {
                continue;
            }
            if atom_attacks(squares, geom, from, atom, sq) {
                return true;
            }
        }
    }
    false
}

/// Is `sq` attacked by any piece of `by`?
pub fn is_attacked(pos: &Position, sq: Sq, by: Side, v: &Variant) -> bool {
    is_attacked_on(&pos.squares, pos.geom, v, pos.piece_squares(by), sq)
}

/// Are any of `side`'s royal pieces attacked on a scratch-board layout? SEE uses this to test
/// a candidate recapture against the same attack rules as legal move generation.
pub(crate) fn royal_attacked_on(
    squares: &[Piece],
    geom: Geometry,
    v: &Variant,
    pieces: &[Vec<Sq>; 2],
    side: Side,
) -> bool {
    let s = side.idx();
    for &sq in &pieces[s] {
        let piece = squares[sq as usize];
        if piece.is_empty() || piece.side as usize != s {
            continue;
        }
        if v.pieces[s][piece.kind as usize].royal
            && is_attacked_on(squares, geom, v, &pieces[s ^ 1], sq)
        {
            return true;
        }
    }
    false
}

/// Are any of `side`'s royal pieces attacked?
pub fn in_check(pos: &Position, side: Side, v: &Variant) -> bool {
    let by = side.flip();
    pos.royal_squares(side).iter().any(|&sq| {
        is_attacked_on_opt(
            &pos.squares,
            pos.geom,
            v,
            pos.piece_squares(by),
            sq,
            // A king that can never capture is not an attacker, so in atomic chess the two
            // kings may touch without either being in check.
            v.kings_may_touch,
        )
    })
}

/// Play `mv`, report whether the mover's royals are still safe, then undo it. This is the
/// one legality test every filter needs, so the make / test / unmake triple lives here once.
fn leaves_mover_safe(pos: &mut Position, v: &Variant, mover: Side, mv: Move) -> bool {
    pos.make(mv, v);
    // Destroying the opponent's last royal wins on the spot (atomic chess explodes kings), so
    // such a move is legal even while the mover's own king is attacked — the checking piece
    // cannot answer a lost king. Another royal loss is just the ordinary capture outcome.
    let enemy_has_royal = v.pieces[mover.flip().idx()].iter().any(|p| p.royal);
    let safe = (enemy_has_royal && !pos.has_royal(mover.flip())) || !in_check(pos, mover, v);
    pos.unmake(mv, v);
    safe
}

/// Is a non-tactical move legal? This runs only when no legal tactic exists (a possible
/// stalemate leaf), so it uses the shared make / test / unmake rule instead of a second
/// pin model.
fn quiet_move_is_legal(pos: &mut Position, rules: &dyn GameRules, mv: Move) -> bool {
    if !rules.move_allowed(pos, mv) {
        return false;
    }
    let v = rules.variant();
    if !rules.checks_apply() || mv.is_state_change() {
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
    for read in 0..pseudo_len {
        let mv = out[read];
        if is_tactical(pos, mv) {
            continue;
        }
        if quiet_move_is_legal(pos, rules, mv) {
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
