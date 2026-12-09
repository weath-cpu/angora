//! Predator: an orthodox board with variant-specific royal, queen and win rules.
//!
//! The search still sees only [`GameRules`]. Predator turns off check/checkmate, protects
//! queens from every capturer except a king, forces a queen capture when one is available,
//! forbids a queen from capturing a rook, and ends the game on a king-captures-queen or
//! named-piece extinction. Pawns may only underpromote.
//!
//! Rule reading used throughout: while the side to move's queen has a legal capture, only
//! the queen may move, and it must capture. A queen's available captures are the non-rook,
//! non-queen, non-royal targets; because a rook is not a legal queen capture, a lone rook
//! does not force the queen. Named pieces are pawns, knights and bishops.

use crate::board::{Move, Piece, Position};
use crate::eval;
use crate::movegen;
use crate::piece::Side;
use crate::rules::{self, DrawReason, GameRules, Outcome, StandardRules, WinReason};
use crate::variant::{self, Variant};

/// Predator pawns may only underpromote: a queen promotion is not a legal move.
const PROMOTIONS: [char; 3] = ['r', 'b', 'n'];

/// A terminal Predator win is scored inside the mate window so the search prefers it over
/// any ordinary material score, while still treating it as a win rather than an exact mate.
const PREDATOR_WIN: i32 = crate::search::MATE - 100;

/// Which Predator leaf evaluator a rules object uses. The rules are identical in every
/// mode; this only lets the match harness compare evaluator versions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PredatorEval {
    /// The ordinary variant evaluator, with no Predator-specific leaf terms.
    Baseline,
    /// Terminal wins plus the ordinary evaluator (the default).
    Terminal,
}

/// Predator's rules on the orthodox 8x8 army.
pub struct PredatorRules {
    inner: StandardRules,
    eval: PredatorEval,
}

impl PredatorRules {
    pub fn new() -> PredatorRules {
        Self::terminal()
    }

    /// The same rules with the ordinary (pre-Predator) evaluator, for A/B matches.
    pub fn baseline() -> PredatorRules {
        Self::with_eval(PredatorEval::Baseline)
    }

    /// The same rules with only terminal-win leaf scoring.
    pub fn terminal() -> PredatorRules {
        Self::with_eval(PredatorEval::Terminal)
    }

    fn with_eval(eval: PredatorEval) -> PredatorRules {
        PredatorRules {
            inner: Self::standard(),
            eval,
        }
    }

    fn standard() -> StandardRules {
        StandardRules::new(variant::orthodox(), rules::ORTHODOX_FEN, PROMOTIONS)
    }

    fn queen_kind(&self, side: Side) -> Option<u8> {
        self.variant().find_kind(side, 'q')
    }

    fn rook_kind(&self, side: Side) -> Option<u8> {
        self.variant().find_kind(side, 'r')
    }

    fn is_queen(&self, piece: Piece) -> bool {
        Some(piece.kind) == self.queen_kind(piece.side())
    }

    fn is_rook(&self, piece: Piece) -> bool {
        Some(piece.kind) == self.rook_kind(piece.side())
    }

    /// Does the side to move have a queen capture that counts for the forced-capture rule?
    /// Rooks, queens and royals are never legal queen captures here, so none of them counts.
    fn queen_has_capture(&self, pos: &Position) -> bool {
        let side = pos.turn;
        let Some(queen) = self.queen_kind(side) else {
            return false;
        };
        let v = self.variant();
        for &sq in pos.piece_squares(side) {
            let piece = pos.square(sq);
            if piece.kind != queen {
                continue;
            }
            let spec = &v.pieces[side.idx()][piece.kind as usize];
            for atom in &spec.atoms {
                let mut found = false;
                movegen::for_each_target(pos, v, sq, piece, atom, |to, _| {
                    if found {
                        return;
                    }
                    let target = pos.square(to);
                    if target.is_empty() || target.side == side as u8 {
                        return;
                    }
                    if v.pieces[target.side as usize][target.kind as usize].royal
                        || self.is_queen(target)
                        || self.is_rook(target)
                    {
                        return;
                    }
                    found = true;
                });
                if found {
                    return true;
                }
            }
        }
        false
    }

    fn named_material_count(&self, pos: &Position, side: Side) -> i32 {
        let v = self.variant();
        let s = side.idx();
        let named = [
            v.pawn_kinds[s],
            v.find_kind(side, 'n'),
            v.find_kind(side, 'b'),
        ];
        pos.piece_squares(side)
            .iter()
            .filter(|&&sq| named.contains(&Some(pos.square(sq).kind)))
            .count() as i32
    }

    /// Terminal wins only, with no draw or legal-move allocation. This is cheap enough for
    /// the leaf evaluator; `outcome` adds the draw and stalemate checks.
    fn terminal_win(&self, pos: &Position) -> Option<Outcome> {
        if let (Some(moved), Some(captured)) = (pos.last_moved(), pos.last_captured()) {
            let mover = pos.turn.flip();
            if moved.side == mover as u8
                && self.variant().pieces[mover.idx()][moved.kind as usize].royal
                && self.is_queen(captured)
            {
                return Some(Outcome::Win {
                    winner: mover,
                    reason: WinReason::QueenCaptured,
                });
            }
        }

        for side in Side::ALL {
            if self.named_material_count(pos, side) == 0 {
                return Some(Outcome::Win {
                    winner: side.flip(),
                    reason: WinReason::Extinction,
                });
            }
        }
        None
    }

    fn terminal_value(&self, pos: &Position, ply: usize) -> Option<i32> {
        if self.eval == PredatorEval::Baseline {
            return None;
        }
        let Some(Outcome::Win { winner, .. }) = self.terminal_win(pos) else {
            return None;
        };
        let score = PREDATOR_WIN - ply as i32;
        Some(if winner == pos.turn { score } else { -score })
    }

    fn leaf_eval(&self, pos: &Position) -> i32 {
        let base = eval::evaluate(pos, self.variant());
        if self.eval == PredatorEval::Baseline {
            return base;
        }
        if let Some(score) = self.terminal_value(pos, 0) {
            return score;
        }
        base
    }
}

impl Default for PredatorRules {
    fn default() -> Self {
        Self::new()
    }
}

impl GameRules for PredatorRules {
    fn name(&self) -> &str {
        "predator"
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: crate::Sq, to: crate::Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    fn allows_null_move(&self) -> bool {
        false
    }

    fn checks_apply(&self) -> bool {
        false
    }

    fn evaluate(&self, pos: &Position) -> i32 {
        self.leaf_eval(pos)
    }

    fn terminal_score(&self, pos: &Position, ply: usize) -> Option<i32> {
        self.terminal_value(pos, ply)
    }

    fn move_allowed(&self, pos: &Position, mv: Move) -> bool {
        let v = self.variant();
        let from = pos.square(mv.from());
        if from.is_empty() {
            return true;
        }
        let target = pos.square(mv.to());
        if !target.is_empty() && v.pieces[target.side as usize][target.kind as usize].royal {
            return false;
        }
        let mover_is_king = v.pieces[from.side as usize][from.kind as usize].royal;
        if !target.is_empty() && self.is_queen(target) && !mover_is_king {
            return false;
        }
        if self.is_queen(from) && self.is_rook(target) {
            return false;
        }
        if self.queen_has_capture(pos) && (!self.is_queen(from) || target.is_empty()) {
            return false;
        }
        true
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        if let Some(win) = self.terminal_win(pos) {
            return Some(win);
        }
        if pos.halfmove as u32 >= self.inner.max_halfmoves() {
            return Some(Outcome::Draw(DrawReason::FiftyMove));
        }
        if pos.repetitions() >= 2 {
            return Some(Outcome::Draw(DrawReason::Repetition));
        }
        let mut copy = pos.clone();
        if !movegen::has_legal_move(&mut copy, self) {
            return Some(Outcome::Draw(DrawReason::Stalemate));
        }
        None
    }
}
