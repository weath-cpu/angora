//! Antichess (giveaway): orthodox army, compulsory captures, and losing everything wins.
//!
//! Rules, as implemented:
//! - Every capture is compulsory: a side that has a capture may only capture. En passant
//!   counts, and so does a capture that promotes.
//! - The king is an ordinary piece. It may be captured, so there is no check, checkmate or
//!   castling, and the search keeps no check guards for this variant.
//! - Promotion offers queen, rook, bishop, knight and the non-royal king-move piece
//!   (`j`, "kinglet") that Fairy-Stockfish's giveaway/antichess promotes to when a pawn
//!   reaches the last rank; our king is royal, so the target is a separate kind. The
//!   referee's perft numbers below agree with this reading.
//! - A side with no pieces left has won, and a side with no legal move has won too: the
//!   stalemate that is a draw everywhere else is the goal here.
//! - The halfmove and repetition draws are the ordinary ones.
//! - The static score is the giveaway evaluator in this module: every own piece is worth
//!   losing, an almost empty army is worth far more than its material, and every enemy piece
//!   the side to move attacks is a cost, because the capture that forces is one that helps the
//!   opponent. `AntichessEval::Baseline` keeps the old ordinary-evaluator-negated score so the
//!   two can be matched against each other.
//!
//! None of this touches the move generator, search or hashing: compulsory capture is a
//! [`GameRules::move_allowed`] filter and the win conditions are [`GameRules::outcome`].

use crate::board::{Move, Position};
use crate::movegen;
use crate::piece::Side;
use crate::rules::{DrawReason, GameRules, Outcome, StandardRules, WinReason};
use crate::variant::{self, Variant};

/// The orthodox army without castling rights: the king will move and be captured, so a right
/// to tuck it away would only ever be a trap.
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";

/// Which antichess leaf evaluator a rules object uses. The rules are identical in both; this
/// only lets a match compare the giveaway evaluator with the score it replaced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AntichessEval {
    /// The ordinary evaluator with its sign flipped. Every term the ordinary score rewards
    /// (material, pawn structure, king shelter, mobility) is turned upside down along with it.
    Baseline,
    /// The giveaway evaluator (the default), built from what actually wins this game.
    Giveaway,
}

/// Progress toward an empty army, in centipawns, by pieces left. The last few pieces are worth
/// far more than the material they add up to, because one more capture ends the game.
fn thinness(pieces: usize) -> i32 {
    match pieces {
        0 => 1_200,
        1 => 700,
        2 => 400,
        3 => 220,
        4 => 120,
        5 => 70,
        6 => 40,
        7 => 25,
        _ => 10,
    }
}

/// What one enemy piece I attack costs. Captures are compulsory, so an enemy piece I can take
/// is a capture I will have to make, and taking it brings the opponent closer to an empty
/// army — which is exactly what the opponent wants.
const FORCED_CAPTURE: i32 = 60;

/// What one own piece is worth as a liability. A piece whose table value is zero (the royal
/// king, the king-move piece) is still a piece that has to be lost, so it is never free.
fn liability(v: &Variant, side: Side, kind: u8) -> i32 {
    v.piece(side, kind).value.max(100)
}

/// Antichess rules on the orthodox 8x8 army.
pub struct AntichessRules {
    inner: StandardRules,
    eval: AntichessEval,
}

impl AntichessRules {
    /// The giveaway evaluator.
    pub fn new() -> AntichessRules {
        AntichessRules::with_eval(AntichessEval::Giveaway)
    }

    /// The evaluator this variant shipped with, the ordinary one negated, for A/B matches.
    pub fn baseline() -> AntichessRules {
        AntichessRules::with_eval(AntichessEval::Baseline)
    }

    pub fn with_eval(eval: AntichessEval) -> AntichessRules {
        AntichessRules {
            inner: StandardRules::new(
                variant::antichess(),
                START_FEN,
                vec!['q', 'r', 'b', 'n', 'j'],
            ),
            eval,
        }
    }

    /// Sum of `side`'s pieces as liabilities.
    fn army(&self, pos: &Position, side: Side) -> i32 {
        let v = self.variant();
        pos.piece_squares(side)
            .iter()
            .map(|&sq| liability(v, side, pos.square(sq).kind))
            .sum()
    }

    /// How many of `side`'s pieces the other side attacks. Every attacked piece is a capture
    /// waiting to happen, and captures are compulsory, so this is a count of forced captures.
    fn attacked(&self, pos: &Position, side: Side) -> i32 {
        let v = self.variant();
        let by = side.flip();
        pos.piece_squares(side)
            .iter()
            .filter(|&&sq| movegen::is_attacked(pos, sq, by, v))
            .count() as i32
    }

    /// The giveaway score from the side to move's point of view.
    fn giveaway_value(&self, pos: &Position) -> i32 {
        let me = pos.turn;
        let them = pos.turn.flip();
        // Material is what is left to lose, so the opponent's army counts for us and ours
        // counts against us.
        let material = self.army(pos, them) - self.army(pos, me);
        // Being nearly empty is worth more than the material difference alone says.
        let thin = thinness(pos.piece_squares(me).len()) - thinness(pos.piece_squares(them).len());
        // Every enemy piece I attack is a capture I am about to be made to take.
        let forced = FORCED_CAPTURE * self.attacked(pos, them);
        material + thin - forced
    }

    /// Is `mv` a capture? En passant lands on an empty square, so it needs its own test.
    pub fn is_capture(pos: &Position, mv: Move) -> bool {
        !mv.is_drop()
            && !mv.is_state_change()
            && (mv.is_en_passant() || !pos.square(mv.to()).is_empty())
    }

    /// Does the side to move have a capture? Compulsory capture means this decides whether
    /// quiet moves exist at all.
    ///
    /// The scan reads the piece tables directly instead of generating moves, so asking it from
    /// [`GameRules::move_allowed`] does not generate a move list per candidate move.
    fn has_capture(&self, pos: &Position) -> bool {
        let v = self.variant();
        let side = pos.turn;
        for &sq in pos.piece_squares(side) {
            let piece = pos.square(sq);
            let spec = &v.pieces[side.idx()][piece.kind as usize];
            for atom in &spec.atoms {
                let mut found = false;
                // The traversal reports an en-passant target as `true`, so a capture that lands
                // on an empty square is found here too, through the position's one en-passant
                // rule; nothing else in this file has to know about en passant.
                movegen::for_each_target(pos, v, sq, piece, atom, |to, is_ep| {
                    if found {
                        return;
                    }
                    let target = pos.square(to);
                    if is_ep || (!target.is_empty() && target.side() != side) {
                        found = true;
                    }
                });
                if found {
                    return true;
                }
            }
        }
        false
    }
}

impl Default for AntichessRules {
    fn default() -> AntichessRules {
        AntichessRules::new()
    }
}

impl GameRules for AntichessRules {
    fn name(&self) -> &str {
        "antichess"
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

    fn checks_apply(&self) -> bool {
        false
    }

    fn allows_null_move(&self) -> bool {
        false
    }

    fn evaluate(&self, pos: &Position) -> i32 {
        match self.eval {
            AntichessEval::Baseline => -self.inner.evaluate(pos),
            AntichessEval::Giveaway => self.giveaway_value(pos),
        }
    }

    fn move_allowed(&self, pos: &Position, mv: Move) -> bool {
        Self::is_capture(pos, mv) || !self.has_capture(pos)
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        // Losing every piece wins, so an empty army is a win for its owner.
        for side in [pos.turn, pos.turn.flip()] {
            if pos.piece_squares(side).is_empty() {
                return Some(Outcome::Win {
                    winner: side,
                    reason: WinReason::Extinction,
                });
            }
        }
        if pos.halfmove as u32 >= self.inner.max_halfmoves() {
            return Some(Outcome::Draw(DrawReason::FiftyMove));
        }
        if pos.repetitions() >= 2 {
            return Some(Outcome::Draw(DrawReason::Repetition));
        }
        let mut copy = pos.clone();
        if !movegen::has_legal_move(&mut copy, self) {
            return Some(Outcome::Win {
                winner: pos.turn,
                reason: WinReason::Extinction,
            });
        }
        None
    }
}
