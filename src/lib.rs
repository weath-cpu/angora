//! # Angora
//!
//! An ultra-flexible chess engine. Boards, armies, piece movements and special moves are data;
//! anything irregular is a [`rules::GameRules`] hook. The search never knows the variant.

pub mod antichess;
pub mod board;
pub mod eval;
pub mod matches;
pub mod movegen;
pub mod perft;
pub mod pgn;
pub mod piece;
pub mod predator;
pub mod remorse;
pub mod replay;
pub mod rules;
pub mod search;
pub mod see;
pub mod tactics;
pub mod tt;
pub mod uci;
pub mod variant;
pub mod variant_file;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
pub mod weights;

pub use board::{Geometry, Move, Piece, Position, Sq, NO_SQ};
pub use piece::{Atom, AtomKind, Cap, PieceSpec, Side};
pub use rules::{DrawReason, GameRules, Outcome, WinReason};
pub use search::{search, Limits, SearchResult, MATE};
pub use see::see;
pub use variant::{CastlingSpec, Variant};

/// Version string reported by the CLI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
