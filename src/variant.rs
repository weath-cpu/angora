//! Variants: boards, armies, castling geometry and derived piece-square tables.
//!
//! A variant is pure data. Rules that need evaluation hooks live in `crate::rules`; this module
//! supplies the pieces, the board and the special move geometry so every variant shares the same
//! search.

use crate::board::{Geometry, Sq};
use crate::eval::{EvalWeights, PlayWeights};
use crate::piece::{Atom, Cap, PieceSpec, Side};

fn line(geom: Geometry, from: Sq, to: Sq) -> Result<Vec<Sq>, String> {
    let (fx, fy) = geom.xy(from);
    let (tx, ty) = geom.xy(to);
    if fy != ty {
        return Err("castling squares must share a rank".into());
    }
    let (lo, hi) = if fx <= tx { (fx, tx) } else { (tx, fx) };
    Ok((lo..=hi).map(|x| geom.sq(x, fy)).collect())
}

/// One declared castling: king and rook origins/destinations. Paths are derived.
#[derive(Clone, Debug)]
pub struct CastlingSpec {
    pub side: Side,
    pub king_from: Sq,
    pub king_to: Sq,
    pub rook_from: Sq,
    pub rook_to: Sq,
    /// Squares that must be empty for the castling to happen (excluding the two origins).
    pub clean: Vec<Sq>,
    /// Squares the king occupies or crosses, all of which must be unattacked.
    pub safe: Vec<Sq>,
}

impl CastlingSpec {
    pub fn new(
        side: Side,
        geom: Geometry,
        king_from: Sq,
        king_to: Sq,
        rook_from: Sq,
        rook_to: Sq,
    ) -> Result<CastlingSpec, String> {
        if king_from == rook_from {
            return Err("castling king and rook cannot start on the same square".into());
        }
        if king_to == rook_to {
            return Err("castling king and rook cannot end on the same square".into());
        }
        if geom.x(king_from) == geom.x(rook_from) {
            return Err("castling king and rook must start on different files".into());
        }
        let king_path = line(geom, king_from, king_to)?;
        let rook_path = line(geom, rook_from, rook_to)?;
        let mut clean: Vec<Sq> = king_path.iter().chain(rook_path.iter()).copied().collect();
        clean.retain(|s| *s != king_from && *s != rook_from);
        clean.sort_unstable();
        clean.dedup();
        Ok(CastlingSpec {
            side,
            king_from,
            king_to,
            rook_from,
            rook_to,
            clean,
            safe: king_path,
        })
    }

    /// Is the rook on the queen's side of the king? This is the SAN/FEN side of a castle,
    /// independent of whether the king itself moves left or right (as it can in Chess960).
    pub fn is_queenside(&self, geom: &Geometry) -> bool {
        geom.x(self.rook_from) < geom.x(self.king_from)
    }
}

/// A complete game description.
#[derive(Clone, Debug)]
pub struct Variant {
    pub name: String,
    pub width: u8,
    pub height: u8,
    /// Piece tables per side. Index `0` is always the empty placeholder, `kind == 0` means empty.
    pub pieces: [Vec<PieceSpec>; 2],
    pub castlings: Vec<CastlingSpec>,
    /// Which kind behaves like a pawn (double push, en passant) per side.
    pub pawn_kinds: [Option<u8>; 2],
    /// Rank a side's pawns start on, used for the optional double push.
    pub pawn_start_rows: [u8; 2],
    pub double_push: bool,
    pub en_passant: bool,
    /// Ranks (a bitmask over rank indices) from which each side's pawns may double-step: one
    /// rank for orthodox chess, and the horde's rank one as well, as the reference rules
    /// allow. The step itself follows the pawn's own quiet atoms, so a Berolina pawn's double
    /// step is diagonal while an orthodox pawn's is straight ahead.
    pub double_push_rows: [u16; 2],
    /// Ranks (a bitmask) on which a double step leaves an en-passant target: the square the
    /// pawn crossed. The reference rules exclude the second rank, where a rank-one horde pawn
    /// crosses and an en-passant capture would be a capture backwards.
    pub en_passant_rows: [u16; 2],
    /// Derived evaluation tables, `pst[side][kind][square]`.
    pub pst: [Vec<Vec<i32>>; 2],
    /// The rule state a capturing piece takes, if the variant marks captures at all. The
    /// engine stores the byte; the rule layer decides what the value means.
    pub capture_state: Option<u8>,
    /// Whether captured pieces go to the capturer's hand and may be dropped later.
    pub drops: bool,
    /// Whether every capture explodes: the capturer and every non-pawn piece around the
    /// capture square are removed too (atomic chess).
    pub explode_captures: bool,
    /// Whether the two kings may stand next to each other, because a king can never capture
    /// (atomic chess: a capturing king would explode itself). A royal attacker is then not an
    /// attack, so touching kings are not in check.
    pub kings_may_touch: bool,
    /// The piece kind of the duck, for a variant whose turn is a piece move followed by a
    /// duck placement (duck chess). The duck is an ordinary piece kind in both armies, so it
    /// blocks squares and hashes like any other piece; it just has no moves of its own.
    pub duck_kind: Option<u8>,
    /// How many checks a side must give to win (three-check), or `None` for a variant where a
    /// check wins nothing. The per-side count lives in `Position`, is hashed and travels in
    /// the FEN, so a position names the whole game state.
    pub checks_to_win: Option<u8>,
    /// Static-evaluation weights. Defaults reproduce the shipped evaluation; a variant file's
    /// `[eval]` section overrides them, so a variant can prefer activity or passed pawns.
    pub weights: EvalWeights,
    /// Play weights: bonuses for the kind of move the engine is about to make, from a variant
    /// file's `[play]` section. They bias the root choice, not the static score; all zero
    /// keeps the shipped play.
    pub play: PlayWeights,
    /// Per-kind evaluation deltas from `[eval.pieces]`, one vector per side aligned with
    /// `pieces`. Empty means no delta; names are resolved when the weights load, so the
    /// evaluator only does an index lookup.
    pub eval_piece_delta: [Vec<i32>; 2],
    /// Per-kind move bonuses from `[play.pieces]`, one vector per side aligned with `pieces`.
    /// Empty means no bonus, which keeps the shipped search on its fast path.
    pub play_piece_bonus: [Vec<i32>; 2],
}

impl Variant {
    pub fn new(
        name: &str,
        width: u8,
        height: u8,
        white: Vec<PieceSpec>,
        black: Vec<PieceSpec>,
    ) -> Variant {
        Geometry::new(width, height).expect("valid board size");
        assert!(
            !white.is_empty() && !black.is_empty(),
            "armies must not be empty"
        );
        assert!(
            white.len() <= 32 && black.len() <= 32,
            "at most 31 piece kinds per side"
        );
        for table in [&white, &black] {
            assert!(
                table[0].atoms.is_empty(),
                "kind 0 must be the empty placeholder"
            );
            let mut syms = Vec::new();
            for spec in table.iter().skip(1) {
                assert!(
                    spec.sym.is_ascii_lowercase(),
                    "pieces need lowercase ASCII symbols"
                );
                assert!(
                    !syms.contains(&spec.sym),
                    "duplicate piece symbol {:?}",
                    spec.sym
                );
                syms.push(spec.sym);
            }
        }
        let mut v = Variant {
            name: name.to_string(),
            width,
            height,
            pieces: [white, black],
            castlings: Vec::new(),
            pawn_kinds: [None, None],
            pawn_start_rows: [1, height.saturating_sub(2)],
            double_push: false,
            en_passant: false,
            double_push_rows: [0, 0],
            en_passant_rows: [1 << 2, 1 << height.saturating_sub(3)],
            pst: [Vec::new(), Vec::new()],
            capture_state: None,
            drops: false,
            explode_captures: false,
            kings_may_touch: false,
            duck_kind: None,
            checks_to_win: None,
            weights: EvalWeights::default(),
            play: PlayWeights::default(),
            eval_piece_delta: [Vec::new(), Vec::new()],
            play_piece_bonus: [Vec::new(), Vec::new()],
        };
        v.pawn_kinds = [v.find_kind(Side::White, 'p'), v.find_kind(Side::Black, 'p')];
        v.rebuild_pst();
        v
    }

    pub fn geom(&self) -> Geometry {
        Geometry::new(self.width, self.height).expect("variant has a valid board")
    }

    /// The kinds that carry `name`, case-insensitively, as `(side index, kind)`.
    pub fn kinds_named(&self, name: &str) -> Vec<(usize, u8)> {
        let mut out = Vec::new();
        for side in Side::ALL {
            let s = side.idx();
            for (kind, spec) in self.pieces[s].iter().enumerate().skip(1) {
                if spec.name.eq_ignore_ascii_case(name) {
                    out.push((s, kind as u8));
                }
            }
        }
        out
    }

    /// Resolve `(name, value)` rows into one per-side, per-kind weight table. This is the only
    /// code that turns piece names into table entries; an empty list gives empty vectors, so a
    /// variant without rows keeps the fast paths.
    ///
    /// A name the variant does not have returns [`UnknownPiece`]; the caller adds its context
    /// (a file line, or the section and variant).
    pub(crate) fn resolve_piece_rows<'a>(
        &self,
        rows: impl IntoIterator<Item = (&'a str, i64)>,
    ) -> Result<PieceWeights, UnknownPiece> {
        self.resolve_piece_rows_on(rows, &[Vec::new(), Vec::new()])
    }

    /// Like [`resolve_piece_rows`](Variant::resolve_piece_rows), but starts from `base` so a
    /// weight set can patch a variant file's rows instead of replacing them. Empty rows return
    /// `base` unchanged.
    pub(crate) fn resolve_piece_rows_on<'a>(
        &self,
        rows: impl IntoIterator<Item = (&'a str, i64)>,
        base: &PieceWeights,
    ) -> Result<PieceWeights, UnknownPiece> {
        let mut rows = rows.into_iter().peekable();
        if rows.peek().is_none() {
            return Ok(base.clone());
        }
        let mut table = [Vec::new(), Vec::new()];
        for side in Side::ALL {
            let s = side.idx();
            table[s] = if base[s].len() == self.pieces[s].len() {
                base[s].clone()
            } else {
                vec![0; self.pieces[s].len()]
            };
        }
        for (row, (name, value)) in rows.enumerate() {
            let kinds = self.kinds_named(name);
            if kinds.is_empty() {
                return Err(UnknownPiece {
                    row,
                    name: name.to_string(),
                });
            }
            for (side, kind) in kinds {
                table[side][kind as usize] = value as i32;
            }
        }
        Ok(table)
    }

    /// The nonzero per-piece weights as names, for `angora weights`. A name shared by both
    /// sides is printed once.
    pub fn named_piece_weights(&self) -> (NamedWeights, NamedWeights) {
        let mut eval = Vec::new();
        let mut play = Vec::new();
        for side in Side::ALL {
            let s = side.idx();
            for (kind, spec) in self.pieces[s].iter().enumerate().skip(1) {
                let value = self.eval_piece_delta[s].get(kind).copied().unwrap_or(0);
                if value != 0 {
                    push_named(&mut eval, &spec.name, value);
                }
                let value = self.play_piece_bonus[s].get(kind).copied().unwrap_or(0);
                if value != 0 {
                    push_named(&mut play, &spec.name, value);
                }
            }
        }
        (eval, play)
    }

    pub fn piece(&self, side: Side, kind: u8) -> &PieceSpec {
        &self.pieces[side.idx()][kind as usize]
    }

    pub fn find_kind(&self, side: Side, sym: char) -> Option<u8> {
        self.pieces[side.idx()]
            .iter()
            .position(|p| p.sym == sym.to_ascii_lowercase())
            .map(|i| i as u8)
    }

    /// Map a FEN character (case selects the side) to a side and kind.
    pub fn char_to_piece(&self, ch: char) -> Option<(Side, u8)> {
        let side = if ch.is_ascii_uppercase() {
            Side::White
        } else {
            Side::Black
        };
        let kind = self.find_kind(side, ch.to_ascii_lowercase())?;
        if kind == 0 {
            None
        } else {
            Some((side, kind))
        }
    }

    pub fn castling_index(&self, side: Side, ordinal: usize) -> Option<usize> {
        self.castlings
            .iter()
            .enumerate()
            .filter(|(_, c)| c.side == side)
            .nth(ordinal)
            .map(|(i, _)| i)
    }

    pub fn with_castling(mut self, spec: CastlingSpec) -> Variant {
        self.castlings.push(spec);
        self
    }

    pub fn with_pawns(mut self, double_push: bool, en_passant: bool) -> Variant {
        self.double_push = double_push;
        self.en_passant = en_passant;
        for side in Side::ALL {
            let row = self.pawn_start_rows[side.idx()];
            self.double_push_rows[side.idx()] = if double_push { 1u16 << row } else { 0 };
        }
        let mut r = self;
        r.rebuild_pst();
        r
    }

    /// Allow (or forbid) the double step from more ranks, as a rank bitmask.
    pub fn with_double_push_rows(mut self, side: Side, rows: u16) -> Variant {
        self.double_push_rows[side.idx()] = rows;
        self
    }

    /// Set the ranks on which a double step leaves an en-passant target, as a rank bitmask.
    pub fn with_en_passant_rows(mut self, side: Side, rows: u16) -> Variant {
        self.en_passant_rows[side.idx()] = rows;
        self
    }

    /// Enable captured-piece hands and drop moves. Existing variants stay unchanged because
    /// the flag defaults to false and their FENs never gain a pocket field.
    pub fn with_drops(mut self) -> Variant {
        self.drops = true;
        self
    }

    /// Turn every capture into an explosion (atomic chess). Non-pawn pieces around the
    /// capture, and the capturer itself, are destroyed.
    /// Kings may stand next to each other: the enemy king is not an attacker (atomic chess).
    pub fn with_touching_kings(mut self) -> Variant {
        self.kings_may_touch = true;
        self
    }

    pub fn with_exploding_captures(mut self) -> Variant {
        self.explode_captures = true;
        self
    }

    /// Add the duck as an immobile, valueless piece in both armies. The rule layer moves it
    /// after every turn; the engine only sees a piece that occupies a square.
    pub fn with_duck(mut self, sym: char) -> Variant {
        let duck = PieceSpec::new(sym, "duck", 0, Vec::new());
        for side in Side::ALL {
            self.pieces[side.idx()].push(duck.clone());
        }
        self.duck_kind = Some((self.pieces[0].len() - 1) as u8);
        self.rebuild_pst();
        self
    }

    fn rebuild_pst(&mut self) {
        let geom = self.geom();
        for side in Side::ALL {
            let s = side.idx();
            let mut table: Vec<Vec<i32>> = Vec::with_capacity(self.pieces[s].len());
            for (kind, spec) in self.pieces[s].iter().enumerate() {
                let mut row = vec![0i32; geom.size()];
                for (sq, cell) in row.iter_mut().enumerate() {
                    let (x, y) = geom.xy(sq as Sq);
                    *cell = pst_value(
                        &geom,
                        spec,
                        side,
                        self.pawn_kinds[s] == Some(kind as u8),
                        x,
                        y,
                    );
                }
                table.push(row);
            }
            self.pst[s] = table;
        }
    }
}

/// A list of named weights, in the order the file gave them.
pub type NamedWeights = Vec<(String, i32)>;

/// One resolved piece-weight table: `[White, Black]`, each indexed by kind.
pub type PieceWeights = [Vec<i32>; 2];

/// A row whose piece name the variant does not have, and its position in the row list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnknownPiece {
    pub(crate) row: usize,
    pub(crate) name: String,
}

/// Add or replace one named weight, matching the name in any case. A zero value is stored
/// like any other; callers that list only nonzero rows test for zero themselves.
pub fn push_named(rows: &mut NamedWeights, name: &str, value: i32) {
    if let Some(row) = rows.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        row.1 = value;
    } else {
        rows.push((name.to_string(), value));
    }
}

fn centrality(geom: &Geometry, x: u8, y: u8) -> i32 {
    let cx = (geom.w as i32 - 1) as f32 / 2.0;
    let cy = (geom.h as i32 - 1) as f32 / 2.0;
    let dx = (x as i32 as f32 - cx).abs();
    let dy = (y as i32 as f32 - cy).abs();
    let dist = dx.max(dy);
    let max = (geom.w.max(geom.h) as f32) / 2.0;
    let c = ((max - dist) / max.max(1.0)) * 10.0;
    c.clamp(0.0, 10.0) as i32
}

fn pst_value(geom: &Geometry, spec: &PieceSpec, side: Side, pawn: bool, x: u8, y: u8) -> i32 {
    let c = centrality(geom, x, y);
    if spec.royal {
        // Prefer the edge and the own half; castling and safety matter more than the centre.
        return -2 * c;
    }
    if pawn {
        let advance = match side {
            Side::White => y as i32,
            Side::Black => (geom.h - 1 - y) as i32,
        };
        return advance * 3 + c;
    }
    if spec.value == 0 {
        return 0;
    }
    let tier = (spec.value / 100).clamp(1, 3);
    c * tier
}

/// Build a black army that mirrors a white army rank-wise.
pub fn mirrored(table: &[PieceSpec]) -> Vec<PieceSpec> {
    table.iter().map(|p| p.mirrored()).collect()
}

/// The `(dx, dy)` directions of a cannon: quiet slide up to the screen, capture over it.
pub fn cannon_atoms() -> Vec<Atom> {
    let dirs = [(1i8, 0i8), (-1, 0), (0, 1), (0, -1)];
    let mut atoms = Vec::new();
    for (dx, dy) in dirs {
        atoms.push(Atom::slide(dx, dy, 0).with_cap(Cap::Not));
        atoms.push(Atom::hop(dx, dy, 0).with_cap(Cap::Only));
    }
    atoms
}

fn empty_placeholder() -> PieceSpec {
    PieceSpec {
        name: "empty".into(),
        sym: ' ',
        value: 0,
        atoms: Vec::new(),
        royal: false,
    }
}

/// The orthodox pawn: steps forward quietly, captures only diagonally.
pub fn pawn_atoms() -> Vec<Atom> {
    vec![
        Atom::leap(0, 1).with_cap(Cap::Not),
        Atom::leap(-1, 1).with_cap(Cap::Only),
        Atom::leap(1, 1).with_cap(Cap::Only),
    ]
}

/// The Berolina pawn: steps diagonally forward quietly, captures one square straight ahead.
/// It is the orthodox pawn with move and capture exchanged, which is the whole variant.
pub fn berolina_atoms() -> Vec<Atom> {
    vec![
        Atom::leap(-1, 1).with_cap(Cap::Not),
        Atom::leap(1, 1).with_cap(Cap::Not),
        Atom::leap(0, 1).with_cap(Cap::Only),
    ]
}

/// The standard army used by orthodox chess, Capablanca and friends.
pub fn orthodox_army() -> Vec<PieceSpec> {
    vec![
        empty_placeholder(),
        PieceSpec::new('p', "pawn", 100, pawn_atoms()),
        PieceSpec::betza('n', "knight", 320, "N"),
        PieceSpec::betza('b', "bishop", 330, "B"),
        PieceSpec::betza('r', "rook", 500, "R"),
        PieceSpec::betza('q', "queen", 900, "Q"),
        PieceSpec::betza('k', "king", 0, "K").royal(),
    ]
}

/// Standard 8x8 chess.
pub fn orthodox() -> Variant {
    let geo = Geometry::new(8, 8).unwrap();
    let white = orthodox_army();
    let black = mirrored(&white);

    Variant::new("orthodox", 8, 8, white, black)
        .with_pawns(true, true)
        .with_castling(
            CastlingSpec::new(
                Side::White,
                geo,
                geo.sq(4, 0),
                geo.sq(6, 0),
                geo.sq(7, 0),
                geo.sq(5, 0),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::White,
                geo,
                geo.sq(4, 0),
                geo.sq(2, 0),
                geo.sq(0, 0),
                geo.sq(3, 0),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(4, 7),
                geo.sq(6, 7),
                geo.sq(7, 7),
                geo.sq(5, 7),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(4, 7),
                geo.sq(2, 7),
                geo.sq(0, 7),
                geo.sq(3, 7),
            )
            .unwrap(),
        )
}

/// Horde chess: White is thirty-six pawns with no king, Black the ordinary army.
///
/// White's table still holds knight, bishop, rook and queen so a promoted horde pawn has
/// somewhere to go; none of them stands on the board at the start. White cannot castle (there
/// is no king), so the castling specs are Black's alone, and the start FEN's rights field is
/// `kq`. Black wins by taking the last horde piece — that outcome lives in `rules::HordeRules`,
/// because losing a royal is not what ends the game here.
///
/// Both double steps the reference rules allow are implemented through
/// `double_push_rows`: a horde pawn may double-step from rank two (to rank four) and from rank
/// one (to rank three), and only the rank-two step leaves an en-passant target, because
/// `en_passant_rows` excludes the second rank the rank-one step crosses.
pub fn horde() -> Variant {
    let geo = Geometry::new(8, 8).unwrap();
    let white = vec![
        empty_placeholder(),
        PieceSpec::new('p', "pawn", 100, pawn_atoms()),
        PieceSpec::betza('n', "knight", 320, "N"),
        PieceSpec::betza('b', "bishop", 330, "B"),
        PieceSpec::betza('r', "rook", 500, "R"),
        PieceSpec::betza('q', "queen", 900, "Q"),
    ];

    Variant::new("horde", 8, 8, white, mirrored(&orthodox_army()))
        .with_pawns(true, true)
        // The reference rules let a horde pawn double-step from ranks one and two; the
        // en-passant rows stay at their default, so a rank-one pawn crossing rank two leaves
        // no target (an en-passant capture there would be a capture backwards).
        .with_double_push_rows(Side::White, 0b11)
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(4, 7),
                geo.sq(6, 7),
                geo.sq(7, 7),
                geo.sq(5, 7),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(4, 7),
                geo.sq(2, 7),
                geo.sq(0, 7),
                geo.sq(3, 7),
            )
            .unwrap(),
        )
}

/// Chess960: the orthodox pieces on a shuffled back rank, with castling expressed as king and
/// rook destinations rather than fixed files.
///
/// The back rank is `rnbbqknr` — bishops on opposite colours, the king between the rooks — so
/// both castles land on the standard Chess960 squares (kingside king g1, rook f1; queenside
/// king c1, rook d1) from where the pieces actually stand. The start position's rights field
/// may be either X-FEN (`KQkq`) or Shredder (`HAha`); both name the same four castles.
pub fn chess960() -> Variant {
    let geo = Geometry::new(8, 8).unwrap();
    let mut v = Variant::new(
        "chess960",
        8,
        8,
        orthodox_army(),
        mirrored(&orthodox_army()),
    )
    .with_pawns(true, true);
    for side in Side::ALL {
        let y = side.back_rank(8);
        // King on f, rooks on a and h: the king walks to g (short) or c (long) and the rook
        // jumps to f or d, crossing the king where the destinations overlap.
        v = v.with_castling(
            CastlingSpec::new(
                side,
                geo,
                geo.sq(5, y),
                geo.sq(6, y),
                geo.sq(7, y),
                geo.sq(5, y),
            )
            .unwrap(),
        );
        v = v.with_castling(
            CastlingSpec::new(
                side,
                geo,
                geo.sq(5, y),
                geo.sq(2, y),
                geo.sq(0, y),
                geo.sq(3, y),
            )
            .unwrap(),
        );
    }
    v
}

/// Berolina chess: the orthodox game with Berolina pawns, which step diagonally forward and
/// capture straight ahead.
///
/// Only the pawn changes, so the board, army, castling geometry and promotion rank are
/// orthodox. Both pawn specialities follow from the pawn's own atoms plus the variant's pawn
/// flags: the double step is the pawn's quiet diagonal atom taken twice (e2-g4 crosses f3), and
/// the en-passant target is that crossed square while the pawn to be taken stands on the
/// landing square (`Position::ep_victim`), which is how the reference format writes the field
/// (`f3g4`). Promotion happens on the last rank, by a diagonal step or by a straight capture.
pub fn berolina() -> Variant {
    let mut v = orthodox();
    v.name = "berolina".into();
    for side in Side::ALL {
        if let Some(kind) = v.pawn_kinds[side.idx()] {
            let pawn = PieceSpec::new('p', "pawn", 100, berolina_atoms());
            v.pieces[side.idx()][kind as usize] = if side == Side::White {
                pawn
            } else {
                pawn.mirrored()
            };
        }
    }
    v.rebuild_pst();
    v
}

/// Capablanca chess: a 10x8 board with archbishops and chancellors.
pub fn capablanca() -> Variant {
    let geo = Geometry::new(10, 8).unwrap();
    // The orthodox army plus the two compound pieces; FEN lookup is by symbol, so order is free.
    let mut white = orthodox_army();
    assert!(white[0].atoms.is_empty());
    white.push(PieceSpec::betza('a', "archbishop", 750, "BN"));
    white.push(PieceSpec::betza('c', "chancellor", 850, "RN"));
    let black = mirrored(&white);

    Variant::new("capablanca", 10, 8, white, black)
        .with_pawns(true, false)
        .with_castling(
            CastlingSpec::new(
                Side::White,
                geo,
                geo.sq(5, 0),
                geo.sq(7, 0),
                geo.sq(9, 0),
                geo.sq(6, 0),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::White,
                geo,
                geo.sq(5, 0),
                geo.sq(3, 0),
                geo.sq(0, 0),
                geo.sq(4, 0),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(5, 7),
                geo.sq(7, 7),
                geo.sq(9, 7),
                geo.sq(6, 7),
            )
            .unwrap(),
        )
        .with_castling(
            CastlingSpec::new(
                Side::Black,
                geo,
                geo.sq(5, 7),
                geo.sq(3, 7),
                geo.sq(0, 7),
                geo.sq(4, 7),
            )
            .unwrap(),
        )
}

/// A tiny 5x5 board: no castling, no double push, promotion on the last rank.
pub fn petit() -> Variant {
    let white = orthodox_army();
    let black = mirrored(&white);
    Variant::new("petit", 5, 5, white, black).with_pawns(false, false)
}

/// 8x8 with hopping cannons in place of knights.
pub fn cannons() -> Variant {
    let geo = Geometry::new(8, 8).unwrap();
    let mut white = orthodox_army();
    let knight = white.iter().position(|p| p.name == "knight").unwrap();
    white[knight] = PieceSpec::new('c', "cannon", 350, cannon_atoms());
    let black = mirrored(&white);
    let mut v = Variant::new("cannons", 8, 8, white, black).with_pawns(true, true);
    for side in Side::ALL {
        let back = side.back_rank(8);
        v = v
            .with_castling(
                CastlingSpec::new(
                    side,
                    geo,
                    geo.sq(4, back),
                    geo.sq(6, back),
                    geo.sq(7, back),
                    geo.sq(5, back),
                )
                .unwrap(),
            )
            .with_castling(
                CastlingSpec::new(
                    side,
                    geo,
                    geo.sq(4, back),
                    geo.sq(2, back),
                    geo.sq(0, back),
                    geo.sq(3, back),
                )
                .unwrap(),
            );
    }
    v
}

/// Crazyhouse: orthodox chess where a captured piece joins the capturer's hand and can be
/// dropped back onto an empty square. Pawns may not be dropped on the first or last rank.
pub fn crazyhouse() -> Variant {
    let mut v = orthodox();
    v.name = "crazyhouse".into();
    v.with_drops()
}

/// Atomic chess: orthodox chess where every capture explodes.
pub fn atomic() -> Variant {
    Variant {
        name: "atomic".into(),
        ..orthodox()
    }
    .with_exploding_captures()
    .with_touching_kings()
}

/// Duck chess: orthodox chess plus a duck that blocks a square and must be placed after
/// every move.
pub fn duck_chess() -> Variant {
    Variant {
        name: "duckchess".into(),
        ..orthodox()
    }
    .with_duck('x')
}

/// Three-check: orthodox chess where a side wins by giving check three times. The board and
/// army are orthodox, so the only variant data is the target; the counts are position state.
pub fn three_check() -> Variant {
    Variant {
        name: "threecheck".into(),
        checks_to_win: Some(3),
        ..orthodox()
    }
}

/// Antichess (giveaway): the orthodox board and army without castling, plus a non-royal
/// king-move piece a pawn may promote to. Captures are compulsory and the king is capturable,
/// so the rule hooks live in `crate::antichess`.
///
/// The extra piece is how this variant reads "promotion to king": Fairy-Stockfish's
/// `giveaway`/`antichess` lets a pawn promote to a king, and in a variant without check that
/// piece only ever moves like a king. Our king is royal, so the promotion target is a separate
/// non-royal piece with the same moves; the referee's perft numbers agree with it.
pub fn antichess() -> Variant {
    let mut white = orthodox_army();
    white.push(PieceSpec::betza('j', "kinglet", 0, "K"));
    let black = mirrored(&white);
    Variant::new("antichess", 8, 8, white, black).with_pawns(true, true)
}

/// King of the Hill: the orthodox board and army; only the win condition differs, so the
/// variant data is orthodox chess under another name.
pub fn king_of_the_hill() -> Variant {
    let v = orthodox();
    Variant {
        name: "kingofthehill".into(),
        ..v
    }
}

/// One amazon against a full orthodox army. Asymmetric armies are just different tables.
pub fn maharaja() -> Variant {
    let white = vec![
        empty_placeholder(),
        PieceSpec::betza('m', "amazon", 1300, "QN").royal(),
    ];
    let black = mirrored(&orthodox_army());
    Variant::new("maharaja", 8, 8, white, black).with_pawns(false, false)
}
