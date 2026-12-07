//! Board geometry, pieces on squares, move encoding, Zobrist hashing, FEN and make/unmake.

use crate::piece::Side;
use crate::variant::Variant;
use std::sync::OnceLock;

/// A square index: `y * width + x`.
pub type Sq = u8;

pub const NO_SQ: Sq = u8::MAX;
pub const MAX_SQ: usize = 256;

/// Rectangular board geometry. `(0, 0)` is the bottom-left (white's side) square.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Geometry {
    pub w: u8,
    pub h: u8,
}

impl Geometry {
    pub fn new(w: u8, h: u8) -> Result<Geometry, String> {
        if w == 0 || h == 0 {
            return Err("board must have at least one row and column".into());
        }
        if w as usize * h as usize > MAX_SQ {
            return Err(format!(
                "board is too large ({} squares, max {MAX_SQ})",
                w as usize * h as usize
            ));
        }
        Ok(Geometry { w, h })
    }

    pub const fn size(&self) -> usize {
        self.w as usize * self.h as usize
    }

    pub fn on(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32
    }

    pub fn sq(&self, x: u8, y: u8) -> Sq {
        debug_assert!((x as usize) < self.w as usize && (y as usize) < self.h as usize);
        (y as usize * self.w as usize + x as usize) as Sq
    }

    /// The square at `(x, y)`, or `None` when off the board.
    pub fn sq_on(&self, x: i32, y: i32) -> Option<Sq> {
        if self.on(x, y) {
            Some(self.sq(x as u8, y as u8))
        } else {
            None
        }
    }

    pub fn x(&self, sq: Sq) -> u8 {
        (sq as usize % self.w as usize) as u8
    }

    pub fn y(&self, sq: Sq) -> u8 {
        (sq as usize / self.w as usize) as u8
    }

    pub fn xy(&self, sq: Sq) -> (u8, u8) {
        (self.x(sq), self.y(sq))
    }

    /// Square name, e.g. `e4`: file letter + 1-based rank.
    pub fn algebraic(&self, sq: Sq) -> String {
        let (x, y) = self.xy(sq);
        format!("{}{}", (b'a' + x) as char, y as u32 + 1)
    }

    pub fn parse_sq(&self, text: &str) -> Option<Sq> {
        let text = text.trim();
        let mut chars = text.chars();
        let file = chars.next()?.to_ascii_lowercase();
        if !file.is_ascii_lowercase() {
            return None;
        }
        let x = (file as u8) - b'a';
        let mut rank: u32 = 0;
        let mut any = false;
        for c in chars {
            if !c.is_ascii_digit() {
                return None;
            }
            any = true;
            rank = rank * 10 + c.to_digit(10)?;
        }
        if !any || rank == 0 {
            return None;
        }
        self.sq_on(x as i32, rank as i32 - 1)
    }
}

/// The neutral value of [`Piece::state`]. Every other value is a marker a variant defines
/// for itself; the engine only stores and hashes it, never interprets it.
pub const STATE_CLEAN: u8 = 0;

/// Contents of one board square. `kind == 0` means empty; `side` is meaningless then.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Piece {
    pub side: u8,
    pub kind: u8,
    /// Rule-defined per-piece state; `STATE_CLEAN` for every ordinary variant.
    pub state: u8,
    /// Whether this piece reached the board by promotion. Only drop-enabled variants set
    /// this: it lets a captured promoted piece return to the hand as a pawn. Non-drop
    /// variants always keep it false, so their hashes and FENs are unchanged.
    pub promoted: bool,
}

impl Piece {
    pub const EMPTY: Piece = Piece {
        side: 0,
        kind: 0,
        state: 0,
        promoted: false,
    };

    pub const fn new(side: Side, kind: u8) -> Piece {
        Piece {
            side: side as u8,
            kind,
            state: STATE_CLEAN,
            promoted: false,
        }
    }

    pub const fn with_state(self, state: u8) -> Piece {
        Piece { state, ..self }
    }

    pub const fn with_promoted(self, promoted: bool) -> Piece {
        Piece { promoted, ..self }
    }

    pub const fn is_empty(self) -> bool {
        self.kind == 0
    }

    pub const fn side(self) -> Side {
        if self.side == 0 {
            Side::White
        } else {
            Side::Black
        }
    }
}

/// Move kind stored in the upper bits of a [`Move`].
pub const MOVE_NORMAL: u8 = 0;
pub const MOVE_CASTLE: u8 = 1;
pub const MOVE_EN_PASSANT: u8 = 2;
pub const MOVE_DROP: u8 = 3;
/// The acting piece stays on `from` and the piece on `to` takes the state in `aux`. A rule
/// layer supplies these moves (absolution, cursing, in-place upgrades); the board only
/// applies the state change.
pub const MOVE_STATE: u8 = 4;

/// A packed move: `from` | `to << 8` | `kind << 16` | `aux << 19` | `data << 24`.
///
/// `aux` is the promotion kind, the drop kind, or the castling rook's origin.
/// `data` is the castling rook's destination, or (for normal moves) bit 0 marks a
/// double push that creates an en passant target.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Move(pub u32);

impl Move {
    pub const NONE: Move = Move(0);

    pub const fn normal(from: Sq, to: Sq) -> Move {
        Move(from as u32 | (to as u32) << 8)
    }

    pub const fn promotion(from: Sq, to: Sq, promo: u8) -> Move {
        Move(from as u32 | (to as u32) << 8 | (promo as u32) << 19)
    }

    /// A castling move. The rook origin/destination are looked up from the variant's
    /// `castlings[spec]` so the packed move never needs more than five bits of extra data.
    pub const fn castle(king_from: Sq, king_to: Sq, spec: u8) -> Move {
        Move(
            king_from as u32
                | (king_to as u32) << 8
                | (MOVE_CASTLE as u32) << 16
                | (spec as u32) << 19,
        )
    }

    pub const fn en_passant(from: Sq, to: Sq) -> Move {
        Move(from as u32 | (to as u32) << 8 | (MOVE_EN_PASSANT as u32) << 16)
    }

    pub const fn drop(kind: u8, to: Sq) -> Move {
        Move(NO_SQ as u32 | (to as u32) << 8 | (MOVE_DROP as u32) << 16 | (kind as u32) << 19)
    }

    /// Change the state of the piece on `to`, without moving the piece on `from`.
    pub const fn state_change(from: Sq, to: Sq, state: u8) -> Move {
        Move(from as u32 | (to as u32) << 8 | (MOVE_STATE as u32) << 16 | (state as u32) << 19)
    }

    pub const fn with_data(self, data: u8) -> Move {
        Move((self.0 & 0x00FF_FFFF) | (data as u32) << 24)
    }

    pub const fn from(self) -> Sq {
        (self.0 & 0xFF) as Sq
    }

    pub const fn to(self) -> Sq {
        ((self.0 >> 8) & 0xFF) as Sq
    }

    pub const fn kind(self) -> u8 {
        ((self.0 >> 16) & 0x7) as u8
    }

    pub const fn aux(self) -> u8 {
        ((self.0 >> 19) & 0x1F) as u8
    }

    pub const fn promo(self) -> u8 {
        self.aux()
    }

    pub const fn data(self) -> u8 {
        ((self.0 >> 24) & 0xFF) as u8
    }

    pub const fn is_castle(self) -> bool {
        self.kind() == MOVE_CASTLE
    }

    pub const fn is_en_passant(self) -> bool {
        self.kind() == MOVE_EN_PASSANT
    }

    pub const fn is_drop(self) -> bool {
        self.kind() == MOVE_DROP
    }

    pub const fn is_state_change(self) -> bool {
        self.kind() == MOVE_STATE
    }

    /// The state a [`MOVE_STATE`] move gives its target.
    pub const fn new_state(self) -> u8 {
        self.aux()
    }

    pub const fn is_promotion(self) -> bool {
        self.kind() == MOVE_NORMAL && self.aux() != 0
    }

    pub const fn is_ep_candidate(self) -> bool {
        self.kind() == MOVE_NORMAL && self.data() & 1 != 0
    }
}

/// Everything needed to undo one move.
#[derive(Clone, Copy, Debug)]
pub struct Undo {
    pub mv: Move,
    pub moved: Piece,
    pub captured: Piece,
    pub captured_sq: Sq,
    pub ep: Option<Sq>,
    pub castling: [u64; 2],
    pub hash: u64,
    pub halfmove: u16,
    pub fullmove: u32,
}

/// A game position on a variant's board.
#[derive(Clone, Debug)]
pub struct Position {
    pub geom: Geometry,
    pub squares: Vec<Piece>,
    pub turn: Side,
    /// Castling rights as a bitset over `Variant::castlings` indices, per side.
    pub castling: [u64; 2],
    pub ep: Option<Sq>,
    pub halfmove: u16,
    pub fullmove: u32,
    /// Captured pieces held by each side, indexed by piece kind. Only variants with
    /// `Variant::drops` fill or use these; every other variant keeps them empty and its FEN
    /// and hash unchanged.
    hands: [[u16; 32]; 2],
    hash: u64,
    undo: Vec<Undo>,
    hashes: Vec<u64>,
    /// Occupied squares per side, in board order. Maintained by make/unmake so attack
    /// tests walk the pieces instead of the whole board.
    pieces: [Vec<Sq>; 2],
    /// Royal squares per side, in board order. Maintained by make/unmake so `in_check`
    /// never has to scan the board for kings.
    royals: [Vec<Sq>; 2],
}

fn zobrist() -> &'static Zobrist {
    static Z: OnceLock<Box<Zobrist>> = OnceLock::new();
    Z.get_or_init(|| Box::new(Zobrist::new()))
}

struct Zobrist {
    piece: [[[u64; MAX_SQ]; 32]; 2],
    hand: [[u64; 32]; 2],
    side: u64,
    castle: [[u64; 32]; 2],
    ep: [u64; MAX_SQ],
}

/// Zobrist key of a square's rule state. Derived rather than tabulated so any state value a
/// variant defines is hashed distinctly, without a table per state.
fn state_key(sq: Sq, state: u8) -> u64 {
    let mut z = ((sq as u64) << 8 | state as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Zobrist key for a promoted piece on a square. Kept separate from [`state_key`] so a
/// promoted piece with a rule state still hashes both facts independently.
fn promoted_key(sq: Sq) -> u64 {
    let mut z = (sq as u64).wrapping_add(0xD1B5_4A32_D192_ED03);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Zobrist {
    fn new() -> Zobrist {
        let mut state: u64 = 0x00A9_6A6A_9A5C_1B37;
        let mut next = || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let mut z = Zobrist {
            piece: [[[0; MAX_SQ]; 32]; 2],
            hand: [[0; 32]; 2],
            side: 0,
            castle: [[0; 32]; 2],
            ep: [0; MAX_SQ],
        };
        for (pieces, castles) in z.piece.iter_mut().zip(z.castle.iter_mut()) {
            for kind in pieces {
                for square in kind.iter_mut() {
                    *square = next();
                }
            }
            for key in castles {
                *key = next();
            }
        }
        z.side = next();
        for key in &mut z.ep {
            *key = next();
        }
        // Hand keys come after every existing key, so adding drops does not change the
        // hash of any variant that has no hand.
        for side in &mut z.hand {
            for key in side {
                *key = next();
            }
        }
        z
    }
}

/// Zobrist hash of a pair of castling-right bitsets.
fn rights_hash(castling: &[u64; 2]) -> u64 {
    let z = zobrist();
    let mut h = 0u64;
    for (s, rights) in castling.iter().enumerate() {
        for (i, key) in z.castle[s].iter().enumerate() {
            if rights & (1u64 << i) != 0 {
                h ^= *key;
            }
        }
    }
    h
}

/// Insert `sq` into a board-ordered square list.
pub(crate) fn insert_square(list: &mut Vec<Sq>, sq: Sq) {
    let at = list.partition_point(|&x| x < sq);
    debug_assert!(
        list.get(at) != Some(&sq),
        "duplicate square {sq} in a square list"
    );
    list.insert(at, sq);
}

/// Remove `sq` from a board-ordered square list; false when it was absent.
pub(crate) fn remove_square(list: &mut Vec<Sq>, sq: Sq) -> bool {
    match list.binary_search(&sq) {
        Ok(i) => {
            list.remove(i);
            true
        }
        Err(_) => false,
    }
}

/// The hand kind a captured piece becomes. In a drops variant, a promoted piece is
/// unpromoted on capture (a promoted queen becomes a pawn); every other piece is itself.
fn hand_kind(v: &Variant, capturer: Side, captured: Piece) -> u8 {
    if v.drops && captured.promoted {
        v.pawn_kinds[capturer.idx()].unwrap_or(captured.kind)
    } else {
        captured.kind
    }
}

impl Position {
    pub fn empty(geom: Geometry) -> Position {
        let squares = vec![Piece::EMPTY; geom.size()];
        Position {
            geom,
            squares,
            turn: Side::White,
            castling: [0, 0],
            ep: None,
            halfmove: 0,
            fullmove: 1,
            hash: 0,
            undo: Vec::new(),
            hashes: Vec::new(),
            pieces: [Vec::new(), Vec::new()],
            royals: [Vec::new(), Vec::new()],
            hands: [[0; 32]; 2],
        }
    }

    pub fn square(&self, sq: Sq) -> Piece {
        if (sq as usize) < self.squares.len() {
            self.squares[sq as usize]
        } else {
            Piece::EMPTY
        }
    }

    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// Occupied squares of `side`, in board order.
    pub fn piece_squares(&self, side: Side) -> &[Sq] {
        &self.pieces[side.idx()]
    }

    /// Royal squares of `side`, in board order.
    pub fn royal_squares(&self, side: Side) -> &[Sq] {
        &self.royals[side.idx()]
    }

    /// Captured pieces held by `side`, indexed by piece kind.
    pub fn hand(&self, side: Side) -> &[u16; 32] {
        &self.hands[side.idx()]
    }

    /// How many pieces of `kind` `side` holds in hand.
    pub fn hand_count(&self, side: Side, kind: u8) -> u16 {
        self.hands[side.idx()][kind as usize]
    }

    /// Add one held piece without touching the hash. Make/unmake use the public helpers so
    /// the incremental key stays in step; FEN loading calls this and computes the key once.
    fn add_hand_raw(&mut self, side: Side, kind: u8) {
        debug_assert!(kind != 0, "cannot hold the empty kind");
        self.hands[side.idx()][kind as usize] = self.hands[side.idx()][kind as usize]
            .checked_add(1)
            .expect("hand count overflow");
    }

    fn remove_hand_raw(&mut self, side: Side, kind: u8) {
        let count = &mut self.hands[side.idx()][kind as usize];
        debug_assert!(*count > 0, "removing a piece that is not in hand");
        *count -= 1;
    }

    fn add_hand(&mut self, side: Side, kind: u8) {
        self.add_hand_raw(side, kind);
        self.hash ^= zobrist().hand[side.idx()][kind as usize];
    }

    fn remove_hand(&mut self, side: Side, kind: u8) {
        self.remove_hand_raw(side, kind);
        self.hash ^= zobrist().hand[side.idx()][kind as usize];
    }

    /// How many times the current position occurred earlier (threefold when this is 2).
    ///
    /// Only the last `halfmove` plies can match: an older irreversible move (pawn move or
    /// capture) changed the pawn structure or material, so those positions can never recur.
    pub fn repetitions(&self) -> usize {
        let h = self.hash;
        self.hashes
            .iter()
            .rev()
            .skip(1)
            .take(self.halfmove as usize)
            .filter(|&&x| x == h)
            .count()
    }

    pub fn last_move(&self) -> Option<Move> {
        self.undo.last().map(|u| u.mv)
    }

    /// The piece that made the last move, before it moved.
    pub fn last_moved(&self) -> Option<Piece> {
        self.undo.last().map(|u| u.moved)
    }

    /// The piece captured by the last move, if any. A state change touches a friendly piece
    /// but captures nothing.
    pub fn last_captured(&self) -> Option<Piece> {
        let undo = self.undo.last()?;
        if undo.mv.is_state_change() {
            return None;
        }
        Some(undo.captured).filter(|piece| !piece.is_empty())
    }

    pub fn ply(&self) -> usize {
        self.undo.len()
    }

    fn add_piece(&mut self, piece: Piece, sq: Sq, v: &Variant) {
        if piece.is_empty() {
            return;
        }
        let s = piece.side as usize;
        insert_square(&mut self.pieces[s], sq);
        if v.pieces[s][piece.kind as usize].royal {
            insert_square(&mut self.royals[s], sq);
        }
    }

    fn remove_piece(&mut self, piece: Piece, sq: Sq, v: &Variant) {
        if piece.is_empty() {
            return;
        }
        let s = piece.side as usize;
        let found = remove_square(&mut self.pieces[s], sq);
        debug_assert!(found, "square {sq} missing from {s}'s piece list");
        if v.pieces[s][piece.kind as usize].royal {
            let found = remove_square(&mut self.royals[s], sq);
            debug_assert!(found, "square {sq} missing from {s}'s royal list");
        }
    }

    fn xor_piece(&mut self, piece: Piece, sq: Sq) {
        if !piece.is_empty() {
            self.hash ^= zobrist().piece[piece.side as usize][piece.kind as usize][sq as usize];
            if piece.state != STATE_CLEAN {
                self.hash ^= state_key(sq, piece.state);
            }
            if piece.promoted {
                self.hash ^= promoted_key(sq);
            }
        }
    }

    /// The hash a fresh scan of the position produces. `hash()` must equal this after every
    /// make or unmake; that is the incremental-hash invariant.
    pub fn computed_hash(&self) -> u64 {
        let z = zobrist();
        let mut h = 0u64;
        for (sq, piece) in self.squares.iter().enumerate() {
            if !piece.is_empty() {
                h ^= z.piece[piece.side as usize][piece.kind as usize][sq];
                if piece.state != STATE_CLEAN {
                    h ^= state_key(sq as Sq, piece.state);
                }
                if piece.promoted {
                    h ^= promoted_key(sq as Sq);
                }
            }
        }
        h ^= rights_hash(&self.castling);
        for side in Side::ALL {
            for (kind, key) in z.hand[side.idx()].iter().enumerate().skip(1) {
                for _ in 0..self.hand_count(side, kind as u8) {
                    h ^= *key;
                }
            }
        }
        if let Some(ep) = self.ep {
            h ^= z.ep[ep as usize];
        }
        if self.turn == Side::Black {
            h ^= z.side;
        }
        h
    }

    /// Parse a FEN for this variant. Castling is written as `KQkq` (kingside/queenside by
    /// the rook side), Shredder-FEN rook-file letters, or `-` for none.
    pub fn from_fen(fen: &str, v: &Variant) -> Result<Position, String> {
        let geom = Geometry::new(v.width, v.height)?;
        let mut pos = Position::empty(geom);
        let mut fields = fen.split_whitespace();
        let board = fields.next().ok_or("FEN has no board field")?;
        let rows: Vec<&str> = board.split('/').collect();
        if rows.len() != geom.h as usize {
            return Err(format!("FEN needs {} rows, found {}", geom.h, rows.len()));
        }
        for (row_idx, row) in rows.iter().enumerate() {
            let y = geom.h as usize - 1 - row_idx;
            let mut x = 0usize;
            let mut skip = 0u32;
            let mut in_digits = false;
            for ch in row.chars() {
                if let Some(d) = ch.to_digit(10) {
                    skip = skip.saturating_mul(10).saturating_add(d);
                    in_digits = true;
                    continue;
                }
                if in_digits {
                    x += skip as usize;
                    skip = 0;
                    in_digits = false;
                }
                if x >= geom.w as usize {
                    return Err(format!("FEN row {} is too long", row_idx + 1));
                }
                let (side, kind) = v
                    .char_to_piece(ch)
                    .ok_or_else(|| format!("unknown piece {ch:?} in FEN row {}", row_idx + 1))?;
                pos.squares[y * geom.w as usize + x] = Piece::new(side, kind);
                x += 1;
            }
            if in_digits {
                x += skip as usize;
            }
            if x != geom.w as usize {
                return Err(format!(
                    "FEN row {} is {} squares wide, expected {}",
                    row_idx + 1,
                    x,
                    geom.w
                ));
            }
        }

        // The rows are filled left to right and bottom to top, so plain pushes keep the
        // per-side lists in board order.
        for (sq, &piece) in pos.squares.iter().enumerate() {
            if piece.is_empty() {
                continue;
            }
            let s = piece.side as usize;
            pos.pieces[s].push(sq as Sq);
            if v.pieces[s][piece.kind as usize].royal {
                pos.royals[s].push(sq as Sq);
            }
        }

        pos.turn = match fields.next().unwrap_or("w") {
            "w" => Side::White,
            "b" => Side::Black,
            other => return Err(format!("bad side to move {other:?}")),
        };

        let castle_field = fields.next().unwrap_or("-");
        if castle_field != "-" {
            for ch in castle_field.chars() {
                let (side, long) = match ch {
                    'K' => (Some(Side::White), Some(false)),
                    'Q' => (Some(Side::White), Some(true)),
                    'k' => (Some(Side::Black), Some(false)),
                    'q' => (Some(Side::Black), Some(true)),
                    // Shredder-FEN spells castling with the rook's file. It is useful for
                    // Chess960 start positions where the K/Q letters are ambiguous to a
                    // human, and is accepted alongside the ordinary form.
                    other if other.is_ascii_alphabetic() => {
                        let side = if other.is_ascii_uppercase() {
                            Side::White
                        } else {
                            Side::Black
                        };
                        let file = other.to_ascii_lowercase() as u8 - b'a';
                        let idx = v
                            .castlings
                            .iter()
                            .enumerate()
                            .find(|(_, spec)| spec.side == side && spec.rook_from % v.width == file)
                            .map(|(idx, _)| idx)
                            .ok_or_else(|| {
                                format!(
                                    "variant {:?} has no castling rook on file {:?}",
                                    v.name,
                                    other.to_ascii_lowercase()
                                )
                            })?;
                        pos.castling[side.idx()] |= 1u64 << idx;
                        continue;
                    }
                    other => return Err(format!("unsupported castling flag {other:?}")),
                };
                let (side, long) = (side.unwrap(), long.unwrap());
                let idx = v
                    .castlings
                    .iter()
                    .enumerate()
                    .find(|(_, spec)| spec.side == side && spec.is_queenside(&geom) == long)
                    .map(|(idx, _)| idx)
                    .ok_or_else(|| {
                        format!(
                            "variant {:?} has no {} castling for {side}",
                            v.name,
                            if long { "queenside" } else { "kingside" }
                        )
                    })?;
                pos.castling[side.idx()] |= 1u64 << idx;
            }
        }

        let ep_field = fields.next().unwrap_or("-");
        pos.ep = if ep_field == "-" {
            None
        } else {
            Some(
                geom.parse_sq(ep_field)
                    .ok_or_else(|| format!("bad en passant square {ep_field:?}"))?,
            )
        };

        pos.halfmove = fields.next().unwrap_or("0").parse().unwrap_or(0);
        pos.fullmove = fields.next().unwrap_or("1").parse().unwrap_or(1);

        // An optional seventh field holds captured pieces (the crazyhouse convention):
        // uppercase for White, lowercase for Black, repeated for multiples. Variants without
        // drops keep their old six-field FEN, and a bare `-` is accepted for compatibility.
        if let Some(pocket) = fields.next() {
            let pocket = pocket.trim_start_matches('[').trim_end_matches(']');
            if pocket != "-" && !pocket.is_empty() {
                if !v.drops {
                    return Err(format!(
                        "variant {:?} has no drops, so it cannot have a hand",
                        v.name
                    ));
                }
                for ch in pocket.chars() {
                    let (side, kind) = v.char_to_piece(ch).ok_or_else(|| {
                        format!("unknown hand piece {ch:?} in FEN pocket {pocket:?}")
                    })?;
                    if kind == 0 || v.piece(side, kind).royal {
                        return Err(format!("invalid hand piece {ch:?}"));
                    }
                    pos.add_hand_raw(side, kind);
                }
            }
        }

        // Drop variants can carry a promoted-identity field after the pocket: a
        // comma-separated list of squares whose piece was promoted. Standard FEN has no
        // way to say this, and non-drop variants never see the field.
        if let Some(promoted) = fields.next() {
            let promoted = promoted.trim_matches(|c| c == '[' || c == ']');
            if promoted != "-" && !promoted.is_empty() {
                if !v.drops {
                    return Err(format!(
                        "variant {:?} has no drops, so it cannot have promoted-identity flags",
                        v.name
                    ));
                }
                let mut seen = Vec::new();
                for text in promoted.split(',') {
                    let sq = geom
                        .parse_sq(text)
                        .ok_or_else(|| format!("bad promoted square {text:?}"))?;
                    if pos.square(sq).is_empty() {
                        return Err(format!("promoted square {text:?} is empty"));
                    }
                    if seen.contains(&sq) {
                        return Err(format!("duplicate promoted square {text:?}"));
                    }
                    seen.push(sq);
                    pos.squares[sq as usize] = pos.squares[sq as usize].with_promoted(true);
                }
            }
        }
        // The seven/eight fields above are the complete grammar; do not silently ignore
        // a malformed FEN that happens to have a valid prefix.
        if let Some(extra) = fields.next() {
            return Err(format!("unsupported trailing FEN field {extra:?}"));
        }
        pos.hash = pos.computed_hash();
        pos.hashes.push(pos.hash);
        Ok(pos)
    }

    /// Render the position as a FEN understood by [`Position::from_fen`].
    pub fn fen(&self, v: &Variant) -> String {
        let mut out = String::new();
        for y in (0..self.geom.h).rev() {
            let mut empty = 0u32;
            for x in 0..self.geom.w {
                let piece = self.squares[self.geom.sq(x, y) as usize];
                if piece.is_empty() {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    out.push_str(&empty.to_string());
                    empty = 0;
                }
                let spec = &v.pieces[piece.side as usize][piece.kind as usize];
                out.push(if piece.side == 0 {
                    spec.sym.to_ascii_uppercase()
                } else {
                    spec.sym
                });
            }
            if empty > 0 {
                out.push_str(&empty.to_string());
            }
            if y > 0 {
                out.push('/');
            }
        }
        out.push(' ');
        out.push(if self.turn == Side::White { 'w' } else { 'b' });
        out.push(' ');

        let mut castle = String::new();
        for side in [Side::White, Side::Black] {
            for long in [false, true] {
                let Some((idx, _)) =
                    v.castlings.iter().enumerate().find(|(_, spec)| {
                        spec.side == side && spec.is_queenside(&self.geom) == long
                    })
                else {
                    continue;
                };
                if self.castling[side.idx()] & (1u64 << idx) != 0 {
                    castle.push(match (side, long) {
                        (Side::White, false) => 'K',
                        (Side::White, true) => 'Q',
                        (Side::Black, false) => 'k',
                        (Side::Black, true) => 'q',
                    });
                }
            }
        }
        if castle.is_empty() {
            castle.push('-');
        }
        out.push_str(&castle);
        out.push(' ');
        match self.ep {
            Some(ep) => out.push_str(&self.geom.algebraic(ep)),
            None => out.push('-'),
        }
        out.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        if v.drops {
            out.push(' ');
            let mut pocket = String::new();
            for side in Side::ALL {
                for (kind, spec) in v.pieces[side.idx()].iter().enumerate().skip(1) {
                    for _ in 0..self.hand_count(side, kind as u8) {
                        pocket.push(if side == Side::White {
                            spec.sym.to_ascii_uppercase()
                        } else {
                            spec.sym
                        });
                    }
                }
            }
            if pocket.is_empty() {
                pocket.push('-');
            }
            out.push_str(&pocket);

            let promoted: Vec<String> = self
                .squares
                .iter()
                .enumerate()
                .filter(|(_, piece)| piece.promoted)
                .map(|(sq, _)| self.geom.algebraic(sq as Sq))
                .collect();
            if !promoted.is_empty() {
                out.push(' ');
                out.push_str(&promoted.join(","));
            }
        }
        out
    }

    pub fn to_ascii(&self, v: &Variant) -> String {
        let mut out = String::new();
        for y in (0..self.geom.h).rev() {
            out.push_str(&format!("{:>3} ", y as u32 + 1));
            for x in 0..self.geom.w {
                let piece = self.squares[self.geom.sq(x, y) as usize];
                if piece.is_empty() {
                    out.push('.');
                } else {
                    let spec = &v.pieces[piece.side as usize][piece.kind as usize];
                    out.push(if piece.side == 0 {
                        spec.sym.to_ascii_uppercase()
                    } else {
                        spec.sym
                    });
                    if piece.state != STATE_CLEAN {
                        out.push('*');
                    }
                }
                out.push(' ');
            }
            out.push('\n');
        }
        out.push_str("    ");
        for x in 0..self.geom.w {
            out.push((b'a' + x) as char);
            out.push(' ');
        }
        out.push('\n');
        if v.drops {
            out.push_str("hand:");
            for side in Side::ALL {
                out.push(' ');
                let mut any = false;
                for (kind, spec) in v.pieces[side.idx()].iter().enumerate().skip(1) {
                    for _ in 0..self.hand_count(side, kind as u8) {
                        out.push(if side == Side::White {
                            spec.sym.to_ascii_uppercase()
                        } else {
                            spec.sym
                        });
                        any = true;
                    }
                }
                if !any {
                    out.push('-');
                }
            }
            out.push('\n');
        }
        out
    }

    /// Play a move. The caller must have checked it is legal (or at least pseudo-legal).
    pub fn make(&mut self, mv: Move, v: &Variant) {
        let from = mv.from();
        let to = mv.to();
        let side = self.turn;

        if mv.is_state_change() {
            // The acting piece stays; only the target's rule state changes.
            let old = self.square(to);
            debug_assert!(!old.is_empty(), "state change on an empty square");
            self.undo.push(Undo {
                mv,
                moved: self.square(from),
                captured: old,
                captured_sq: to,
                ep: self.ep,
                castling: self.castling,
                hash: self.hash,
                halfmove: self.halfmove,
                fullmove: self.fullmove,
            });
            let z = zobrist();
            let new = old.with_state(mv.new_state());
            self.squares[to as usize] = new;
            self.xor_piece(old, to);
            self.xor_piece(new, to);
            // A rule action is still a move, and en passant lasts exactly one ply.
            if let Some(ep) = self.ep {
                self.hash ^= z.ep[ep as usize];
                self.ep = None;
            }
            if side == Side::Black {
                self.fullmove += 1;
            }
            self.turn = side.flip();
            self.hash ^= z.side;
            self.halfmove = self.halfmove.saturating_add(1);
            self.hashes.push(self.hash);
            return;
        }
        let moved = if mv.is_drop() {
            Piece::EMPTY
        } else {
            self.square(from)
        };

        let mut captured_sq = to;
        // A castle never captures: its destination may be the king's own origin when the
        // king already stands on its castling square, or the rook's origin in some layouts.
        let mut captured = if mv.is_castle() {
            Piece::EMPTY
        } else {
            self.square(to)
        };
        if mv.is_en_passant() {
            let dir: i32 = if side == Side::White { 1 } else { -1 };
            let (tx, ty) = self.geom.xy(to);
            let csq = self.geom.sq(tx, (ty as i32 - dir) as u8);
            captured_sq = csq;
            captured = self.square(csq);
        }

        self.undo.push(Undo {
            mv,
            moved,
            captured,
            captured_sq,
            ep: self.ep,
            castling: self.castling,
            hash: self.hash,
            halfmove: self.halfmove,
            fullmove: self.fullmove,
        });

        let z = zobrist();

        if let Some(ep) = self.ep {
            self.hash ^= z.ep[ep as usize];
            self.ep = None;
        }

        if !captured.is_empty() {
            self.squares[captured_sq as usize] = Piece::EMPTY;
            self.xor_piece(captured, captured_sq);
            self.remove_piece(captured, captured_sq, v);
        }
        if !moved.is_empty() {
            self.squares[from as usize] = Piece::EMPTY;
            self.xor_piece(moved, from);
            self.remove_piece(moved, from, v);
        }
        if mv.is_castle() {
            if let Some(spec) = v.castlings.get(mv.aux() as usize) {
                let (rook_from, rook_to) = (spec.rook_from, spec.rook_to);
                let rook = self.square(rook_from);
                self.squares[rook_from as usize] = Piece::EMPTY;
                self.xor_piece(rook, rook_from);
                self.remove_piece(rook, rook_from, v);
                self.squares[rook_to as usize] = rook;
                self.xor_piece(rook, rook_to);
                self.add_piece(rook, rook_to, v);
            }
        }

        let kind = if mv.is_promotion() || mv.is_drop() {
            mv.aux()
        } else {
            moved.kind
        };
        // A variant may give a capturing piece a state of its own; any other move keeps the
        // mover's state, so a marked piece stays marked until a rule changes it.
        let state = match v.capture_state {
            Some(state) if !captured.is_empty() => state,
            _ => moved.state,
        };
        let promoted = if mv.is_drop() {
            false
        } else if mv.is_promotion() {
            v.drops
        } else {
            moved.promoted
        };
        let placed = Piece::new(side, kind)
            .with_state(state)
            .with_promoted(promoted);
        self.squares[to as usize] = placed;
        self.xor_piece(placed, to);
        self.add_piece(placed, to, v);

        let rights_before = self.castling;
        for (idx, spec) in v.castlings.iter().enumerate() {
            let s = spec.side.idx();
            if self.castling[s] & (1u64 << idx) == 0 {
                continue;
            }
            if from == spec.king_from
                || to == spec.king_from
                || from == spec.rook_from
                || to == spec.rook_from
            {
                self.castling[s] &= !(1u64 << idx);
            }
        }
        if rights_before != self.castling {
            self.hash ^= rights_hash(&rights_before) ^ rights_hash(&self.castling);
        }

        if mv.is_ep_candidate() && v.en_passant {
            let dir: i32 = if side == Side::White { 1 } else { -1 };
            let (fx, fy) = self.geom.xy(from);
            let ep_sq = self.geom.sq(fx, (fy as i32 + dir) as u8);
            self.ep = Some(ep_sq);
            self.hash ^= z.ep[ep_sq as usize];
        }

        if v.drops {
            if mv.is_drop() {
                self.remove_hand(side, kind);
            }
            if !captured.is_empty() && !v.piece(captured.side(), captured.kind).royal {
                // A captured piece joins the capturer's hand, not its owner's, and a
                // promoted piece is unpromoted on the way in.
                self.add_hand(side, hand_kind(v, side, captured));
            }
        }

        let pawn_move = v.pawn_kinds[side.idx()] == Some(kind)
            || (!moved.is_empty() && v.pawn_kinds[side.idx()] == Some(moved.kind));
        if captured.is_empty() && !pawn_move {
            self.halfmove = self.halfmove.saturating_add(1);
        } else {
            // A pawn drop is zeroing; a drop of any other piece is just a quiet move.
            self.halfmove = 0;
        }
        if side == Side::Black {
            self.fullmove += 1;
        }
        self.turn = side.flip();
        self.hash ^= z.side;

        self.hashes.push(self.hash);
    }

    pub fn unmake(&mut self, _mv: Move, v: &Variant) {
        let u = self
            .undo
            .pop()
            .expect("unmake called without a matching make");
        let mv = u.mv;
        let from = mv.from();
        let to = mv.to();

        if mv.is_state_change() {
            self.turn = self.turn.flip();
            self.squares[u.captured_sq as usize] = u.captured;
            self.ep = u.ep;
            self.castling = u.castling;
            self.hash = u.hash;
            self.halfmove = u.halfmove;
            self.fullmove = u.fullmove;
            self.hashes.pop();
            return;
        }

        self.turn = self.turn.flip();
        if v.drops {
            if mv.is_drop() {
                self.add_hand_raw(self.turn, mv.aux());
            }
            if !u.captured.is_empty() && !v.piece(u.captured.side(), u.captured.kind).royal {
                self.remove_hand_raw(self.turn, hand_kind(v, self.turn, u.captured));
            }
        }
        let placed = self.square(to);
        self.squares[to as usize] = Piece::EMPTY;
        self.remove_piece(placed, to, v);
        if !mv.is_drop() {
            self.squares[from as usize] = u.moved;
            self.add_piece(u.moved, from, v);
        }
        if !u.captured.is_empty() {
            self.squares[u.captured_sq as usize] = u.captured;
            self.add_piece(u.captured, u.captured_sq, v);
        }
        if mv.is_castle() {
            if let Some(spec) = v.castlings.get(mv.aux() as usize) {
                let (rook_from, rook_to) = (spec.rook_from, spec.rook_to);
                let rook = self.square(rook_to);
                self.squares[rook_to as usize] = Piece::EMPTY;
                self.remove_piece(rook, rook_to, v);
                self.squares[rook_from as usize] = rook;
                self.add_piece(rook, rook_from, v);
            }
        }
        self.ep = u.ep;
        self.castling = u.castling;
        self.hash = u.hash;
        self.halfmove = u.halfmove;
        self.fullmove = u.fullmove;
        self.hashes.pop();
    }

    /// Play a null move (a pass).
    ///
    /// The caller has checked that the side to move is not in check, that the opponent will
    /// not be in check either, and that the rules allow a pass.
    pub fn make_null(&mut self) {
        self.undo.push(Undo {
            mv: Move::NONE,
            moved: Piece::EMPTY,
            captured: Piece::EMPTY,
            captured_sq: NO_SQ,
            ep: self.ep,
            castling: self.castling,
            hash: self.hash,
            halfmove: self.halfmove,
            fullmove: self.fullmove,
        });
        let z = zobrist();
        if let Some(ep) = self.ep {
            self.hash ^= z.ep[ep as usize];
            self.ep = None;
        }
        if self.turn == Side::Black {
            self.fullmove += 1;
        }
        self.turn = self.turn.flip();
        self.hash ^= z.side;
        self.halfmove = self.halfmove.saturating_add(1);
        self.hashes.push(self.hash);
    }

    /// Take back a null move. `unmake` is for real moves only.
    pub fn unmake_null(&mut self) {
        let u = self
            .undo
            .pop()
            .expect("unmake_null called without a matching make_null");
        debug_assert_eq!(u.mv, Move::NONE, "unmake_null after a real move");
        debug_assert!(u.moved.is_empty() && u.captured.is_empty());
        self.turn = self.turn.flip();
        self.ep = u.ep;
        self.castling = u.castling;
        self.hash = u.hash;
        self.halfmove = u.halfmove;
        self.fullmove = u.fullmove;
        self.hashes.pop();
    }

    /// Is a royal piece of `side` missing from the board?
    pub fn has_royal(&self, side: Side) -> bool {
        !self.royals[side.idx()].is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variant;

    #[test]
    fn a_state_change_expires_en_passant() {
        let v = variant::orthodox();
        let mut pos =
            Position::from_fen("4k3/8/8/3pP3/8/8/8/4K1B1 w - d6 0 1", &v).expect("valid FEN");
        let ep = pos.ep;
        assert!(ep.is_some(), "the FEN must carry the target");
        let sq = pos.geom.parse_sq("g1").expect("g1");
        let mv = Move::state_change(sq, sq, 7);

        pos.make(mv, &v);
        assert_eq!(pos.ep, None, "a rule action must clear the target");
        assert_eq!(pos.hash(), pos.computed_hash());
        assert_eq!(pos.fen(&v).split_whitespace().nth(3), Some("-"));

        pos.unmake(mv, &v);
        assert_eq!(pos.ep, ep, "unmake must restore the target");
        assert_eq!(pos.hash(), pos.computed_hash());
    }

    #[test]
    fn any_state_value_round_trips_through_a_state_change_move() {
        let v = variant::orthodox();
        let mut pos =
            Position::from_fen("4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1", &v).expect("valid FEN");
        let from = pos.geom.parse_sq("c3").expect("c3");
        let to = pos.geom.parse_sq("d4").expect("d4");
        let hash = pos.hash();

        // The engine knows nothing about what state 7 means; it stores and hashes it.
        let mv = Move::state_change(from, to, 7);
        pos.make(mv, &v);
        assert_eq!(pos.square(to).state, 7);
        assert_ne!(pos.hash(), hash);
        assert_eq!(pos.last_captured(), None);

        pos.unmake(mv, &v);
        assert_eq!(pos.hash(), hash);
        assert_eq!(pos.square(to).state, STATE_CLEAN);
    }
}
