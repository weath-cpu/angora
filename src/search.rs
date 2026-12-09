//! Iterative-deepening alpha-beta search (PVS) with a transposition table, killers/history move
//! ordering and quiescence. The search is variant-blind: it only sees [`Position`] and
//! [`GameRules`].

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::board::{Move, Position};
use crate::movegen;
use crate::rules::GameRules;
use crate::tt::{Tt, TT_EXACT, TT_LOWER, TT_UPPER};
use crate::variant::Variant;

pub const MATE: i32 = 30_000;
const INF: i32 = 32_000;
pub const MATE_BOUND: i32 = MATE - 200;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub depth: u32,
    pub nodes: u64,
    pub movetime: Option<Duration>,
}

impl Limits {
    pub fn depth(depth: u32) -> Limits {
        Limits {
            depth,
            ..Limits::default()
        }
    }

    pub fn movetime(duration: Duration) -> Limits {
        Limits {
            movetime: Some(duration),
            ..Limits::default()
        }
    }

    pub fn nodes(nodes: u64) -> Limits {
        Limits {
            nodes,
            ..Limits::default()
        }
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            depth: 64,
            nodes: u64::MAX,
            movetime: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchResult {
    pub best: Option<Move>,
    pub score: i32,
    pub depth: u32,
    pub nodes: u64,
    pub pv: Vec<Move>,
    pub elapsed: Duration,
}

fn pack_score(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score + ply as i32
    } else if score < -MATE_BOUND {
        score - ply as i32
    } else {
        score
    }
}

fn unpack_score(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score - ply as i32
    } else if score < -MATE_BOUND {
        score + ply as i32
    } else {
        score
    }
}

/// Move ordering rank: category first, then a score inside that category. Categories keep
/// unrelated scores from ever colliding, whatever centipawn values a variant gives its pieces.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct OrderKey {
    category: u8,
    score: i32,
}

const CATEGORY_QUIET: u8 = 0;
const CATEGORY_BAD_CAPTURE: u8 = 1;
const CATEGORY_KILLER: u8 = 2;
const CATEGORY_GOOD_CAPTURE: u8 = 3;
const CATEGORY_PROMOTION: u8 = 4;
const CATEGORY_TT: u8 = 5;

/// Delta margin: a tactic is pruned when its optimistic material gain plus this margin
/// cannot reach alpha.
const DELTA_MARGIN: i32 = 200;

/// Interior SEE pruning: a capture that loses at least this many centipawns per ply of
/// remaining depth is skipped while searching.
const SEE_PRUNE_DEPTH: i32 = 7;
const SEE_PRUNE_SCALE: i32 = 80;

/// Null-move pruning: minimum depth, plus the base reduction and the extra reduction per
/// six plies of remaining depth. The pass runs only in zero-window nodes outside check, so
/// no PV score is ever a bound, with non-pawn/non-royal material, and a fail-high is accepted
/// only when the side has a legal move. The aggressive (2, 4) tuning was measured and
/// reverted: it cut nodes but did not gain strength (see the roadmap).
const NULL_MOVE_MIN_DEPTH: i32 = 3;
const NULL_MOVE_REDUCTION: i32 = 2;
const NULL_MOVE_DIV: i32 = 6;

/// Late move reductions: the minimum depth, how many moves keep full width, and the number
/// of extra plies each further three plies of depth adds to the reduction. Checking moves
/// keep full width too; the aggressive (2, 1, 3) tuning was measured and reverted for the
/// same reason as the null move.
const LMR_MIN_DEPTH: i32 = 3;
const LMR_FULL_MOVES: usize = 3;
const LMR_STEP: i32 = 3;

/// Knobs that stay fixed for ordinary searches but can be varied in a match, so two
/// threshold settings can be compared in one binary without changing the default API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchTuning {
    null_min_depth: i32,
    null_reduction: i32,
    null_div: i32,
    lmr_min_depth: i32,
    lmr_full_moves: usize,
    lmr_step: i32,
}

impl SearchTuning {
    /// The shipped thresholds.
    pub const fn current() -> SearchTuning {
        SearchTuning {
            null_min_depth: NULL_MOVE_MIN_DEPTH,
            null_reduction: NULL_MOVE_REDUCTION,
            null_div: NULL_MOVE_DIV,
            lmr_min_depth: LMR_MIN_DEPTH,
            lmr_full_moves: LMR_FULL_MOVES,
            lmr_step: LMR_STEP,
        }
    }

    /// The wider null/LMR variant measured against the shipped thresholds.
    pub const fn aggressive() -> SearchTuning {
        SearchTuning {
            null_min_depth: 2,
            null_reduction: 4,
            null_div: 6,
            lmr_min_depth: 2,
            lmr_full_moves: 1,
            lmr_step: 3,
        }
    }

    const fn null_depth(self, depth: i32) -> i32 {
        depth - 1 - self.null_reduction - depth / self.null_div
    }

    const fn lmr_depth(self, depth: i32) -> i32 {
        1 + (depth - self.lmr_min_depth) / self.lmr_step
    }
}

impl Default for SearchTuning {
    fn default() -> SearchTuning {
        SearchTuning::current()
    }
}

/// Aspiration window: every iteration after the first starts this wide around the previous
/// score and doubles on a fail until the score fits, so a stable position needs one search.
/// The width was swept against 12 and 50 cp in interleaved A/Bs (see the roadmap); 25 cp
/// was kept.
const ASPIRATION_DELTA: i32 = 25;

/// Hard depth cap for quiescence. It is reached only after a long forcing sequence and keeps
/// a perpetual check from recursing without bound.
const QUIESCENCE_MAX_PLY: usize = 80;

/// WASM has no ambient wall clock without a host shim. Depth/node searches do not need one;
/// native builds keep the ordinary deadline and elapsed-time behavior.
#[cfg(target_arch = "wasm32")]
fn start_clock() -> Option<Instant> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn start_clock() -> Option<Instant> {
    Some(Instant::now())
}

#[cfg(target_arch = "wasm32")]
fn deadline_after(_duration: Option<Duration>) -> Option<Instant> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn deadline_after(duration: Option<Duration>) -> Option<Instant> {
    duration.map(|d| Instant::now() + d)
}

struct Searcher<'a> {
    pos: &'a mut Position,
    rules: &'a dyn GameRules,
    v: &'a Variant,
    tt: &'a mut Tt,
    see_scratch: crate::see::SeeScratch,
    killers: Vec<[Move; 2]>,
    history: Vec<i32>,
    /// Per-ply scratch buffers. One node per ply is live at a time, so each buffer is taken
    /// on entry and returned on exit, reusing its capacity across nodes instead of allocating.
    move_bufs: Vec<Vec<Move>>,
    order_bufs: Vec<Vec<(OrderKey, Move)>>,
    nodes: u64,
    max_nodes: u64,
    deadline: Option<Instant>,
    stop: bool,
    external_stop: Option<&'a AtomicBool>,
    tuning: SearchTuning,
}

impl<'a> Searcher<'a> {
    fn new(
        pos: &'a mut Position,
        rules: &'a dyn GameRules,
        limits: Limits,
        tt: &'a mut Tt,
        external_stop: Option<&'a AtomicBool>,
        tuning: SearchTuning,
    ) -> Searcher<'a> {
        Searcher {
            pos,
            rules,
            v: rules.variant(),
            tt,
            see_scratch: crate::see::SeeScratch::default(),
            killers: vec![[Move::NONE; 2]; 128],
            history: vec![0; 2 * 256 * 256],
            move_bufs: Vec::new(),
            order_bufs: Vec::new(),
            nodes: 0,
            max_nodes: limits.nodes,
            deadline: deadline_after(limits.movetime),
            stop: false,
            external_stop,
            tuning,
        }
    }

    fn take_move_buf(&mut self, ply: usize) -> Vec<Move> {
        if ply >= self.move_bufs.len() {
            self.move_bufs.resize_with(ply + 1, Vec::new);
        }
        std::mem::take(&mut self.move_bufs[ply])
    }

    fn put_move_buf(&mut self, ply: usize, mut buf: Vec<Move>) {
        buf.clear();
        debug_assert!(self.move_bufs[ply].is_empty());
        self.move_bufs[ply] = buf;
    }

    fn take_order_buf(&mut self, ply: usize) -> Vec<(OrderKey, Move)> {
        if ply >= self.order_bufs.len() {
            self.order_bufs.resize_with(ply + 1, Vec::new);
        }
        std::mem::take(&mut self.order_bufs[ply])
    }

    fn put_order_buf(&mut self, ply: usize, mut buf: Vec<(OrderKey, Move)>) {
        buf.clear();
        debug_assert!(self.order_bufs[ply].is_empty());
        self.order_bufs[ply] = buf;
    }

    fn check_stop(&mut self) -> bool {
        if self.stop {
            return true;
        }
        if self
            .external_stop
            .is_some_and(|stop| stop.load(Ordering::Relaxed))
        {
            self.stop = true;
            return true;
        }
        self.nodes += 1;
        if self.nodes >= self.max_nodes {
            self.stop = true;
            return true;
        }
        if self.nodes.is_multiple_of(1024) {
            if let Some(deadline) = self.deadline {
                if Instant::now() >= deadline {
                    self.stop = true;
                }
            }
        }
        self.stop
    }

    fn quiet_history_index(&self, mv: Move) -> usize {
        let side = if mv.is_drop() {
            self.pos.turn.idx()
        } else {
            self.pos.square(mv.from()).side as usize
        };
        side * 65_536 + (mv.from() as usize) * 256 + mv.to() as usize
    }

    /// Quiescence key: (category, score). Quiet promotions go first, then winning captures,
    /// then losing captures.
    ///
    /// A capture whose victim is worth more than the attacker cannot lose material (the worst
    /// case takes the victim and loses only the attacker), so it skips SEE and keeps plain
    /// MVV-LVA ordering; the rest are scored by the exchange.
    /// Material of the captured piece (the opponent pawn for en passant, zero when the
    /// move captures nothing).
    fn victim_value(&self, mv: Move) -> i32 {
        if mv.is_en_passant() {
            let pawn = self.v.pawn_kinds[self.pos.turn.idx()].unwrap_or(1);
            self.v.piece(self.pos.turn.flip(), pawn).value
        } else {
            let target = self.pos.square(mv.to());
            if target.is_empty() {
                0
            } else {
                self.v.piece(target.side(), target.kind).value
            }
        }
    }

    /// Material of the piece making the move.
    fn attacker_value(&self, mv: Move) -> i32 {
        self.v
            .piece(self.pos.turn, self.pos.square(mv.from()).kind)
            .value
    }

    /// Optimistic upper bound on the material a tactic can win: the captured piece plus
    /// any piece the pawn promotes to, ignoring the attacker's loss. Delta pruning relies
    /// on it being an overestimate.
    fn material_gain(&self, mv: Move) -> i32 {
        let promo = if mv.is_promotion() {
            self.v.piece(self.pos.turn, mv.promo()).value
        } else {
            0
        };
        self.victim_value(mv) + promo
    }

    fn quiescence_key(&mut self, mv: Move) -> OrderKey {
        let capture = mv.is_en_passant() || !self.pos.square(mv.to()).is_empty();
        if !capture {
            debug_assert!(mv.is_promotion(), "{mv:?} is not a tactic");
            let promo = self.v.piece(self.pos.turn, mv.promo()).value;
            return OrderKey {
                category: 2,
                score: promo,
            };
        }
        let (victim, attacker) = (self.victim_value(mv), self.attacker_value(mv));
        if victim > attacker {
            return OrderKey {
                category: 1,
                score: victim * 16 - attacker,
            };
        }
        let score = crate::see::see_with_scratch(
            self.pos,
            self.v,
            mv,
            &mut self.see_scratch,
            self.rules.checks_apply(),
        );
        OrderKey {
            category: if score >= 0 { 1 } else { 0 },
            score,
        }
    }

    fn order_key(&mut self, mv: Move, ply: usize, tt_move: Move) -> OrderKey {
        if mv == tt_move {
            return OrderKey {
                category: CATEGORY_TT,
                score: 0,
            };
        }
        if mv.is_promotion() {
            let score = self.v.piece(self.pos.turn, mv.promo()).value;
            return OrderKey {
                category: CATEGORY_PROMOTION,
                score,
            };
        }
        if mv.is_state_change() {
            // Changing a friendly piece's rule state is a quiet move, not a capture of it.
            return OrderKey {
                category: CATEGORY_QUIET,
                score: self.history[self.quiet_history_index(mv)],
            };
        }
        let target = self.pos.square(mv.to());
        if !target.is_empty() || mv.is_en_passant() {
            // SEE ordering: a capture that wins material goes before the killers, a capture
            // that loses material goes after them.
            let score = crate::see::see_with_scratch(
                self.pos,
                self.v,
                mv,
                &mut self.see_scratch,
                self.rules.checks_apply(),
            );
            let category = if score >= 0 {
                CATEGORY_GOOD_CAPTURE
            } else {
                CATEGORY_BAD_CAPTURE
            };
            return OrderKey { category, score };
        }
        let killers = &self.killers[ply.min(self.killers.len() - 1)];
        if mv == killers[0] {
            return OrderKey {
                category: CATEGORY_KILLER,
                score: 1,
            };
        }
        if mv == killers[1] {
            return OrderKey {
                category: CATEGORY_KILLER,
                score: 0,
            };
        }
        OrderKey {
            category: CATEGORY_QUIET,
            score: self.history[self.quiet_history_index(mv)],
        }
    }

    /// Attach an ordering key to every move and sort by it into `out`, which is reused. The
    /// keys are kept, so the interior pruning can reuse the exchange value that ordering has
    /// already computed for a clearly losing capture instead of running SEE a second time.
    fn order_into(
        &mut self,
        moves: &[Move],
        ply: usize,
        tt_move: Move,
        out: &mut Vec<(OrderKey, Move)>,
    ) {
        out.clear();
        out.extend(
            moves
                .iter()
                .map(|&mv| (self.order_key(mv, ply, tt_move), mv)),
        );
        out.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
    }

    /// Interior SEE pruning: whether a capture is a clearly losing exchange and is not
    /// worth searching.
    ///
    /// Only a `CATEGORY_BAD_CAPTURE` key holds an exchange value (a capture of a more
    /// valuable victim cannot lose material, so it is a good capture, and a promotion
    /// outranks the category). The threshold grows with the remaining depth: a deeper
    /// search can spend more material on a long-term point, so a shallow move has to fail
    /// harder before it is discarded. A side in check is exempt, because a capture can be
    /// one of the few legal evasions; the check test stays lazy, so only a node with a
    /// candidate pays for it.
    fn losing_capture_is_hopeless(
        &mut self,
        key: OrderKey,
        depth: i32,
        in_check: &mut Option<bool>,
    ) -> bool {
        key.category == CATEGORY_BAD_CAPTURE
            && key.score < -SEE_PRUNE_SCALE * depth
            && depth < SEE_PRUNE_DEPTH
            && !self.is_in_check(in_check)
    }

    /// Check status of the current position, computed once per node that needs it.
    /// Variants whose royal pieces cannot be checked never report a check.
    fn is_in_check(&mut self, in_check: &mut Option<bool>) -> bool {
        if !self.rules.checks_apply() {
            return false;
        }
        *in_check.get_or_insert_with(|| movegen::in_check(self.pos, self.pos.turn, self.v))
    }

    /// Can this node pass the turn? The pass is only attempted at a zero-window node outside
    /// check, outside the mate window and with non-pawn material; the caller re-checks a
    /// fail-high against a real move. The material guard excludes royals as well as pawns;
    /// otherwise king-and-pawn endings would still take the pass the pawn-ending guard is
    /// meant to forbid.
    fn can_null_move(
        &mut self,
        depth: i32,
        alpha: i32,
        beta: i32,
        in_check: &mut Option<bool>,
    ) -> bool {
        depth >= self.tuning.null_min_depth
            && alpha + 1 == beta
            && beta.abs() < MATE_BOUND
            && self.rules.allows_null_move()
            && self.has_non_pawn_material()
            && !self.is_in_check(in_check)
    }

    /// Does the side to move have a non-pawn, non-royal piece? Null-move pruning is unsound
    /// in pawn endings, where having to move can be a disadvantage (zugzwang). A lone king
    /// must not count as material here: otherwise a king-and-pawns ending would enable the
    /// null move that the pawn-ending guard is meant to forbid.
    fn has_non_pawn_material(&self) -> bool {
        let side = self.pos.turn;
        let s = side.idx();
        let pawn = self.v.pawn_kinds[s];
        self.pos.piece_squares(side).iter().any(|&sq| {
            let kind = self.pos.square(sq).kind;
            Some(kind) != pawn && !self.v.pieces[s][kind as usize].royal
        })
    }

    /// Is this a move late enough, quiet enough and deep enough to consider reducing? The
    /// caller asks this before making the move, so it can decide whether the child check
    /// test is needed at all.
    const fn can_reduce(&self, depth: i32, i: usize, quiet: bool) -> bool {
        quiet && depth >= self.tuning.lmr_min_depth && i >= self.tuning.lmr_full_moves
    }

    /// Late move reduction: how many plies shallower a later quiet move is searched first.
    ///
    /// Zero for the first moves of a node (they deserve a full search), for tactics, for a
    /// side in check, whose replies are too forcing to reduce, and for a move that gives
    /// check. A checking move is forcing even when it is quiet, so reducing it would hide
    /// its full continuation.
    fn reduction(&self, depth: i32, i: usize, quiet: bool, gives_check: bool) -> i32 {
        if gives_check || !self.can_reduce(depth, i, quiet) {
            return 0;
        }
        self.tuning.lmr_depth(depth)
    }

    fn negamax(&mut self, depth: i32, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        if self.check_stop() {
            return 0;
        }
        if ply > 0 {
            if self.pos.repetitions() >= 1 {
                return 0;
            }
            if self.pos.halfmove as u32 >= self.rules.max_halfmoves() {
                return 0;
            }
        }
        if let Some(score) = self.rules.terminal_score(self.pos, ply) {
            return score;
        }

        if depth <= 0 {
            return self.quiescence(alpha, beta, ply);
        }

        let key = self.pos.hash();
        let alpha_orig = alpha;
        let mut tt_move = Move::NONE;
        if let Some(entry) = self.tt.probe(key) {
            tt_move = Move(entry.mv);
            if entry.depth as i32 >= depth {
                let score = unpack_score(entry.score, ply);
                match entry.flag {
                    TT_EXACT => return score,
                    TT_LOWER if score >= beta => return score,
                    TT_UPPER if score <= alpha => return score,
                    _ => {}
                }
            }
        }

        // One lazy check test per node, shared by the null move and both prunes.
        let mut in_check = None;

        // Null-move pruning: if passing the turn still beats beta, every real move must be
        // at least as good, so the node fails high. Only a zero-window node prunes
        // (`alpha + 1 == beta`): a pass can justify a bound, never an exact score, and the
        // parent trusts a PV node's score as exact. Skipped in check (the side must move),
        // at shallow depth, in the mate window (a mate score must never be cut) and with
        // only pawns and royals left (zugzwang); a variant that is zugzwang-prone disables it
        // through `GameRules::allows_null_move`. The fail-high is re-checked against a real move
        // below, so a stalemate node can never cut.
        if self.can_null_move(depth, alpha, beta, &mut in_check) {
            self.pos.make_null();
            let score = -self.negamax(self.tuning.null_depth(depth), -beta, -beta + 1, ply + 1);
            self.pos.unmake_null();
            if self.stop {
                return 0;
            }
            if score >= beta {
                // A fail-high is a real cutoff only when a real move exists. At a
                // stalemate node the pass fails high (the opponent has no threat to
                // answer), but there is no move to play and the rule says draw, so the
                // bound would be wrong and reach the parent as a cutoff. Fall through to
                // the normal move loop, which returns the draw score. Only the cutoff
                // path pays for the test.
                if movegen::has_legal_move(self.pos, self.rules) {
                    return if score > MATE_BOUND { beta } else { score };
                }
            }
        }

        let mut generated = self.take_move_buf(ply);
        movegen::generate_legal_into(self.pos, self.rules, &mut generated);
        if generated.is_empty() {
            // Only a node without moves needs to know whether it is checkmate or stalemate.
            self.put_move_buf(ply, generated);
            return if self.is_in_check(&mut in_check) {
                -MATE + ply as i32
            } else {
                0
            };
        }
        let mut moves = self.take_order_buf(ply);
        self.order_into(&generated, ply, tt_move, &mut moves);
        self.put_move_buf(ply, generated);

        let mut best = -INF;
        let mut best_move = Move::NONE;
        let mut stopped = false;
        // The first move is never pruned, so every node keeps a move to return.
        for (i, &(key, mv)) in moves.iter().enumerate() {
            if i > 0 && self.losing_capture_is_hopeless(key, depth, &mut in_check) {
                continue;
            }
            // Late move reductions: only a later quiet move outside check is reduced, and a
            // quiet move that gives check keeps full width. The child check test is paid for
            // only when a reduction is otherwise possible.
            let quiet = key.category == CATEGORY_QUIET || key.category == CATEGORY_KILLER;
            let quiet = quiet && !self.is_in_check(&mut in_check);
            let can_reduce = self.can_reduce(depth, i, quiet);
            self.pos.make(mv, self.v);
            let gives_check = can_reduce
                && self.rules.checks_apply()
                && movegen::in_check(self.pos, self.pos.turn, self.v);
            let reduced = self.reduction(depth, i, quiet, gives_check);
            let new_depth = depth - 1;
            let score = if i == 0 {
                -self.negamax(new_depth, -beta, -alpha, ply + 1)
            } else {
                // The zero window first; only a move that beats alpha is re-searched at
                // full depth, and only a full-width score that still beats alpha is
                // resolved with the open window.
                let mut score = -self.negamax(new_depth - reduced, -alpha - 1, -alpha, ply + 1);
                if reduced > 0 && score > alpha && !self.stop {
                    score = -self.negamax(new_depth, -alpha - 1, -alpha, ply + 1);
                }
                if score > alpha && !self.stop {
                    score = -self.negamax(new_depth, -beta, -alpha, ply + 1);
                }
                score
            };
            self.pos.unmake(mv, self.v);
            if self.stop {
                stopped = true;
                break;
            }
            if score > best {
                best = score;
                best_move = mv;
            }
            if score > alpha {
                alpha = score;
                if alpha >= beta {
                    let quiet = self.pos.square(mv.to()).is_empty()
                        && !mv.is_en_passant()
                        && !mv.is_promotion();
                    if quiet {
                        let slot = ply.min(self.killers.len() - 1);
                        if self.killers[slot][0] != mv {
                            self.killers[slot][1] = self.killers[slot][0];
                            self.killers[slot][0] = mv;
                        }
                        let idx = self.quiet_history_index(mv);
                        self.history[idx] = self.history[idx].saturating_add(depth * depth);
                    }
                    break;
                }
            }
        }

        self.put_order_buf(ply, moves);
        if stopped {
            return 0;
        }

        let flag = if best <= alpha_orig {
            TT_UPPER
        } else if best >= beta {
            TT_LOWER
        } else {
            TT_EXACT
        };
        self.tt
            .store(key, best_move, pack_score(best, ply), depth, flag);
        best
    }

    /// Quiescence search. In check there is no legal pass, so no stand-pat is allowed: every
    /// evasion is generated and searched, with no delta or SEE pruning (a losing capture can
    /// be the only way out), and a checkmate at the leaf scores as mate. Out of check the
    /// static score is a lower bound and only tactics need searching, but a leaf with no
    /// legal move at all is a stalemate and scores as a draw, not as a pass.
    fn quiescence(&mut self, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        if self.check_stop() {
            return 0;
        }
        if let Some(score) = self.rules.terminal_score(self.pos, ply) {
            return score;
        }
        let mut in_check = None;
        if self.is_in_check(&mut in_check) {
            if ply >= QUIESCENCE_MAX_PLY {
                // Horizon guard only: after this many consecutive checks the static score is
                // all that is left. Ordinary in-check nodes never stand pat.
                return self.rules.evaluate(self.pos);
            }
            let mut evasions = self.take_move_buf(ply);
            movegen::generate_legal_into(self.pos, self.rules, &mut evasions);
            if evasions.is_empty() {
                self.put_move_buf(ply, evasions);
                return -MATE + ply as i32;
            }
            // Order with the full move key: evasions include quiet king moves, which the
            // capture-only quiescence key cannot score.
            let mut ordered = self.take_order_buf(ply);
            ordered.clear();
            ordered.extend(
                evasions
                    .iter()
                    .map(|&mv| (self.order_key(mv, ply, Move::NONE), mv)),
            );
            ordered.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
            self.put_move_buf(ply, evasions);
            let mut best = -INF;
            let mut stopped = false;
            for &(_, mv) in &ordered {
                self.pos.make(mv, self.v);
                let score = -self.quiescence(-beta, -alpha, ply + 1);
                self.pos.unmake(mv, self.v);
                if self.stop {
                    stopped = true;
                    break;
                }
                if score > best {
                    best = score;
                }
                if score > alpha {
                    alpha = score;
                }
                if alpha >= beta {
                    break;
                }
            }
            self.put_order_buf(ply, ordered);
            if stopped {
                return 0;
            }
            return best;
        }

        let stand = self.rules.evaluate(self.pos);
        let mut tactical = self.take_move_buf(ply);
        // Enumerate before any stand-pat so a stalemate leaf (not in check and no legal
        // move at all) returns a draw instead of the static score. The generator reports
        // this while collecting the tactics; when a legal tactic exists, the quiet check
        // costs nothing.
        if !movegen::generate_legal_tactical_into(self.pos, self.rules, &mut tactical) {
            self.put_move_buf(ply, tactical);
            return 0;
        }
        if ply >= QUIESCENCE_MAX_PLY {
            self.put_move_buf(ply, tactical);
            return stand;
        }
        if stand >= beta {
            self.put_move_buf(ply, tactical);
            return stand;
        }
        if stand > alpha {
            alpha = stand;
        }

        // Out of check (the branch above returned otherwise), so the static score is a true
        // lower bound and both prunes are safe. SEE orders the captures by what the exchange
        // wins and clearly losing ones are skipped; a capture of a more valuable victim
        // cannot lose material, so those skip SEE. Quiet promotions stay and go first. Delta
        // pruning drops a tactic whose optimistic material gain cannot reach alpha by
        // DELTA_MARGIN; a mate score inside the window is exempt.
        let gain_limit = alpha - stand - DELTA_MARGIN;
        let mut ordered = self.take_order_buf(ply);
        ordered.clear();
        for &mv in &tactical {
            let key = self.quiescence_key(mv);
            let delta = alpha < MATE_BOUND && self.material_gain(mv) <= gain_limit;
            if key.score < 0 || delta {
                continue;
            }
            ordered.push((key, mv));
        }
        ordered.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
        self.put_move_buf(ply, tactical);

        let mut best = stand;
        let mut stopped = false;
        for &(_, mv) in &ordered {
            self.pos.make(mv, self.v);
            let score = -self.quiescence(-beta, -alpha, ply + 1);
            self.pos.unmake(mv, self.v);
            if self.stop {
                stopped = true;
                break;
            }
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }
        self.put_order_buf(ply, ordered);
        if stopped {
            return 0;
        }
        best
    }

    /// Search every root move inside `[alpha, beta]`, returning the best move and its score.
    ///
    /// The previous iteration's best move is searched first. Later moves get a zero-window
    /// search first (PVS) and only a move that beats `alpha` is re-searched with the open
    /// window. With an aspiration window the score can be a bound; the caller widens until it
    /// fits, so the final score is exact.
    ///
    /// A play weight adds a per-move bonus here, so the root maximises `score + bonus`: the
    /// window is shifted by the bonus to keep the pruning sound, and the returned score is in
    /// the same biased scale, so a configured bonus shows up in the reported score too.
    fn root_search(
        &mut self,
        root_moves: &mut [Move],
        depth: i32,
        mut alpha: i32,
        beta: i32,
        previous_best: Move,
    ) -> (Move, i32) {
        let mut best = Move::NONE;
        let mut best_score = -INF;
        root_moves.sort_by_key(|mv| if *mv == previous_best { 0 } else { 1 });
        for (i, &mv) in root_moves.iter().enumerate() {
            // The configured play weights are a centipawn preference for this move's kind.
            let bonus = crate::eval::play_bonus(&mut *self.pos, self.rules, mv);
            // `alpha` and `beta` are in the biased scale; the child search subtracts this
            // move's bonus to search the real position.
            let (alpha_v, beta_v) = (alpha - bonus, beta - bonus);
            self.pos.make(mv, self.v);
            let score = if i == 0 {
                -self.negamax(depth - 1, -beta_v, -alpha_v, 1)
            } else {
                let zero = -self.negamax(depth - 1, -alpha_v - 1, -alpha_v, 1);
                if zero > alpha_v && !self.stop {
                    -self.negamax(depth - 1, -beta_v, -alpha_v, 1)
                } else {
                    zero
                }
            };
            self.pos.unmake(mv, self.v);
            if self.stop {
                break;
            }
            let score = score + bonus;
            if score > best_score {
                best_score = score;
                best = mv;
            }
            if score > alpha {
                alpha = score;
            }
        }
        (best, best_score)
    }

    fn extract_pv(&mut self, first: Move, max_len: usize) -> Vec<Move> {
        let mut pv = Vec::new();
        let mut made = 0usize;
        let mut mv = first;
        loop {
            if mv == Move::NONE || pv.len() >= max_len {
                break;
            }
            let mut legal = Vec::new();
            movegen::generate_legal_into(self.pos, self.rules, &mut legal);
            if !legal.contains(&mv) {
                break;
            }
            pv.push(mv);
            self.pos.make(mv, self.v);
            made += 1;
            mv = match self.tt.probe(self.pos.hash()) {
                Some(entry) => Move(entry.mv),
                None => Move::NONE,
            };
        }
        for _ in 0..made {
            self.pos.unmake(Move::NONE, self.v);
        }
        pv
    }
}

thread_local! {
    /// The previous search's table, kept so a new search never has to allocate and zero
    /// tens of megabytes (the match harness searches once per move). `Tt::clear` retires
    /// every entry, so a reused table behaves exactly like a fresh one.
    static TT_CACHE: RefCell<Option<Tt>> = const { RefCell::new(None) };
}

fn tt_megabytes() -> usize {
    std::env::var("ANGORA_TT_MB")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(16)
}

/// Search `pos` under `limits` and return the best move found.
pub fn search(pos: &mut Position, rules: &dyn GameRules, limits: Limits) -> SearchResult {
    search_impl(pos, rules, limits, None, None, SearchTuning::current())
}

/// Search with explicit null/LMR tuning. Ordinary searches use [`search`], which keeps the
/// shipped [`SearchTuning::current`] settings.
pub fn search_with_tuning(
    pos: &mut Position,
    rules: &dyn GameRules,
    limits: Limits,
    tuning: SearchTuning,
) -> SearchResult {
    search_impl(pos, rules, limits, None, None, tuning)
}

/// Search `pos` under `limits`, stopping promptly when `stop` is set by another thread.
pub fn search_with_stop(
    pos: &mut Position,
    rules: &dyn GameRules,
    limits: Limits,
    stop: &AtomicBool,
) -> SearchResult {
    search_impl(
        pos,
        rules,
        limits,
        Some(stop),
        None,
        SearchTuning::current(),
    )
}

/// Search with a callback for each completed iterative-deepening depth.
pub fn search_with_stop_and_info(
    pos: &mut Position,
    rules: &dyn GameRules,
    limits: Limits,
    stop: &AtomicBool,
    info: &mut dyn FnMut(&SearchResult),
) -> SearchResult {
    search_impl(
        pos,
        rules,
        limits,
        Some(stop),
        Some(info),
        SearchTuning::current(),
    )
}

fn search_impl(
    pos: &mut Position,
    rules: &dyn GameRules,
    limits: Limits,
    external_stop: Option<&AtomicBool>,
    info: Option<&mut dyn FnMut(&SearchResult)>,
    tuning: SearchTuning,
) -> SearchResult {
    let megabytes = tt_megabytes();
    let mut tt = TT_CACHE
        .with(|cache| cache.borrow_mut().take())
        .filter(|tt| tt.megabytes() == megabytes)
        .unwrap_or_else(|| Tt::new(megabytes));
    tt.clear();
    let result = run_search(pos, rules, limits, &mut tt, external_stop, info, tuning);
    TT_CACHE.with(|cache| *cache.borrow_mut() = Some(tt));
    result
}

fn run_search(
    pos: &mut Position,
    rules: &dyn GameRules,
    limits: Limits,
    tt: &mut Tt,
    external_stop: Option<&AtomicBool>,
    mut info: Option<&mut dyn FnMut(&SearchResult)>,
    tuning: SearchTuning,
) -> SearchResult {
    let started = start_clock();
    let mut engine = Searcher::new(pos, rules, limits, tt, external_stop, tuning);

    let mut root_moves = Vec::new();
    movegen::generate_legal_into(engine.pos, engine.rules, &mut root_moves);

    let mut result = SearchResult {
        best: root_moves.first().copied(),
        score: 0,
        depth: 0,
        nodes: 0,
        pv: Vec::new(),
        elapsed: Duration::ZERO,
    };
    if root_moves.is_empty() {
        return result;
    }

    let mut best_move = root_moves[0];
    let mut score = 0;
    for depth in 1..=limits.depth {
        // The first depth gets the full window. Later depths search around the previous
        // score and double the window on a fail until the score falls inside it. Only the
        // failing side widens, so a fail costs one narrower re-search.
        let mut delta = ASPIRATION_DELTA;
        let mut alpha = if depth == 1 {
            -INF
        } else {
            (score - delta).max(-INF)
        };
        let mut beta = if depth == 1 {
            INF
        } else {
            (score + delta).min(INF)
        };
        let (iter_best, iter_score) = loop {
            let (mv, s) = engine.root_search(&mut root_moves, depth as i32, alpha, beta, best_move);
            // A score outside the window is a bound: widen the side that failed and search
            // again. The first depth's full window cannot fail, so this always ends.
            if engine.stop || (s > alpha && s < beta) {
                break (mv, s);
            }
            delta = delta.saturating_mul(2);
            if s >= beta {
                beta = (score + delta).min(INF);
            } else {
                alpha = (score - delta).max(-INF);
            }
        };

        if engine.stop {
            break;
        }
        best_move = iter_best;
        score = iter_score;
        result.best = Some(best_move);
        result.score = score;
        result.depth = depth;
        result.pv = engine.extract_pv(best_move, depth as usize);
        result.nodes = engine.nodes;
        result.elapsed = started.map(|s| s.elapsed()).unwrap_or(Duration::ZERO);
        if let Some(callback) = &mut info {
            callback(&result);
        }
        if score.abs() > MATE_BOUND {
            break;
        }
    }

    result.nodes = engine.nodes;
    result.elapsed = started.map(|s| s.elapsed()).unwrap_or(Duration::ZERO);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{movegen, remorse, rules};

    fn searcher_with_tuning<'a>(
        pos: &'a mut Position,
        rules: &'a dyn GameRules,
        tt: &'a mut Tt,
        tuning: SearchTuning,
    ) -> Searcher<'a> {
        Searcher::new(pos, rules, Limits::depth(1), tt, None, tuning)
    }

    fn searcher<'a>(
        pos: &'a mut Position,
        rules: &'a dyn GameRules,
        tt: &'a mut Tt,
    ) -> Searcher<'a> {
        searcher_with_tuning(pos, rules, tt, SearchTuning::current())
    }

    #[test]
    fn checking_moves_are_not_reduced() {
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules.start_position();
        let mut tt = Tt::new(1);
        let s = searcher(&mut pos, rules.as_ref(), &mut tt);
        assert!(s.can_reduce(6, 4, true), "a late quiet move at depth 6");
        assert!(s.reduction(6, 4, true, false) > 0);
        assert_eq!(
            s.reduction(6, 0, true, false),
            0,
            "the first moves keep full width"
        );
        assert_eq!(
            s.reduction(6, 4, false, false),
            0,
            "tactics keep full width"
        );
        assert_eq!(
            s.reduction(6, 4, true, true),
            0,
            "a quiet move that gives check must keep full width"
        );
    }

    #[test]
    fn aggressive_tuning_keeps_the_guards() {
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules.start_position();
        let mut tt = Tt::new(1);
        let s = searcher_with_tuning(
            &mut pos,
            rules.as_ref(),
            &mut tt,
            SearchTuning::aggressive(),
        );
        assert!(
            s.can_reduce(2, 1, true),
            "the aggressive LMR starts at depth 2"
        );
        assert_eq!(
            s.reduction(6, 4, true, true),
            0,
            "aggressive tuning must still spare checking moves"
        );
        assert_eq!(
            s.reduction(6, 4, false, false),
            0,
            "aggressive tuning must still spare tactics"
        );

        let mut in_check_pos = rules
            .position("4r3/8/8/8/8/8/8/4KR2 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher_with_tuning(
            &mut in_check_pos,
            rules.as_ref(),
            &mut tt,
            SearchTuning::aggressive(),
        );
        let mut in_check = None;
        assert!(
            !s.can_null_move(4, 0, 1, &mut in_check),
            "aggressive tuning must not pass while in check"
        );
    }

    #[test]
    fn null_move_is_disabled_in_check() {
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules
            .position("4r3/8/8/8/8/8/8/4KR2 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        let mut in_check = None;
        assert!(movegen::in_check(s.pos, s.pos.turn, s.v));
        assert!(
            !s.can_null_move(4, 0, 1, &mut in_check),
            "a side in check must move"
        );

        let mut pos = rules
            .position("4k3/8/8/8/8/8/8/4KR2 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        let mut in_check = None;
        assert!(!movegen::in_check(s.pos, s.pos.turn, s.v));
        assert!(
            s.can_null_move(4, 0, 1, &mut in_check),
            "a quiet non-pawn position may pass"
        );
    }

    #[test]
    fn null_move_requires_non_pawn_material() {
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pawns = rules
            .position("4k3/pppppppp/8/8/8/8/PPPPPPPP/4K3 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let s = searcher(&mut pawns, rules.as_ref(), &mut tt);
        assert!(
            !s.has_non_pawn_material(),
            "a pawn ending must not permit the null move"
        );

        let mut pieces = rules
            .position("4k3/8/8/8/8/8/8/4KR2 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let s = searcher(&mut pieces, rules.as_ref(), &mut tt);
        assert!(s.has_non_pawn_material(), "a rook is non-pawn material");
    }

    #[test]
    fn null_and_lmr_depths() {
        // Null move: base three plies plus one per six remaining plies.
        let current = SearchTuning::current();
        assert_eq!(current.null_depth(3), 0);
        assert_eq!(current.null_depth(6), 2);
        assert_eq!(current.null_depth(12), 7);
        // LMR: one ply at the minimum depth, one more per three extra plies.
        assert_eq!(current.lmr_depth(LMR_MIN_DEPTH), 1);
        assert_eq!(current.lmr_depth(LMR_MIN_DEPTH + 3), 2);
        assert_eq!(current.lmr_depth(LMR_MIN_DEPTH + 6), 3);
        // The pre-tuning knobs: null and LMR from depth 3, three full-width moves, 25 cp.
        assert_eq!(NULL_MOVE_MIN_DEPTH, 3);
        assert_eq!(NULL_MOVE_DIV, 6);
        assert_eq!(LMR_MIN_DEPTH, 3);
        assert_eq!(LMR_FULL_MOVES, 3);
        assert_eq!(LMR_STEP, 3);
        assert_eq!(ASPIRATION_DELTA, 25);
    }

    #[test]
    fn quiescence_scores_a_leaf_checkmate_as_mate() {
        // Black is mated. The old stand-pat returned a static score here, because
        // quiescence never generated moves for a side in check.
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules
            .position("7k/6Q1/5K2/8/8/8/8/8 b - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        assert!(movegen::in_check(s.pos, s.pos.turn, s.v));
        assert_eq!(s.quiescence(-INF, INF, 0), -MATE);
    }

    #[test]
    fn quiescence_searches_a_quiet_evasion_instead_of_standing_pat() {
        // White is in check from the rook on b1 and has exactly one legal move, the quiet
        // king step a1-a2. The old code returned the static score without playing it.
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules
            .position("1r5k/8/8/8/8/8/8/Kr6 w - - 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        assert!(movegen::in_check(s.pos, s.pos.turn, s.v));
        let mut legal = Vec::new();
        movegen::generate_legal_into(s.pos, s.rules, &mut legal);
        assert_eq!(legal.len(), 1, "one quiet evasion expected: {legal:?}");

        let stand = s.rules.evaluate(s.pos);
        let got = s.quiescence(-INF, INF, 0);
        assert_ne!(
            got, stand,
            "an in-check node must not escape with a stand-pat score"
        );

        s.pos.make(legal[0], s.v);
        let expected = -s.quiescence(-INF, INF, 1);
        s.pos.unmake(legal[0], s.v);
        assert_eq!(got, expected, "the evasion itself must be searched");
    }

    #[test]
    fn quiescence_searches_an_en_passant_evasion() {
        // White is in check from the d5 pawn, which e5xd6 e.p. removes; every king move is
        // blocked or illegal, so the ep capture is the only evasion.
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules
            .position("8/8/2k5/3pPP2/3PKP2/3PPP2/8/8 w - d6 0 1")
            .expect("valid FEN");
        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        assert!(movegen::in_check(s.pos, s.pos.turn, s.v));
        let mut legal = Vec::new();
        movegen::generate_legal_into(s.pos, s.rules, &mut legal);
        assert_eq!(legal.len(), 1, "one ep evasion expected: {legal:?}");
        assert!(
            legal[0].is_en_passant(),
            "the evasion must be the ep capture"
        );

        let stand = s.rules.evaluate(s.pos);
        let got = s.quiescence(-INF, INF, 0);
        assert_ne!(got, stand, "the ep evasion must be searched");
        s.pos.make(legal[0], s.v);
        let expected = -s.quiescence(-INF, INF, 1);
        s.pos.unmake(legal[0], s.v);
        assert_eq!(got, expected);
    }

    #[test]
    fn in_check_evasions_exclude_state_changes_that_do_not_resolve_the_check() {
        // Remorse. White's knight takes on c2 and becomes guilty, adjacent to the bishop on
        // c1; Black then checks with Bb4. The bless c1-c2 is generated by extra_moves but
        // changes no square, so it cannot be an evasion and must not hide the real ones.
        let rules = rules::find("remorse").expect("remorse");
        let mut pos = rules
            .position("5b1k/8/8/8/8/4N3/2p5/2B1K3 w - - 0 1")
            .expect("valid FEN");
        let sq = |text: &str| pos.geom.parse_sq(text).expect("square");
        let (e3, c2, f8, b4, c1) = (sq("e3"), sq("c2"), sq("f8"), sq("b4"), sq("c1"));

        let mut legal = Vec::new();
        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let capture = *legal
            .iter()
            .find(|mv| mv.from() == e3 && mv.to() == c2)
            .expect("Nxc2 is legal");
        pos.make(capture, rules.variant());
        assert_eq!(pos.square(c2).state, remorse::GUILTY);

        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let check = *legal
            .iter()
            .find(|mv| mv.from() == f8 && mv.to() == b4)
            .expect("Bb4+ is legal");
        pos.make(check, rules.variant());
        assert!(movegen::in_check(
            &pos,
            crate::piece::Side::White,
            rules.variant()
        ));

        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        let mut extra = Vec::new();
        s.rules.extra_moves(s.pos, &mut extra);
        assert!(
            extra
                .iter()
                .any(|mv| mv.is_state_change() && mv.from() == c1 && mv.to() == c2),
            "the bless must be on offer before legality filtering"
        );

        let mut evasions = Vec::new();
        movegen::generate_legal_into(s.pos, s.rules, &mut evasions);
        assert!(!evasions.is_empty(), "white has real evasions");
        assert!(
            evasions.iter().all(|mv| !mv.is_state_change()),
            "a state change cannot resolve a check: {evasions:?}"
        );

        let got = s.quiescence(-INF, INF, 0);
        let mut expected = -INF;
        for mv in evasions {
            s.pos.make(mv, s.v);
            expected = expected.max(-s.quiescence(-INF, INF, 1));
            s.pos.unmake(mv, s.v);
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn quiescence_scores_a_leaf_stalemate_as_a_draw() {
        // Black is not in check and has no legal move: a stalemate leaf. The pre-fix
        // quiescence returned Black's (very negative) static score here, as if a pass were
        // legal; the leaf must be a draw instead.
        let rules = rules::find("orthodox").expect("orthodox");
        let mut pos = rules
            .position("7k/5K2/6Q1/8/8/8/8/8 b - - 0 1")
            .expect("valid FEN");
        let mut copy = pos.clone();
        assert!(!movegen::in_check(&copy, copy.turn, rules.variant()));
        assert!(
            !movegen::has_legal_move(&mut copy, rules.as_ref()),
            "the position must be stalemate"
        );

        let mut tt = Tt::new(1);
        let mut s = searcher(&mut pos, rules.as_ref(), &mut tt);
        let stand = s.rules.evaluate(s.pos);
        assert_ne!(
            stand, 0,
            "a non-zero stand-pat is needed to expose the old path"
        );
        assert_eq!(
            s.quiescence(-INF, INF, 0),
            0,
            "a stalemate leaf must score as a draw"
        );
    }
}
