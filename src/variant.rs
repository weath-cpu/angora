//! Variants: boards, armies, castling geometry and derived piece-square tables.
//!
//! A variant is pure data. Rules that need evaluation hooks live in `crate::rules`; this module
//! supplies the pieces, the board and the special move geometry so every variant shares the same
//! search.

use crate::board::{Geometry, Sq};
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
    /// Derived evaluation tables, `pst[side][kind][square]`.
    pub pst: [Vec<Vec<i32>>; 2],
    /// The rule state a capturing piece takes, if the variant marks captures at all. The
    /// engine stores the byte; the rule layer decides what the value means.
    pub capture_state: Option<u8>,
    /// Whether captured pieces go to the capturer's hand and may be dropped later.
    pub drops: bool,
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
            pst: [Vec::new(), Vec::new()],
            capture_state: None,
            drops: false,
        };
        v.pawn_kinds = [v.find_kind(Side::White, 'p'), v.find_kind(Side::Black, 'p')];
        v.rebuild_pst();
        v
    }

    pub fn geom(&self) -> Geometry {
        Geometry::new(self.width, self.height).expect("variant has a valid board")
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
        let mut r = self;
        r.rebuild_pst();
        r
    }

    /// Enable captured-piece hands and drop moves. Existing variants stay unchanged because
    /// the flag defaults to false and their FENs never gain a pocket field.
    pub fn with_drops(mut self) -> Variant {
        self.drops = true;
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

/// The standard army used by orthodox chess, Capablanca and friends.
pub fn orthodox_army() -> Vec<PieceSpec> {
    vec![
        empty_placeholder(),
        PieceSpec::new(
            'p',
            "pawn",
            100,
            vec![
                // A pawn steps forward quietly and captures only diagonally.
                Atom::leap(0, 1).with_cap(Cap::Not),
                Atom::leap(-1, 1).with_cap(Cap::Only),
                Atom::leap(1, 1).with_cap(Cap::Only),
            ],
        ),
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

/// One amazon against a full orthodox army. Asymmetric armies are just different tables.
pub fn maharaja() -> Variant {
    let white = vec![
        empty_placeholder(),
        PieceSpec::betza('m', "amazon", 1300, "QN").royal(),
    ];
    let black = mirrored(&orthodox_army());
    Variant::new("maharaja", 8, 8, white, black).with_pawns(false, false)
}
