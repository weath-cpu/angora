//! Remorse: orthodox chess where capturing leaves a piece too guilty to capture again.
//!
//! Rules, as implemented:
//! - A piece that captures becomes *guilty*: it may still move and still gives check, but
//!   every capture it makes would be illegal until it is absolved.
//! - A guilt-free bishop absolves the guilty pieces on the eight adjacent squares by
//!   spending its move in place (a state-change move). This is the bishop's action for the
//!   turn; the rest of the army is not frozen.
//! - A guilty bishop cannot move at all. It absolves itself with a state change on its own
//!   square, which likewise costs the turn.
//!
//! None of the mechanism is Remorse-specific: the engine has a per-piece state byte
//! ([`crate::board::Piece::state`]), a variant-level `capture_state` and a generic
//! [`Move::state_change`]. This module only names `GUILTY` and supplies the rules; another
//! variant can mark captures with any other state value and move them with the same pieces.

use crate::board::{Move, Piece, Position, STATE_CLEAN};
use crate::piece::Side;
use crate::rules::{self, GameRules, Outcome, StandardRules};
use crate::variant::Variant;

const PROMOTIONS: [char; 4] = ['q', 'r', 'b', 'n'];

/// Remorse's rule state: the piece has captured and may not capture again until absolved.
pub const GUILTY: u8 = 1;

/// Remorse's rules on the orthodox 8x8 army.
pub struct RemorseRules {
    inner: StandardRules,
}

impl RemorseRules {
    pub fn new() -> RemorseRules {
        let mut variant = crate::variant::orthodox();
        variant.name = "remorse".to_string();
        variant.capture_state = Some(GUILTY);
        RemorseRules {
            inner: StandardRules::new(variant, rules::ORTHODOX_FEN, PROMOTIONS),
        }
    }

    fn bishop_kind(&self, side: Side) -> Option<u8> {
        self.variant().find_kind(side, 'b')
    }

    fn is_bishop(&self, piece: Piece) -> bool {
        Some(piece.kind) == self.bishop_kind(piece.side())
    }

    fn adjacent(pos: &Position, a: crate::Sq, b: crate::Sq) -> bool {
        let (ax, ay) = pos.geom.xy(a);
        let (bx, by) = pos.geom.xy(b);
        let dx = ax.abs_diff(bx);
        let dy = ay.abs_diff(by);
        a != b && dx <= 1 && dy <= 1
    }
}

impl Default for RemorseRules {
    fn default() -> Self {
        Self::new()
    }
}

impl GameRules for RemorseRules {
    fn name(&self) -> &str {
        "remorse"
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

    fn move_allowed(&self, pos: &Position, mv: Move) -> bool {
        if mv.is_state_change() {
            // Absolution is the only state change this variant allows: guilt to clean.
            if mv.new_state() != STATE_CLEAN {
                return false;
            }
            let from = mv.from();
            let to = mv.to();
            let bishop = pos.square(from);
            if !self.is_bishop(bishop) {
                return false;
            }
            if bishop.state == GUILTY {
                // A guilty bishop may only spend the turn absolving itself.
                return from == to;
            }
            let target = pos.square(to);
            !target.is_empty()
                && target.side == bishop.side
                && target.state == GUILTY
                && Self::adjacent(pos, from, to)
        } else {
            let mover = pos.square(mv.from());
            if mover.state == GUILTY {
                // Guilty bishops are stuck; guilty pieces may not capture.
                if self.is_bishop(mover) {
                    return false;
                }
                // A capture, including en passant, which lands on an empty square.
                if mv.is_en_passant() || !pos.square(mv.to()).is_empty() {
                    return false;
                }
            }
            true
        }
    }

    fn extra_moves(&self, pos: &Position, out: &mut Vec<Move>) {
        let side = pos.turn;
        let Some(bishop) = self.bishop_kind(side) else {
            return;
        };
        for &sq in pos.piece_squares(side) {
            let piece = pos.square(sq);
            if piece.kind != bishop {
                continue;
            }
            if piece.state == GUILTY {
                out.push(Move::state_change(sq, sq, STATE_CLEAN));
                continue;
            }
            let (x, y) = pos.geom.xy(sq);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let Some(to) = pos.geom.sq_on(x as i32 + dx, y as i32 + dy) else {
                        continue;
                    };
                    let target = pos.square(to);
                    if !target.is_empty() && target.side() == side && target.state == GUILTY {
                        out.push(Move::state_change(sq, to, STATE_CLEAN));
                    }
                }
            }
        }
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        rules::default_outcome(pos, self)
    }
}
