//! Load a variant from a small, dependency-free TOML subset.
//!
//! The format is deliberately narrow: a board, one mirrored piece list, a start FEN, ordinary
//! pawn/drop/promotion options, and explicit castling geometry. A file is data only; rule hooks
//! that need Rust stay in [`crate::rules`].
//!
//! ```toml
//! [variant]
//! name = "archbishop-lite"
//! start_fen = "4k3/8/8/8/8/8/8/R3K3 w - - 0 1"
//!
//! [board]
//! width = 8
//! height = 8
//!
//! [rules]
//! double_push = false
//! en_passant = false
//! promotions = "ra"
//!
//! [castling.kingside]
//! side = "white"
//! king_from = "e1"
//! king_to = "g1"
//! rook_from = "h1"
//! rook_to = "f1"
//!
//! [pieces.king]
//! symbol = "k"
//! betza = "K"
//! royal = true
//!
//! [pieces.rook]
//! betza = "R"
//! value = 500
//!
//! [pieces.archbishop]
//! betza = "BN"
//! value = 750
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::board::{Geometry, Sq};
use crate::eval::{EvalWeights, PlayWeights};
use crate::piece::{parse_atoms, PieceSpec, Side};
use crate::rules::{GameRules, StandardRules};
use crate::variant::{mirrored, CastlingSpec, Variant};
use crate::weights::WeightSet;

/// Load a variant file and return its rules.
pub fn load(path: &str) -> Result<Box<dyn GameRules>, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read variant file {path:?}: {e}"))?;
    let fallback = Path::new(path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("custom");
    parse(&text, fallback)
}

/// Parse variant-file text. `fallback_name` is used when `[variant] name` is omitted.
pub fn parse(text: &str, fallback_name: &str) -> Result<Box<dyn GameRules>, String> {
    let mut current: Option<Section> = None;
    let mut keys = BTreeSet::new();
    let mut seen_sections = BTreeSet::new();
    let mut variant_name = None;
    let mut start_fen = None;
    let mut width = None;
    let mut height = None;
    let mut double_push = false;
    let mut en_passant = false;
    let mut drops = false;
    let mut promotions = None;
    let mut max_halfmoves = None;
    let mut pieces: Vec<PieceBuilder> = Vec::new();
    let mut piece_names = BTreeSet::new();
    let mut castlings: Vec<CastlingBuilder> = Vec::new();
    let mut castling_names = BTreeSet::new();
    let mut weights = EvalWeights::default();
    let mut play = PlayWeights::default();
    let mut eval_pieces: Vec<(String, i64, usize)> = Vec::new();
    let mut play_pieces: Vec<(String, i64, usize)> = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') {
                return Err(format!("line {line_number}: unterminated section header"));
            }
            let section = match parse_section(&line[1..line.len() - 1], line_number)? {
                SectionName::Variant => Section::Variant,
                SectionName::Board => Section::Board,
                SectionName::Rules => Section::Rules,
                SectionName::Eval => Section::Eval,
                SectionName::Play => Section::Play,
                SectionName::EvalPieces => Section::EvalPieces,
                SectionName::PlayPieces => Section::PlayPieces,
                SectionName::Piece(name) => {
                    let key = name.to_ascii_lowercase();
                    if !piece_names.insert(key) {
                        return Err(format!("line {line_number}: duplicate piece name {name:?}"));
                    }
                    pieces.push(PieceBuilder {
                        name: name.to_string(),
                        ..PieceBuilder::default()
                    });
                    Section::Piece(pieces.len() - 1)
                }
                SectionName::Castling(name) => {
                    let key = name.to_ascii_lowercase();
                    if !castling_names.insert(key) {
                        return Err(format!(
                            "line {line_number}: duplicate castling name {name:?}"
                        ));
                    }
                    castlings.push(CastlingBuilder {
                        name: name.to_string(),
                        ..CastlingBuilder::default()
                    });
                    Section::Castling(castlings.len() - 1)
                }
            };
            let section_key = match section {
                Section::Variant => "variant".to_string(),
                Section::Board => "board".to_string(),
                Section::Rules => "rules".to_string(),
                Section::Eval => "eval".to_string(),
                Section::Play => "play".to_string(),
                Section::EvalPieces => "eval.pieces".to_string(),
                Section::PlayPieces => "play.pieces".to_string(),
                Section::Piece(index) => {
                    format!("pieces.{}", pieces[index].name.to_ascii_lowercase())
                }
                Section::Castling(index) => {
                    format!("castling.{}", castlings[index].name.to_ascii_lowercase())
                }
            };
            if !seen_sections.insert(section_key.clone()) {
                return Err(format!(
                    "line {line_number}: duplicate section [{section_key}]"
                ));
            }
            current = Some(section);
            keys.clear();
            continue;
        }

        let (key, raw_value) =
            split_key_value(line).map_err(|message| format!("line {line_number}: {message}"))?;
        if !keys.insert(key.to_string()) {
            return Err(format!("line {line_number}: duplicate key {key:?}"));
        }
        let Some(section) = current else {
            return Err(format!(
                "line {line_number}: key {key:?} is outside a section"
            ));
        };
        let value =
            parse_value(raw_value).map_err(|message| format!("line {line_number}: {message}"))?;
        match section {
            Section::Variant => match key {
                "name" => variant_name = Some(value.text(key, line_number)?),
                "start_fen" => start_fen = Some(value.text(key, line_number)?),
                _ => return Err(format!("line {line_number}: unknown [variant] key {key:?}")),
            },
            Section::Board => match key {
                "width" => width = Some(as_u8(value, key, line_number)?),
                "height" => height = Some(as_u8(value, key, line_number)?),
                _ => {
                    return Err(format!("line {line_number}: unknown [board] key {key:?}"));
                }
            },
            Section::Rules => match key {
                "double_push" => double_push = value.boolean(key, line_number)?,
                "en_passant" => en_passant = value.boolean(key, line_number)?,
                "drops" => drops = value.boolean(key, line_number)?,
                "promotions" => promotions = Some(value.text(key, line_number)?),
                "max_halfmoves" => {
                    let number = value.integer(key, line_number)?;
                    max_halfmoves = Some(u32::try_from(number).map_err(|_| {
                        format!("line {line_number}: {key} needs a non-negative integer")
                    })?);
                }
                _ => {
                    return Err(format!("line {line_number}: unknown [rules] key {key:?}"));
                }
            },
            Section::Eval => {
                let number = value.integer(key, line_number)?;
                weights
                    .set(key, number)
                    .map_err(|message| format!("line {line_number}: {message}"))?;
            }
            Section::Play => {
                let number = value.integer(key, line_number)?;
                play.set(key, number)
                    .map_err(|message| format!("line {line_number}: {message}"))?;
            }
            Section::EvalPieces => {
                let number = piece_weight(value, key, line_number)?;
                push_piece_row(&mut eval_pieces, key, number, line_number)?;
            }
            Section::PlayPieces => {
                let number = piece_weight(value, key, line_number)?;
                push_piece_row(&mut play_pieces, key, number, line_number)?;
            }
            Section::Castling(castling_index) => {
                let castling = &mut castlings[castling_index];
                match key {
                    "side" => {
                        let text = value.text(key, line_number)?;
                        castling.side = Some(match text.to_ascii_lowercase().as_str() {
                            "white" => Side::White,
                            "black" => Side::Black,
                            _ => {
                                return Err(format!(
                                "line {line_number}: castling side must be \"white\" or \"black\""
                            ))
                            }
                        });
                    }
                    "king_from" => castling.king_from = Some(value.text(key, line_number)?),
                    "king_to" => castling.king_to = Some(value.text(key, line_number)?),
                    "rook_from" => castling.rook_from = Some(value.text(key, line_number)?),
                    "rook_to" => castling.rook_to = Some(value.text(key, line_number)?),
                    _ => {
                        return Err(format!(
                            "line {line_number}: unknown [castling.*] key {key:?}"
                        ))
                    }
                }
            }
            Section::Piece(piece_index) => {
                let piece = &mut pieces[piece_index];
                match key {
                    "symbol" => {
                        let text = value.text(key, line_number)?;
                        let mut chars = text.chars();
                        let symbol = chars
                            .next()
                            .ok_or_else(|| format!("line {line_number}: symbol cannot be empty"))?;
                        if chars.next().is_some() {
                            return Err(format!(
                                "line {line_number}: symbol must be one character"
                            ));
                        }
                        piece.symbol = Some(symbol);
                    }
                    "betza" => piece.betza = Some(value.text(key, line_number)?),
                    "value" => {
                        let number = value.integer(key, line_number)?;
                        piece.value = i32::try_from(number)
                            .map_err(|_| format!("line {line_number}: value needs an integer"))?;
                    }
                    "royal" => piece.royal = value.boolean(key, line_number)?,
                    _ => {
                        return Err(format!(
                            "line {line_number}: unknown [pieces.*] key {key:?}"
                        ))
                    }
                }
            }
        }
    }

    let width = width.ok_or("[board] width is required")?;
    let height = height.ok_or("[board] height is required")?;
    let geom = Geometry::new(width, height)?;
    if width > 26 {
        return Err(format!(
            "board width {width} exceeds the 26 files that algebraic coordinates can name"
        ));
    }
    let start_fen = start_fen.ok_or("[variant] start_fen is required")?;
    let name = variant_name
        .or_else(|| {
            let trimmed = fallback_name.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .unwrap_or_else(|| "custom".to_string());
    if name.trim().is_empty() {
        return Err("[variant] name cannot be empty".into());
    }
    if pieces.is_empty() {
        return Err("variant needs at least one [pieces.NAME] section".into());
    }
    if pieces.len() > 31 {
        return Err(format!(
            "variant has {} piece kinds; at most 31 are supported",
            pieces.len()
        ));
    }

    let mut white = vec![empty_piece()];
    let mut symbols = BTreeSet::new();
    for piece in pieces {
        let symbol = match piece.symbol {
            Some(symbol) => symbol.to_ascii_lowercase(),
            None => piece
                .name
                .chars()
                .next()
                .filter(|c| c.is_ascii_alphabetic())
                .map(|c| c.to_ascii_lowercase())
                .ok_or_else(|| {
                    format!(
                        "piece {:?} needs a symbol (its name does not start with a letter)",
                        piece.name
                    )
                })?,
        };
        if !symbol.is_ascii_lowercase() {
            return Err(format!(
                "piece {:?} has symbol {symbol:?}; use a lowercase ASCII letter",
                piece.name
            ));
        }
        if !symbols.insert(symbol) {
            return Err(format!(
                "piece symbols must be unique; {symbol:?} is used twice"
            ));
        }
        let notation = piece
            .betza
            .ok_or_else(|| format!("piece {:?} needs a betza expression", piece.name))?;
        let atoms = parse_atoms(&notation)
            .map_err(|e| format!("piece {:?} has bad betza {notation:?}: {e}", piece.name))?;
        let mut spec = PieceSpec::new(symbol, &piece.name, piece.value, atoms);
        if piece.royal {
            spec = spec.royal();
        }
        white.push(spec);
    }

    let black = mirrored(&white);
    let mut variant =
        Variant::new(&name, width, height, white, black).with_pawns(double_push, en_passant);
    if drops {
        variant = variant.with_drops();
    }
    variant.weights = weights;
    variant.play = play;
    resolve_piece_weights(&mut variant, eval_pieces, "eval.pieces", true)?;
    resolve_piece_weights(&mut variant, play_pieces, "play.pieces", false)?;

    let mut seen_castling_direction = [[false; 2]; 2];
    for castling in castlings {
        let side = castling
            .side
            .ok_or_else(|| format!("castling {:?}: side is required", castling.name))?;
        let square = |key: &str, value: Option<String>| -> Result<Sq, String> {
            let text =
                value.ok_or_else(|| format!("castling {:?}: {key} is required", castling.name))?;
            geom.parse_sq(&text).ok_or_else(|| {
                format!(
                    "castling {:?}: {key} {text:?} is not a square on the {}x{} board",
                    castling.name, width, height
                )
            })
        };
        let spec = CastlingSpec::new(
            side,
            geom,
            square("king_from", castling.king_from)?,
            square("king_to", castling.king_to)?,
            square("rook_from", castling.rook_from)?,
            square("rook_to", castling.rook_to)?,
        )
        .map_err(|e| format!("castling {:?}: {e}", castling.name))?;
        let direction = spec.is_queenside(&geom) as usize;
        if seen_castling_direction[side.idx()][direction] {
            return Err(format!(
                "castling {:?}: {side} already has a {} castling",
                castling.name,
                if direction == 1 {
                    "queenside"
                } else {
                    "kingside"
                }
            ));
        }
        seen_castling_direction[side.idx()][direction] = true;
        variant = variant.with_castling(spec);
    }

    let promo_syms = match promotions {
        Some(text) => {
            let mut out = Vec::new();
            for ch in text.chars().filter(|c| !c.is_whitespace() && *c != ',') {
                let sym = ch.to_ascii_lowercase();
                let kind = variant.find_kind(Side::White, sym).ok_or_else(|| {
                    format!("promotion {sym:?} is not a white piece in this variant")
                })?;
                if kind == 0
                    || variant.pawn_kinds[Side::White.idx()] == Some(kind)
                    || variant.pieces[Side::White.idx()][kind as usize].royal
                {
                    return Err(format!(
                        "promotion {sym:?} must name a non-pawn, non-royal piece"
                    ));
                }
                if !out.contains(&sym) {
                    out.push(sym);
                }
            }
            out
        }
        None => variant.pieces[Side::White.idx()]
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(kind, piece)| {
                variant.pawn_kinds[Side::White.idx()] != Some(*kind as u8) && !piece.royal
            })
            .map(|(_, piece)| piece.sym)
            .collect(),
    };

    let rules = StandardRules::new(variant, &start_fen, promo_syms);
    let start = rules
        .position(&start_fen)
        .map_err(|e| format!("invalid start_fen {start_fen:?}: {e}"))?;
    for spec in &rules.variant().castlings {
        let king = start.square(spec.king_from);
        if king.is_empty()
            || king.side() != spec.side
            || !rules.variant().piece(spec.side, king.kind).royal
        {
            return Err(format!(
                "castling rule for {} to {}: start FEN needs a {} king on {}",
                start.geom.algebraic(spec.king_from),
                start.geom.algebraic(spec.king_to),
                spec.side,
                start.geom.algebraic(spec.king_from)
            ));
        }
        let rook = start.square(spec.rook_from);
        if rook.is_empty()
            || rook.side() != spec.side
            || rules.variant().piece(spec.side, rook.kind).royal
        {
            return Err(format!(
                "castling rook for {}: start FEN needs a non-royal {} piece on {}",
                start.geom.algebraic(spec.king_from),
                spec.side,
                start.geom.algebraic(spec.rook_from)
            ));
        }
    }
    if let Some(max) = max_halfmoves {
        Ok(Box::new(rules.with_max_halfmoves(max)))
    } else {
        Ok(Box::new(rules))
    }
}

/// Parse a weight file: the `[eval]`, `[play]`, `[eval.pieces]` and `[play.pieces]` sections
/// of a variant file without the board.
///
/// The line grammar, the fixed key names, their ranges and the error wording are the variant
/// file's, because those keys go through [`EvalWeights::set`] and [`PlayWeights::set`]. Piece
/// keys are range-checked here and resolved against a variant when the set is applied. A piece
/// key names its piece case-insensitively and must be writable as a bare key (no `#`, `=` or
/// `"`). Keys are kept in file order, so merging two files applies them in the order the caller
/// asked for.
pub fn parse_weights(text: &str) -> Result<WeightSet, String> {
    let mut set = WeightSet::default();
    let mut section: Option<&'static str> = None;
    let mut keys = BTreeSet::new();
    let mut seen_sections = BTreeSet::new();
    let mut eval = EvalWeights::default();
    let mut play = PlayWeights::default();
    for (index, raw) in text.lines().enumerate() {
        let line_number = index + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') {
                return Err(format!("line {line_number}: unterminated section header"));
            }
            let name = match parse_section(&line[1..line.len() - 1], line_number)? {
                SectionName::Eval => "eval",
                SectionName::Play => "play",
                SectionName::EvalPieces => "eval.pieces",
                SectionName::PlayPieces => "play.pieces",
                _ => {
                    return Err(format!(
                        "line {line_number}: a weight file holds only [eval], [play], \
                         [eval.pieces] and [play.pieces] sections"
                    ))
                }
            };
            if !seen_sections.insert(name) {
                return Err(format!("line {line_number}: duplicate section [{name}]"));
            }
            section = Some(name);
            keys.clear();
            continue;
        }
        let (key, raw_value) =
            split_key_value(line).map_err(|message| format!("line {line_number}: {message}"))?;
        let Some(name) = section else {
            return Err(format!(
                "line {line_number}: key {key:?} is outside a section"
            ));
        };
        let piece_section = name == "eval.pieces" || name == "play.pieces";
        let unique = if piece_section {
            key.to_ascii_lowercase()
        } else {
            key.to_string()
        };
        if !keys.insert(unique) {
            return Err(format!("line {line_number}: duplicate key {key:?}"));
        }
        let value =
            parse_value(raw_value).map_err(|message| format!("line {line_number}: {message}"))?;
        let number = value.integer(key, line_number)?;
        match name {
            "eval" => {
                eval.set(key, number)
                    .map_err(|message| format!("line {line_number}: {message}"))?;
                set.eval.push((key.to_string(), number));
            }
            "play" => {
                play.set(key, number)
                    .map_err(|message| format!("line {line_number}: {message}"))?;
                set.play.push((key.to_string(), number));
            }
            "eval.pieces" => {
                check_piece_range(key, number, line_number)?;
                set.eval_pieces.push((key.to_string(), number));
            }
            "play.pieces" => {
                check_piece_range(key, number, line_number)?;
                set.play_pieces.push((key.to_string(), number));
            }
            _ => unreachable!("parse_section accepts only the four weight sections"),
        }
    }
    Ok(set)
}

/// A per-piece weight is an integer in the same `-500..=500` range as a play key.
fn check_piece_range(key: &str, number: i64, line: usize) -> Result<(), String> {
    if !(-500..=500).contains(&number) {
        return Err(format!("line {line}: {key} must be between -500 and 500"));
    }
    Ok(())
}

fn piece_weight(value: Value, key: &str, line: usize) -> Result<i64, String> {
    let number = value.integer(key, line)?;
    check_piece_range(key, number, line)?;
    Ok(number)
}

fn push_piece_row(
    rows: &mut Vec<(String, i64, usize)>,
    name: &str,
    value: i64,
    line: usize,
) -> Result<(), String> {
    if rows.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(name)) {
        return Err(format!("line {line}: duplicate piece weight {name:?}"));
    }
    rows.push((name.to_string(), value, line));
    Ok(())
}

/// Turn the named rows of one section into per-side kind tables and store them on the variant.
fn resolve_piece_weights(
    variant: &mut Variant,
    rows: Vec<(String, i64, usize)>,
    section: &str,
    eval: bool,
) -> Result<(), String> {
    let table = variant
        .resolve_piece_rows(rows.iter().map(|(name, value, _)| (name.as_str(), *value)))
        .map_err(|missing| {
            format!(
                "line {}: unknown piece {:?} in [{section}] for variant {:?}",
                rows[missing.row].2, missing.name, variant.name
            )
        })?;
    if eval {
        variant.eval_piece_delta = table;
    } else {
        variant.play_piece_bonus = table;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Section {
    Variant,
    Board,
    Rules,
    Eval,
    Play,
    EvalPieces,
    PlayPieces,
    Piece(usize),
    Castling(usize),
}

enum SectionName<'a> {
    Variant,
    Board,
    Rules,
    Eval,
    Play,
    EvalPieces,
    PlayPieces,
    Piece(&'a str),
    Castling(&'a str),
}

fn parse_section(text: &str, line: usize) -> Result<SectionName<'_>, String> {
    let text = text.trim();
    match text {
        "variant" => Ok(SectionName::Variant),
        "board" => Ok(SectionName::Board),
        "rules" => Ok(SectionName::Rules),
        "eval" => Ok(SectionName::Eval),
        "play" => Ok(SectionName::Play),
        "eval.pieces" => Ok(SectionName::EvalPieces),
        "play.pieces" => Ok(SectionName::PlayPieces),
        _ => {
            if let Some(name) = text.strip_prefix("pieces.") {
                if name.is_empty() || name.contains('.') {
                    return Err(format!("line {line}: invalid piece section [{text}]"));
                }
                return Ok(SectionName::Piece(name));
            }
            if let Some(name) = text.strip_prefix("castling.") {
                if name.is_empty() || name.contains('.') {
                    return Err(format!("line {line}: invalid castling section [{text}]"));
                }
                return Ok(SectionName::Castling(name));
            }
            Err(format!("line {line}: unsupported section [{text}]"))
        }
    }
}

fn empty_piece() -> PieceSpec {
    PieceSpec::new(' ', "empty", 0, Vec::new())
}

#[derive(Default)]
struct PieceBuilder {
    name: String,
    symbol: Option<char>,
    betza: Option<String>,
    value: i32,
    royal: bool,
}

#[derive(Default)]
struct CastlingBuilder {
    name: String,
    side: Option<Side>,
    king_from: Option<String>,
    king_to: Option<String>,
    rook_from: Option<String>,
    rook_to: Option<String>,
}

enum Value {
    Text(String),
    Integer(i64),
    Boolean(bool),
}

impl Value {
    fn text(self, key: &str, line: usize) -> Result<String, String> {
        match self {
            Value::Text(text) => Ok(text),
            _ => Err(format!("line {line}: {key} needs a quoted string")),
        }
    }

    fn integer(self, key: &str, line: usize) -> Result<i64, String> {
        match self {
            Value::Integer(value) => Ok(value),
            _ => Err(format!("line {line}: {key} needs an integer")),
        }
    }

    fn boolean(self, key: &str, line: usize) -> Result<bool, String> {
        match self {
            Value::Boolean(value) => Ok(value),
            _ => Err(format!("line {line}: {key} needs true or false")),
        }
    }
}

fn as_u8(value: Value, key: &str, line: usize) -> Result<u8, String> {
    let number = value.integer(key, line)?;
    u8::try_from(number)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("line {line}: {key} needs an integer from 1 to 255"))
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if in_string && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            in_string = !in_string;
        } else if ch == '#' && !in_string {
            return &line[..index];
        }
    }
    line
}

fn split_key_value(line: &str) -> Result<(&str, &str), String> {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if in_string && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            in_string = !in_string;
        } else if ch == '=' && !in_string {
            let key = line[..index].trim();
            let value = line[index + 1..].trim();
            if key.is_empty() || value.is_empty() {
                return Err("expected key = value".into());
            }
            return Ok((key, value));
        }
    }
    Err("expected key = value".into())
}

fn parse_value(text: &str) -> Result<Value, String> {
    if text.starts_with('"') {
        return parse_string(text).map(Value::Text);
    }
    match text {
        "true" => Ok(Value::Boolean(true)),
        "false" => Ok(Value::Boolean(false)),
        _ => text
            .parse::<i64>()
            .map(Value::Integer)
            .map_err(|_| format!("unsupported value {text:?}")),
    }
}

fn parse_string(text: &str) -> Result<String, String> {
    if text.len() < 2 || !text.ends_with('"') {
        return Err("unterminated string".into());
    }
    let mut out = String::new();
    let mut chars = text[1..text.len() - 1].chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let escaped = chars.next().ok_or("string ends in a backslash")?;
        match escaped {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            other => return Err(format!("unsupported string escape \\{other}")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = r#"
[variant]
name = "archbishop-lite"
start_fen = "4k3/8/8/8/8/8/8/R3K3 w - - 0 1"

[board]
width = 8
height = 8

[rules]
promotions = "ra"

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.rook]
betza = "R"
value = 500

[pieces.archbishop]
betza = "BN"
value = 750
"#;

    #[test]
    fn reads_a_custom_board_and_pieces() {
        let rules = parse(SIMPLE, "fallback").unwrap();
        let variant = rules.variant();
        assert_eq!(rules.name(), "archbishop-lite");
        assert_eq!((variant.width, variant.height), (8, 8));
        assert_eq!(variant.find_kind(Side::White, 'a'), Some(3));
        assert_eq!(variant.pieces[Side::White.idx()][3].value, 750);
        assert!(variant.pieces[Side::White.idx()][1].royal);
        assert_eq!(
            rules.start_position().fen(variant),
            "4k3/8/8/8/8/8/8/R3K3 w - - 0 1"
        );
    }

    #[test]
    fn default_promotions_are_non_pawn_non_royal_pieces() {
        let text = SIMPLE
            .replace("promotions = \"ra\"\n", "")
            .replace(
                "[pieces.rook]",
                "[pieces.pawn]\nbetza = \"P\"\n\n[pieces.rook]",
            )
            .replace(
                "4k3/8/8/8/8/8/8/R3K3 w - - 0 1",
                "4k3/P7/8/8/8/8/8/4K3 w - - 0 1",
            );
        let rules = parse(&text, "fallback").unwrap();
        let mut pos = rules.start_position();
        let from = pos.geom.parse_sq("a7").unwrap();
        let to = pos.geom.parse_sq("a8").unwrap();
        let mut legal = Vec::new();
        crate::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let mv = legal
            .into_iter()
            .find(|mv| mv.from() == from && mv.to() == to)
            .expect("pawn can promote on a8");
        pos.make(mv, rules.variant());
        assert!(pos.last_move().unwrap().is_promotion());
        assert!(!pos.square(to).is_empty());
    }

    #[test]
    fn reads_a_non_standard_board_size() {
        let text = SIMPLE
            .replace("width = 8", "width = 5")
            .replace("height = 8", "height = 5")
            .replace("4k3/8/8/8/8/8/8/R3K3 w - - 0 1", "4k/5/5/5/R3K w - - 0 1");
        let rules = parse(&text, "fallback").unwrap();
        assert_eq!((rules.variant().width, rules.variant().height), (5, 5));
        assert_eq!(
            rules.start_position().fen(rules.variant()),
            "4k/5/5/5/R3K w - - 0 1"
        );
    }

    #[test]
    fn reads_drops_and_the_halfmove_limit() {
        let text = SIMPLE
            .replace("promotions = \"ra\"", "drops = true\nmax_halfmoves = 42")
            .replace(
                "4k3/8/8/8/8/8/8/R3K3 w - - 0 1",
                "4k3/8/8/8/8/8/8/R3K3 w - - 0 1 A",
            );
        let rules = parse(&text, "fallback").unwrap();
        assert!(rules.variant().drops);
        assert_eq!(rules.max_halfmoves(), 42);
        assert_eq!(rules.start_position().hand_count(Side::White, 3), 1);
    }

    #[test]
    fn rejects_duplicate_symbols() {
        let text = SIMPLE.replace(
            "[pieces.archbishop]\nbetza = \"BN\"",
            "[pieces.archbishop]\nsymbol = \"r\"\nbetza = \"BN\"",
        );
        assert!(parse(&text, "x")
            .err()
            .expect("duplicate symbols are rejected")
            .contains("unique"));
    }

    #[test]
    fn rejects_unknown_keys_and_bad_betza() {
        let unknown = SIMPLE.replace("value = 750", "valeu = 750");
        assert!(parse(&unknown, "x")
            .err()
            .expect("unknown keys are rejected")
            .contains("unknown"));
        let bad = SIMPLE.replace("betza = \"BN\"", "betza = \"?\"");
        assert!(parse(&bad, "x")
            .err()
            .expect("bad Betza is rejected")
            .contains("bad betza"));
    }

    #[test]
    fn requires_a_start_fen() {
        let text = SIMPLE.replace("start_fen = \"4k3/8/8/8/8/8/8/R3K3 w - - 0 1\"", "");
        assert!(parse(&text, "x")
            .err()
            .expect("a missing start FEN is rejected")
            .contains("start_fen"));
    }

    #[test]
    fn comments_and_escaped_strings_are_not_syntax() {
        let text = SIMPLE.replace(
            "name = \"archbishop-lite\"",
            "name = \"archbishop # lite\" # the hash is data",
        );
        let rules = parse(&text, "x").unwrap();
        assert_eq!(rules.name(), "archbishop # lite");
    }
}
