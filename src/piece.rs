//! Pieces are data: a piece is a list of movement atoms plus a value, a symbol and a royal flag.
//!
//! Pieces can be described with a small Betza-style notation (see [`parse_atoms`]) or built
//! from atoms directly.

use std::fmt;

use crate::variant::cannon_atoms;

/// Which side a piece belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Side {
    White = 0,
    Black = 1,
}

impl Side {
    pub const ALL: [Side; 2] = [Side::White, Side::Black];

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub const fn flip(self) -> Side {
        match self {
            Side::White => Side::Black,
            Side::Black => Side::White,
        }
    }

    /// Rank index of the side's back rank on a board of height `h`.
    pub const fn back_rank(self, h: u8) -> u8 {
        match self {
            Side::White => 0,
            Side::Black => h - 1,
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::White => "white",
            Side::Black => "black",
        })
    }
}

/// Which kinds of moves an atom may make.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cap {
    /// Both quiet moves and captures.
    Any,
    /// Captures only.
    Only,
    /// Quiet moves only (never attacks a square for check purposes).
    Not,
}

/// How an atom travels.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum AtomKind {
    /// A single jump to `(dx, dy)` (knight, camel, ...).
    Leap,
    /// A ray in direction `(dx, dy)`, optionally limited in steps.
    Slide,
    /// Jump over exactly one occupied square ("screen"), then continue (cannon, grasshopper).
    Hop,
}

/// One movement direction/rule of a piece.
///
/// `range == 0` means "unlimited" for slides and hops. Leaps ignore the range.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Atom {
    pub kind: AtomKind,
    pub dx: i8,
    pub dy: i8,
    pub range: u8,
    pub cap: Cap,
}

impl Atom {
    pub const fn leap(dx: i8, dy: i8) -> Atom {
        Atom {
            kind: AtomKind::Leap,
            dx,
            dy,
            range: 0,
            cap: Cap::Any,
        }
    }

    pub const fn slide(dx: i8, dy: i8, range: u8) -> Atom {
        Atom {
            kind: AtomKind::Slide,
            dx,
            dy,
            range,
            cap: Cap::Any,
        }
    }

    pub const fn hop(dx: i8, dy: i8, range: u8) -> Atom {
        Atom {
            kind: AtomKind::Hop,
            dx,
            dy,
            range,
            cap: Cap::Any,
        }
    }

    pub const fn with_cap(mut self, cap: Cap) -> Atom {
        self.cap = cap;
        self
    }

    /// The same atom for the other side: `dy` is flipped.
    pub const fn mirrored(self) -> Atom {
        Atom {
            dy: -self.dy,
            ..self
        }
    }
}

/// A piece definition. `kind` ids are indices into a variant's per-side piece table.
#[derive(Clone, Debug)]
pub struct PieceSpec {
    pub name: String,
    /// Lowercase ASCII FEN symbol; white prints it uppercase, black lowercase.
    pub sym: char,
    /// Centipawn-ish value used by the evaluator.
    pub value: i32,
    pub atoms: Vec<Atom>,
    /// Royal pieces must never be left attacked; losing one ends the game.
    pub royal: bool,
}

impl PieceSpec {
    pub fn new(sym: char, name: &str, value: i32, atoms: Vec<Atom>) -> PieceSpec {
        PieceSpec {
            name: name.to_string(),
            sym,
            value,
            atoms,
            royal: false,
        }
    }

    /// Build a piece from Betza-style notation, e.g. `"N"` (knight), `"BN"` (archbishop),
    /// `"fR"` (forward rook).
    pub fn betza(sym: char, name: &str, value: i32, notation: &str) -> PieceSpec {
        let atoms = parse_atoms(notation)
            .unwrap_or_else(|e| panic!("bad Betza notation {notation:?} for {name}: {e}"));
        PieceSpec::new(sym, name, value, atoms)
    }

    pub fn royal(mut self) -> PieceSpec {
        self.royal = true;
        self
    }

    /// The same piece for the other side (all atoms rank-mirrored).
    pub fn mirrored(&self) -> PieceSpec {
        PieceSpec {
            name: self.name.clone(),
            sym: self.sym,
            value: self.value,
            atoms: self.atoms.iter().map(|a| a.mirrored()).collect(),
            royal: self.royal,
        }
    }
}

/// Expand one base atom letter into `(kind, dx, dy)` entries.
fn base_atoms(letter: char) -> Result<Vec<(AtomKind, i8, i8)>, String> {
    use AtomKind::{Leap, Slide};
    let mut v: Vec<(AtomKind, i8, i8)> = match letter {
        'W' => vec![(Leap, 1, 0), (Leap, -1, 0), (Leap, 0, 1), (Leap, 0, -1)],
        'F' => vec![(Leap, 1, 1), (Leap, 1, -1), (Leap, -1, 1), (Leap, -1, -1)],
        'N' => vec![
            (Leap, 1, 2),
            (Leap, 2, 1),
            (Leap, -1, 2),
            (Leap, -2, 1),
            (Leap, 1, -2),
            (Leap, 2, -1),
            (Leap, -1, -2),
            (Leap, -2, -1),
        ],
        'D' => vec![(Leap, 2, 0), (Leap, -2, 0), (Leap, 0, 2), (Leap, 0, -2)],
        'A' => vec![(Leap, 2, 2), (Leap, 2, -2), (Leap, -2, 2), (Leap, -2, -2)],
        'C' => vec![
            (Leap, 3, 1),
            (Leap, 1, 3),
            (Leap, -1, 3),
            (Leap, -3, 1),
            (Leap, 3, -1),
            (Leap, 1, -3),
            (Leap, -1, -3),
            (Leap, -3, -1),
        ],
        'Z' => vec![
            (Leap, 3, 2),
            (Leap, 2, 3),
            (Leap, -2, 3),
            (Leap, -3, 2),
            (Leap, 3, -2),
            (Leap, 2, -3),
            (Leap, -2, -3),
            (Leap, -3, -2),
        ],
        'R' => vec![(Slide, 1, 0), (Slide, -1, 0), (Slide, 0, 1), (Slide, 0, -1)],
        'B' => vec![
            (Slide, 1, 1),
            (Slide, 1, -1),
            (Slide, -1, 1),
            (Slide, -1, -1),
        ],
        'Q' => vec![
            (Slide, 1, 0),
            (Slide, -1, 0),
            (Slide, 0, 1),
            (Slide, 0, -1),
            (Slide, 1, 1),
            (Slide, 1, -1),
            (Slide, -1, 1),
            (Slide, -1, -1),
        ],
        'K' => vec![
            (Leap, 1, 0),
            (Leap, -1, 0),
            (Leap, 0, 1),
            (Leap, 0, -1),
            (Leap, 1, 1),
            (Leap, 1, -1),
            (Leap, -1, 1),
            (Leap, -1, -1),
        ],
        'G' => vec![
            (AtomKind::Hop, 1, 0),
            (AtomKind::Hop, -1, 0),
            (AtomKind::Hop, 0, 1),
            (AtomKind::Hop, 0, -1),
        ],
        _ => return Err(format!("unknown atom letter {letter:?}")),
    };
    v.sort();
    v.dedup();
    Ok(v)
}

/// Does an atom direction survive the `f`/`b`/`l`/`r` modifiers?
fn direction_allowed(
    dx: i8,
    dy: i8,
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
) -> bool {
    !(forward && dy <= 0) && !(backward && dy >= 0) && !(left && dx >= 0) && !(right && dx <= 0)
}

/// Parse Betza-style piece notation into atoms.
///
/// Supported base letters:
///
/// | letter | piece | movement |
/// |--------|-------|----------|
/// | `W` | wazir | orthogonal steps |
/// | `F` | fers | diagonal steps |
/// | `N` | knight | (1,2) jumps |
/// | `D` | dabbaba | (2,0) jumps |
/// | `A` | alfil | (2,2) jumps |
/// | `C` | camel | (3,1) jumps |
/// | `Z` | zebra | (3,2) jumps |
/// | `R` | rook | orthogonal rays |
/// | `B` | bishop | diagonal rays |
/// | `Q` | queen | rook + bishop |
/// | `K` | king | wazir + fers |
/// | `P` | pawn | forward step, forward-diagonal captures |
/// | `G` | grasshopper | hops over one screen, lands one square past it (`G3`: up to three) |
/// | `H` | cannon | slides quietly to a screen, captures the first piece past it (`H3`: up to three) |
///
/// Prefixes: `f`/`b`/`l`/`r` keep only atoms pointing forward/backward/left/right, `m` makes
/// an atom quiet-only, `c` makes it capture-only. Digits after a ray atom limit its range,
/// e.g. `R2` = rook limited to two steps. `mH` keeps only a cannon's quiet slide, `cH` only its
/// capture over the screen.
pub fn parse_atoms(notation: &str) -> Result<Vec<Atom>, String> {
    let chars: Vec<char> = notation.chars().filter(|c| !c.is_whitespace()).collect();
    let mut atoms = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let (mut forward, mut backward, mut left, mut right) = (false, false, false, false);
        let (mut quiet_only, mut capture_only) = (false, false);
        loop {
            let Some(&c) = chars.get(i) else {
                return Err("notation ends in modifiers".into());
            };
            match c {
                'f' => forward = true,
                'b' => backward = true,
                'l' => left = true,
                'r' => right = true,
                'm' => quiet_only = true,
                'c' => capture_only = true,
                _ => break,
            }
            i += 1;
        }
        if quiet_only && capture_only {
            return Err("atom cannot be both quiet-only and capture-only".into());
        }
        let letter = chars[i];
        i += 1;
        let mut digits = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            digits.push(chars[i]);
            i += 1;
        }
        let range: u8 = if digits.is_empty() {
            0
        } else {
            digits
                .parse()
                .map_err(|_| format!("bad range {digits:?}"))?
        };

        if letter == 'P' {
            atoms.push(Atom::leap(0, 1));
            atoms.push(Atom::leap(1, 1).with_cap(Cap::Only));
            atoms.push(Atom::leap(-1, 1).with_cap(Cap::Only));
            continue;
        }

        if letter == 'H' {
            // A cannon is two rules at once: a quiet slide up to the screen and a hop that
            // captures the first piece past it. `m`/`c` keep only one half.
            let before = atoms.len();
            for atom in cannon_atoms() {
                if !direction_allowed(atom.dx, atom.dy, forward, backward, left, right) {
                    continue;
                }
                if (quiet_only && atom.cap != Cap::Not) || (capture_only && atom.cap == Cap::Not) {
                    continue;
                }
                let r = if atom.kind == AtomKind::Hop && !digits.is_empty() {
                    range
                } else {
                    atom.range
                };
                atoms.push(Atom { range: r, ..atom });
            }
            if atoms.len() == before {
                return Err("H has no atoms left after its modifiers".into());
            }
            continue;
        }

        for (kind, dx, dy) in base_atoms(letter)? {
            if !direction_allowed(dx, dy, forward, backward, left, right) {
                continue;
            }
            let cap = if quiet_only {
                Cap::Not
            } else if capture_only {
                Cap::Only
            } else {
                Cap::Any
            };
            let r = if kind == AtomKind::Leap {
                0
            } else if !digits.is_empty() {
                range
            } else if letter == 'G' {
                1
            } else {
                0
            };
            atoms.push(Atom {
                kind,
                dx,
                dy,
                range: r,
                cap,
            });
        }
    }
    if atoms.is_empty() {
        return Err("notation has no movement atoms".into());
    }
    Ok(atoms)
}
