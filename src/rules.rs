//! The rule layer: anything that is not "just another piece" lives here.
//!
//! A [`GameRules`] is a variant plus a handful of hooks. The search only ever sees the trait, so
//! custom rules (promotion zones, date-dependent capture rules, alternate win conditions) need no
//! changes anywhere else.

use crate::board::{Move, Position, Sq};
use crate::movegen;
use crate::piece::Side;
use crate::variant::{self, Variant};

/// Why a game was drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrawReason {
    Stalemate,
    FiftyMove,
    Repetition,
}

/// Why a side won.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WinReason {
    Checkmate,
    KingCaptured,
    QueenCaptured,
    Extinction,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Win { winner: Side, reason: WinReason },
    Draw(DrawReason),
}

/// A variant plus its rule hooks. Rules are immutable during a search, so they are shared
/// across parallel match games by reference.
pub trait GameRules: Sync {
    fn name(&self) -> &str;
    fn variant(&self) -> &Variant;
    fn start_fen(&self) -> &str;

    /// Extra legality filter, applied to every pseudo-legal move before it is tested for check.
    fn move_allowed(&self, _pos: &Position, _mv: Move) -> bool {
        true
    }

    /// Does this variant use check and checkmate? A variant with an invulnerable royal
    /// piece returns false, so moves into attack and the check-dependent search guards do
    /// not apply. The rule layer still decides its own wins and draws through `outcome`.
    fn checks_apply(&self) -> bool {
        true
    }

    /// Static score from the side to move's point of view. The default is the normal
    /// variant-blind evaluator; a rules set may override it for a variant-specific score.
    fn evaluate(&self, pos: &Position) -> i32 {
        crate::eval::evaluate(pos, self.variant())
    }

    /// A terminal score for a variant with its own win condition. `None` means the search
    /// should continue normally; the default keeps ordinary search unchanged.
    fn terminal_score(&self, _pos: &Position, _ply: usize) -> Option<i32> {
        None
    }

    /// May the search pass its turn (a null move)? False for a variant where having to move
    /// can be a disadvantage (zugzwang), where a pass would mislead the search. The search
    /// still refuses a pass in check, in the mate window, at shallow depth and with only
    /// pawns and royals left; this hook is the variant-level guard.
    fn allows_null_move(&self) -> bool {
        true
    }

    /// Promotion choices (kind ids in the mover's table) for a move landing on `to`.
    fn promotions(&self, _pos: &Position, _from: Sq, _to: Sq) -> Vec<u8> {
        Vec::new()
    }

    /// May `side` drop a held piece of `kind` on the empty square `to`? The default applies
    /// the common hand rules: only a drops variant has hands, royal pieces never go back, and
    /// a pawn may not be dropped on either back rank. A variant with different pocket rules
    /// overrides this.
    fn drop_allowed(&self, pos: &Position, kind: u8, to: Sq) -> bool {
        let v = self.variant();
        if !v.drops || kind == 0 || pos.hand_count(pos.turn, kind) == 0 {
            return false;
        }
        if !pos.square(to).is_empty() {
            return false;
        }
        let Some(spec) = v.pieces[pos.turn.idx()].get(kind as usize) else {
            return false;
        };
        if spec.royal {
            return false;
        }
        if v.pawn_kinds[pos.turn.idx()] == Some(kind) {
            let y = pos.geom.y(to);
            if y == 0 || y == v.height - 1 {
                return false;
            }
        }
        true
    }

    /// Rule-specific moves the piece atoms cannot express, such as a [`Move::state_change`]
    /// (a bishop absolving a piece in place, an in-place upgrade). They are filtered for
    /// legality like every other move.
    fn extra_moves(&self, _pos: &Position, _out: &mut Vec<Move>) {}

    /// Halfmove clock at which the game is drawn.
    fn max_halfmoves(&self) -> u32 {
        100
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome>;

    fn position(&self, fen: &str) -> Result<Position, String> {
        Position::from_fen(fen, self.variant())
    }

    fn start_position(&self) -> Position {
        Position::from_fen(self.start_fen(), self.variant()).unwrap_or_else(|e| {
            panic!(
                "variant {:?} has an invalid start position: {e}",
                self.name()
            )
        })
    }
}

/// Checkmate, stalemate, royal capture, repetition and the halfmove rule.
pub fn default_outcome(pos: &Position, rules: &dyn GameRules) -> Option<Outcome> {
    let v = rules.variant();
    for side in Side::ALL {
        let had_royal = v.pieces[side.idx()].iter().any(|p| p.royal);
        if had_royal && !pos.has_royal(side) {
            return Some(Outcome::Win {
                winner: side.flip(),
                reason: WinReason::KingCaptured,
            });
        }
    }
    if pos.halfmove as u32 >= rules.max_halfmoves() {
        return Some(Outcome::Draw(DrawReason::FiftyMove));
    }
    if pos.repetitions() >= 2 {
        return Some(Outcome::Draw(DrawReason::Repetition));
    }

    let mut copy = pos.clone();
    if !movegen::has_legal_move(&mut copy, rules) {
        return if movegen::in_check(pos, pos.turn, v) {
            Some(Outcome::Win {
                winner: pos.turn.flip(),
                reason: WinReason::Checkmate,
            })
        } else {
            Some(Outcome::Draw(DrawReason::Stalemate))
        };
    }
    None
}

/// Data-driven rules: a variant, a start position, promotion symbols and optional pawn behaviour.
pub struct StandardRules {
    variant: Variant,
    fen: String,
    promo_syms: Vec<char>,
    max_halfmoves: u32,
}

impl StandardRules {
    pub fn new(
        variant: Variant,
        start_fen: &str,
        promo_syms: impl Into<Vec<char>>,
    ) -> StandardRules {
        StandardRules {
            variant,
            fen: start_fen.to_string(),
            promo_syms: promo_syms.into(),
            max_halfmoves: 100,
        }
    }

    /// Override the halfmove limit used by the draw rule.
    pub fn with_max_halfmoves(mut self, max_halfmoves: u32) -> StandardRules {
        self.max_halfmoves = max_halfmoves;
        self
    }
}

impl GameRules for StandardRules {
    fn name(&self) -> &str {
        &self.variant.name
    }

    fn variant(&self) -> &Variant {
        &self.variant
    }

    fn start_fen(&self) -> &str {
        &self.fen
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        let side = pos.turn;
        let piece = pos.square(from);
        if piece.is_empty() || self.variant.pawn_kinds[side.idx()] != Some(piece.kind) {
            return Vec::new();
        }
        // Pawns promote on the *opponent's* back rank.
        let promo_rank = side.flip().back_rank(self.variant.height);
        if pos.geom.y(to) != promo_rank {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &sym in &self.promo_syms {
            if let Some(kind) = self.variant.find_kind(side, sym) {
                if kind != piece.kind
                    && !out.contains(&kind)
                    && !self.variant.piece(side, kind).royal
                {
                    out.push(kind);
                }
            }
        }
        out
    }

    fn max_halfmoves(&self) -> u32 {
        self.max_halfmoves
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        default_outcome(pos, self)
    }
}

pub const ORTHODOX_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
pub const CAPABLANCA_FEN: &str =
    "rnabqkbanr/pppppppppp/10/10/10/10/PPPPPPPPPP/RNABQKBANR w KQkq - 0 1";
pub const PETIT_FEN: &str = "rnbqk/ppppp/5/PPPPP/RNBQK w - - 0 1";
pub const CANNONS_FEN: &str = "rcbqkbcr/pppppppp/8/8/8/8/PPPPPPPP/RCBQKBCR w KQkq - 0 1";
pub const MAHARAJA_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/8/4M3 w - - 0 1";
pub const CRAZYHOUSE_FEN: &str = ORTHODOX_FEN;

/// Every built-in rule set, freshly built (variants are cheap data).
pub fn builtins() -> Vec<Box<dyn GameRules>> {
    vec![
        Box::new(StandardRules::new(
            variant::orthodox(),
            ORTHODOX_FEN,
            vec!['q', 'r', 'b', 'n'],
        )),
        Box::new(StandardRules::new(
            variant::capablanca(),
            CAPABLANCA_FEN,
            vec!['q', 'r', 'b', 'n', 'a', 'c'],
        )),
        Box::new(StandardRules::new(
            variant::petit(),
            PETIT_FEN,
            vec!['q', 'r', 'b', 'n'],
        )),
        Box::new(StandardRules::new(
            variant::cannons(),
            CANNONS_FEN,
            vec!['q', 'r', 'b', 'n', 'c'],
        )),
        Box::new(StandardRules::new(
            variant::maharaja(),
            MAHARAJA_FEN,
            vec!['q'],
        )),
        Box::new(crate::predator::PredatorRules::new()),
        Box::new(crate::remorse::RemorseRules::new()),
        Box::new(StandardRules::new(
            variant::crazyhouse(),
            CRAZYHOUSE_FEN,
            vec!['q', 'r', 'b', 'n'],
        )),
    ]
}

pub fn find(name: &str) -> Option<Box<dyn GameRules>> {
    builtins().into_iter().find(|r| r.name() == name)
}
