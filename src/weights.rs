//! Weight sets as files: the weight half of a variant file without its board.
//!
//! The weights are variant data, so the only way to tune a built-in used to be to write a whole
//! variant file (board, army, start FEN and all) or to send one `setoption` per key. A weight
//! file is just the weight sections, so a tuned set can be kept beside the engine, shared
//! between variants, and combined: several files applied in order, with a later file overriding
//! the keys it names.
//!
//! ```toml
//! [play]
//! capture = 120   # take more material, even at some risk
//!
//! [eval]
//! mobility = 6    # value activity harder
//! ```
//!
//! Parsing is [`crate::variant_file::parse_weights`], so the fixed keys use a variant file's
//! grammar, names and errors. Piece rows are resolved when the set is applied, with their
//! section and variant named in the error.

use std::fs;

use crate::eval::{EvalWeights, PlayWeights};
use crate::rules::GameRules;
use crate::variant::{PieceWeights, Variant};

/// One weight set as a file names it: only the keys that file sets, in file order.
///
/// A set is a *patch*, not a full table, which is what makes merging meaningful: keys the file
/// does not name are absent, so an earlier file's value survives and a later file overrides only
/// what it says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightSet {
    pub eval: Vec<(String, i64)>,
    pub play: Vec<(String, i64)>,
    /// `[eval.pieces]` rows, by piece name.
    pub eval_pieces: Vec<(String, i64)>,
    /// `[play.pieces]` rows, by piece name.
    pub play_pieces: Vec<(String, i64)>,
}

/// The two resolved tables, eval deltas first and play bonuses second.
pub type PieceWeightTables = (PieceWeights, PieceWeights);

/// Resolve one piece-row table against a variant's own piece names, adding the weight-file
/// context to a missing name.
fn piece_table(
    rows: &[(String, i64)],
    variant: &Variant,
    section: &str,
) -> Result<PieceWeights, String> {
    piece_table_on(rows, variant, section, &[Vec::new(), Vec::new()])
}

/// Resolve rows on top of `base`, so a set patches the variant's own rows instead of
/// replacing them.
fn piece_table_on(
    rows: &[(String, i64)],
    variant: &Variant,
    section: &str,
    base: &PieceWeights,
) -> Result<PieceWeights, String> {
    variant
        .resolve_piece_rows_on(
            rows.iter().map(|(name, value)| (name.as_str(), *value)),
            base,
        )
        .map_err(|missing| {
            format!(
                "unknown piece {:?} in [{section}] for variant {:?}",
                missing.name, variant.name
            )
        })
}

impl WeightSet {
    /// Read a weight file.
    pub fn load(path: &str) -> Result<WeightSet, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("cannot read weight file {path:?}: {e}"))?;
        crate::variant_file::parse_weights(&text)
    }

    /// Parse weight-file text.
    pub fn parse(text: &str) -> Result<WeightSet, String> {
        crate::variant_file::parse_weights(text)
    }

    pub fn is_empty(&self) -> bool {
        self.eval.is_empty()
            && self.play.is_empty()
            && self.eval_pieces.is_empty()
            && self.play_pieces.is_empty()
    }

    /// Combine two sets: this one's keys first, then `other`'s, so `other` wins where they
    /// overlap. Applying the result in order reproduces exactly that precedence.
    pub fn merge(&mut self, other: &WeightSet) {
        self.eval.extend(other.eval.iter().cloned());
        self.play.extend(other.play.iter().cloned());
        self.eval_pieces.extend(other.eval_pieces.iter().cloned());
        self.play_pieces.extend(other.play_pieces.iter().cloned());
    }

    /// The full weight tables this set produces on top of `base`, in file order.
    ///
    /// A key is validated when the file is parsed, so an error here means the weight tables
    /// themselves disagree, which they cannot: the same generated `set` validates both.
    pub fn effective(
        &self,
        base: EvalWeights,
        play: PlayWeights,
    ) -> Result<(EvalWeights, PlayWeights), String> {
        let (mut eval, mut play) = (base, play);
        for (key, value) in &self.eval {
            eval.set(key, *value)?;
        }
        for (key, value) in &self.play {
            play.set(key, *value)?;
        }
        Ok((eval, play))
    }

    /// Write this set into `rules`, on top of the weights the rules already carry: a variant
    /// file's own `[eval]`/`[play]` stays the base and the CLI's set overrides what it names.
    pub fn apply(&self, rules: &mut dyn GameRules) -> Result<(), String> {
        let (eval, play) = (rules.variant().weights, rules.variant().play);
        let (eval, play) = self.effective(eval, play)?;
        let (eval_pieces, play_pieces) = {
            let v = rules.variant();
            (
                piece_table_on(&self.eval_pieces, v, "eval.pieces", &v.eval_piece_delta)?,
                piece_table_on(&self.play_pieces, v, "play.pieces", &v.play_piece_bonus)?,
            )
        };
        rules.set_weights(eval, play);
        rules.set_piece_weights(eval_pieces, play_pieces);
        Ok(())
    }

    /// Resolve the piece rows against `variant` as per-side kind vectors. Empty rows give
    /// empty vectors, so a variant without piece weights keeps the evaluator's fast path.
    pub fn piece_weights(&self, variant: &Variant) -> Result<PieceWeightTables, String> {
        let eval = piece_table(&self.eval_pieces, variant, "eval.pieces")?;
        let play = piece_table(&self.play_pieces, variant, "play.pieces")?;
        Ok((eval, play))
    }
}

/// Render a full weight table as a weight file: every key spelled out, in table order, so the
/// output reloads through [`WeightSet::load`] and can be edited by hand.
pub fn to_toml(eval: EvalWeights, play: PlayWeights) -> String {
    to_toml_with_pieces(eval, play, &[], &[])
}

/// Render a full table including the per-piece rows. Rows are printed in the order given; a
/// piece name must be writable as a bare key (no `#`, `=`, `"`), which every shipped name is.
pub fn to_toml_with_pieces(
    eval: EvalWeights,
    play: PlayWeights,
    eval_pieces: &[(String, i32)],
    play_pieces: &[(String, i32)],
) -> String {
    let mut out = String::from("[eval]\n");
    for &(key, _, _) in EvalWeights::KEYS {
        let value = eval.get(key).expect("KEYS names a weight");
        out.push_str(&format!("{key} = {value}\n"));
    }
    if !eval_pieces.is_empty() {
        out.push_str("\n[eval.pieces]\n");
        for (name, value) in eval_pieces {
            out.push_str(&format!("{name} = {value}\n"));
        }
    }
    out.push_str("\n[play]\n");
    for &(key, _, _) in PlayWeights::KEYS {
        let value = play.get(key).expect("KEYS names a weight");
        out.push_str(&format!("{key} = {value}\n"));
    }
    if !play_pieces.is_empty() {
        out.push_str("\n[play.pieces]\n");
        for (name, value) in play_pieces {
            out.push_str(&format!("{name} = {value}\n"));
        }
    }
    out
}

/// Write a weight file.
pub fn write(path: &str, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|e| format!("cannot write {path:?}: {e}"))
}
