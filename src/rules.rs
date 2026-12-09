//! The rule layer: anything that is not "just another piece" lives here.
//!
//! A [`GameRules`] is a variant plus a handful of hooks. The search only ever sees the trait, so
//! custom rules (promotion zones, date-dependent capture rules, alternate win conditions) need no
//! changes anywhere else.

use crate::board::{Geometry, Move, Position, Sq};
use crate::eval::{EvalWeights, PlayWeights};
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
    /// A royal piece reached the middle of the board (King of the Hill).
    Center,
    /// A side gave check the number of times the variant requires (three-check).
    ThreeCheck,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Win { winner: Side, reason: WinReason },
    Draw(DrawReason),
}

/// A variant plus its rule hooks. Rules are immutable during a search, so they are shared
/// across parallel match games by reference.
pub trait GameRules: Sync + Send {
    fn name(&self) -> &str;
    fn variant(&self) -> &Variant;
    fn start_fen(&self) -> &str;

    /// Extra legality filter, applied to every pseudo-legal move before it is tested for check.
    fn move_allowed(&self, _pos: &Position, _mv: Move) -> bool {
        true
    }

    /// The variant, mutably: the one hook a rule set needs so the default
    /// [`set_weights`](GameRules::set_weights) can store a new weight set.
    fn variant_mut(&mut self) -> &mut Variant;

    /// Replace the evaluation and play weights. The rules do not change: this is how a tuner
    /// or a test compares two weight sets on one variant, and the search reads them back
    /// through `variant()`. The default writes them into the variant, so a wrapper only has to
    /// expose `variant_mut` and no rule set can silently ignore them.
    fn set_weights(&mut self, eval: EvalWeights, play: PlayWeights) {
        let variant = self.variant_mut();
        variant.weights = eval;
        variant.play = play;
    }

    /// Replace the per-piece weights. The vectors are aligned with `Variant::pieces` and are
    /// empty when a side has no piece weights. The default writes them into the variant, like
    /// [`set_weights`](GameRules::set_weights), so every rule set reads the same tables.
    fn set_piece_weights(&mut self, eval: [Vec<i32>; 2], play: [Vec<i32>; 2]) {
        let variant = self.variant_mut();
        variant.eval_piece_delta = eval;
        variant.play_piece_bonus = play;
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

    /// Should node counting stop at a position where a royal piece is missing? A reference
    /// engine does that for atomic chess, where an explosion that destroys a king ends the
    /// game; the pawn-only reference positions of other variants are counted as they stand.
    fn perft_stops_without_royal(&self) -> bool {
        false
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

    fn variant_mut(&mut self) -> &mut Variant {
        &mut self.variant
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        default_outcome(pos, self)
    }
}

/// The squares at the middle of the board: the two central files and ranks on an even
/// dimension, the single middle one on an odd dimension.
pub fn center_squares(geom: Geometry) -> Vec<Sq> {
    fn axis(n: u8) -> Vec<u8> {
        if n.is_multiple_of(2) {
            vec![n / 2 - 1, n / 2]
        } else {
            vec![n / 2]
        }
    }
    let (xs, ys) = (axis(geom.w), axis(geom.h));
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for y in ys {
        for &x in &xs {
            out.push(geom.sq(x, y));
        }
    }
    out
}

/// King of the Hill: orthodox chess plus "a royal piece standing on a central square wins".
/// Every other rule, including promotion and the halfmove draw, is the orthodox one, so the
/// variant differs only in its name and its `outcome`.
pub struct KingOfTheHillRules {
    inner: StandardRules,
}

impl KingOfTheHillRules {
    pub fn new() -> KingOfTheHillRules {
        KingOfTheHillRules {
            inner: StandardRules::new(
                variant::king_of_the_hill(),
                ORTHODOX_FEN,
                vec!['q', 'r', 'b', 'n'],
            ),
        }
    }
}

impl Default for KingOfTheHillRules {
    fn default() -> KingOfTheHillRules {
        KingOfTheHillRules::new()
    }
}

impl GameRules for KingOfTheHillRules {
    fn name(&self) -> &str {
        &self.inner.variant().name
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn max_halfmoves(&self) -> u32 {
        self.inner.max_halfmoves()
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        let center = center_squares(pos.geom);
        let arrived: Vec<Side> = Side::ALL
            .iter()
            .copied()
            .filter(|&side| pos.royal_squares(side).iter().any(|sq| center.contains(sq)))
            .collect();
        match arrived.as_slice() {
            [] => self.inner.outcome(pos),
            [side] => Some(Outcome::Win {
                winner: *side,
                reason: WinReason::Center,
            }),
            // Only a hand-written FEN can put both royals in the middle at once; the side that
            // moved last arrived last, so it is the one that won.
            _ => Some(Outcome::Win {
                winner: pos.turn.flip(),
                reason: WinReason::Center,
            }),
        }
    }
}

/// Atomic chess: orthodox chess where every capture explodes. Kings can never capture (the
/// explosion would take them too), a capture that would destroy the mover's own king is
/// illegal, and check still applies: a king may not be left in check. The one exception is a
/// capture that explodes the enemy king, which wins on the spot even while the mover's own
/// king is attacked, because a lost king cannot answer a check. A side with no legal move is
/// mated when it is in check and stalemated for a draw when it is not.
pub struct AtomicRules {
    inner: StandardRules,
}

impl AtomicRules {
    pub fn new() -> AtomicRules {
        AtomicRules {
            inner: StandardRules::new(variant::atomic(), ORTHODOX_FEN, vec!['q', 'r', 'b', 'n']),
        }
    }
}

impl Default for AtomicRules {
    fn default() -> AtomicRules {
        AtomicRules::new()
    }
}

impl GameRules for AtomicRules {
    fn name(&self) -> &str {
        &self.inner.variant().name
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn max_halfmoves(&self) -> u32 {
        self.inner.max_halfmoves()
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    /// A king that has exploded ended the game, so nothing beyond that position counts.
    fn perft_stops_without_royal(&self) -> bool {
        true
    }

    fn move_allowed(&self, pos: &Position, mv: Move) -> bool {
        let captures = !mv.is_state_change()
            && !mv.is_castle()
            && !mv.is_drop()
            && (mv.is_en_passant() || !pos.square(mv.to()).is_empty());
        if !captures {
            return true;
        }
        let v = self.inner.variant();
        let mover = pos.square(mv.from());
        if mover.is_empty() || v.piece(pos.turn, mover.kind).royal {
            // A capturing king would explode together with its victim.
            return false;
        }
        // No capture may explode the mover's own royals: the blast reaches a king next to
        // the capture just as readily as it reaches the enemy's.
        pos.geom.neighbours(mv.to()).all(|sq| {
            let piece = pos.square(sq);
            piece.is_empty() || piece.side != pos.turn as u8 || !v.piece(pos.turn, piece.kind).royal
        })
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        default_outcome(pos, self)
    }
}

/// Duck chess: orthodox chess with a duck. A turn is a piece move followed by a duck
/// placement; the duck blocks every piece and can never be captured.
pub struct DuckRules {
    inner: StandardRules,
}

impl DuckRules {
    pub fn new() -> DuckRules {
        DuckRules {
            inner: StandardRules::new(
                variant::duck_chess(),
                ORTHODOX_FEN,
                vec!['q', 'r', 'b', 'n'],
            ),
        }
    }

    /// Is `mv` a duck placement (either the first drop or a move of the duck itself)?
    fn is_duck_move(&self, pos: &Position, mv: Move) -> bool {
        let Some(duck) = self.inner.variant().duck_kind else {
            return false;
        };
        if mv.is_state_change() || mv.is_castle() {
            return false;
        }
        if mv.is_drop() {
            return mv.aux() == duck;
        }
        pos.square(mv.from()).kind == duck
    }
}

impl Default for DuckRules {
    fn default() -> DuckRules {
        DuckRules::new()
    }
}

impl GameRules for DuckRules {
    fn name(&self) -> &str {
        &self.inner.variant().name
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn max_halfmoves(&self) -> u32 {
        self.inner.max_halfmoves()
    }

    /// A pass would skip the duck placement and leave the phase machine out of step.
    fn allows_null_move(&self) -> bool {
        false
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    /// The duck's only "movement": after the piece move, place it on any empty square. A
    /// piece has no atoms for this, so the rule layer generates it.
    fn extra_moves(&self, pos: &Position, out: &mut Vec<Move>) {
        let Some(duck) = self.inner.variant().duck_kind else {
            return;
        };
        if !pos.duck_pending {
            return;
        }
        // The duck keeps the colour of whoever placed it last, which is not necessarily the
        // side to move now, so look in both armies.
        let existing = Side::ALL
            .iter()
            .flat_map(|side| pos.piece_squares(*side))
            .copied()
            .find(|&sq| pos.square(sq).kind == duck);
        for sq in 0..pos.geom.size() {
            let to = sq as Sq;
            if !pos.square(to).is_empty() {
                continue;
            }
            match existing {
                // After the first placement the duck is a piece that changes square.
                Some(from) => out.push(Move::normal(from, to)),
                None => out.push(Move::drop(duck, to)),
            }
        }
    }

    fn move_allowed(&self, pos: &Position, mv: Move) -> bool {
        let Some(duck) = self.inner.variant().duck_kind else {
            return true;
        };
        let duck_move = self.is_duck_move(pos, mv);
        if pos.duck_pending {
            // While the duck is owed, nothing else may move, and the duck itself may only
            // land on an empty square (it is a blocker, not a capturing piece).
            return duck_move && pos.square(mv.to()).is_empty();
        }
        if duck_move {
            // And the duck only moves when it is owed.
            return false;
        }
        // The duck blocks a square but can never be captured.
        !mv.is_drop() && pos.square(mv.to()).kind != duck
    }

    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        // A turn is a piece move and then a placement, but checkmate is decided by the piece
        // move alone: the placement cannot rescue a king that is already mated, so a mating
        // move ends the game before the duck is placed.
        if pos.duck_pending {
            let mut defender = pos.clone();
            defender.duck_pending = false;
            defender.turn = pos.turn.flip();
            if movegen::in_check(&defender, defender.turn, self.variant())
                && !movegen::has_legal_move(&mut defender, self)
            {
                return Some(Outcome::Win {
                    winner: pos.turn,
                    reason: WinReason::Checkmate,
                });
            }
        }
        default_outcome(pos, self)
    }
}

/// Three-check: orthodox chess where a side wins by giving check three times. The count is
/// position state, added by `Position::make` for a variant whose `checks_to_win` is set, so the
/// rules only have to read it and end the game.
pub struct ThreeCheckRules {
    inner: StandardRules,
}

impl ThreeCheckRules {
    pub fn new() -> ThreeCheckRules {
        ThreeCheckRules {
            inner: StandardRules::new(
                variant::three_check(),
                ORTHODOX_FEN,
                vec!['q', 'r', 'b', 'n'],
            ),
        }
    }
}

impl Default for ThreeCheckRules {
    fn default() -> ThreeCheckRules {
        ThreeCheckRules::new()
    }
}

impl GameRules for ThreeCheckRules {
    fn name(&self) -> &str {
        &self.inner.variant().name
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn max_halfmoves(&self) -> u32 {
        self.inner.max_halfmoves()
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    /// A count that reached the target wins at once, before the ordinary outcomes: when the
    /// third check is also mate the winner is the same side, and the count is what won.
    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        let target = self.inner.variant().checks_to_win.unwrap_or(3);
        for side in Side::ALL {
            if pos.checks(side) >= target {
                return Some(Outcome::Win {
                    winner: side,
                    reason: WinReason::ThreeCheck,
                });
            }
        }
        default_outcome(pos, self)
    }
}

/// Horde chess: four ranks of white pawns plus b5, c5, f5 and g5 — thirty-six in all — against
/// Black's ordinary army. White has no king, and only Black has castling rights.
pub const HORDE_FEN: &str =
    "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
/// Chess960 start: `rnbbqknr` with both rooks able to castle from a and h.
pub const CHESS960_FEN: &str = "rnbbqknr/pppppppp/8/8/8/8/PPPPPPPP/RNBBQKNR w KQkq - 0 1";

/// Horde chess: thirty-six white pawns and no white king against the ordinary black army.
///
/// `default_outcome` cannot end this game by a royal capture, because the horde has no royal:
/// Black wins the instant the last horde piece is gone, including a promoted one, and White
/// wins by the ordinary checkmate. A horde side with a legal move but no way to hold the game
/// is still stalemated into a draw by the default rules.
pub struct HordeRules {
    inner: StandardRules,
}

impl HordeRules {
    pub fn new() -> HordeRules {
        HordeRules {
            inner: StandardRules::new(variant::horde(), HORDE_FEN, vec!['q', 'r', 'b', 'n']),
        }
    }
}

impl Default for HordeRules {
    fn default() -> HordeRules {
        HordeRules::new()
    }
}

impl GameRules for HordeRules {
    fn name(&self) -> &str {
        &self.inner.variant().name
    }

    fn variant(&self) -> &Variant {
        self.inner.variant()
    }

    fn start_fen(&self) -> &str {
        self.inner.start_fen()
    }

    fn promotions(&self, pos: &Position, from: Sq, to: Sq) -> Vec<u8> {
        self.inner.promotions(pos, from, to)
    }

    fn max_halfmoves(&self) -> u32 {
        self.inner.max_halfmoves()
    }

    fn variant_mut(&mut self) -> &mut Variant {
        self.inner.variant_mut()
    }

    /// Extermination: the horde loses when its last piece is captured, and wins by mating the
    /// black king. Both are checked before the ordinary outcomes so a mate on the same ply as
    /// the last capture is not lost to a stalemate.
    fn outcome(&self, pos: &Position) -> Option<Outcome> {
        if pos.piece_squares(Side::White).is_empty() {
            return Some(Outcome::Win {
                winner: Side::Black,
                reason: WinReason::Extinction,
            });
        }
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
        Box::new(KingOfTheHillRules::new()),
        Box::new(AtomicRules::new()),
        Box::new(DuckRules::new()),
        Box::new(ThreeCheckRules::new()),
        Box::new(HordeRules::new()),
        Box::new(StandardRules::new(
            variant::chess960(),
            CHESS960_FEN,
            vec!['q', 'r', 'b', 'n'],
        )),
        Box::new(StandardRules::new(
            variant::berolina(),
            ORTHODOX_FEN,
            vec!['q', 'r', 'b', 'n'],
        )),
        Box::new(crate::antichess::AntichessRules::new()),
    ]
}

pub fn find(name: &str) -> Option<Box<dyn GameRules>> {
    builtins().into_iter().find(|r| r.name() == name)
}
