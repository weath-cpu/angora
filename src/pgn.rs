//! PGN and standard algebraic notation.
//!
//! One [`san`] implementation formats a legal move and one [`parse_san`] implementation
//! resolves a SAN token against the legal moves, so PGN reading and writing share the same
//! rules. The PGN reader replays every move against a fresh board and rejects malformed or
//! illegal games instead of skipping a move. Comments, nested variations, NAGs and move
//! numbers are accepted on input; writing emits canonical SAN with a Result tag.

use std::fs;

use crate::board::{Move, Position};
use crate::movegen;
use crate::piece::Side;
use crate::rules::GameRules;
use crate::variant::Variant;

/// One PGN game after it has been replayed and validated.
#[derive(Clone, Debug)]
pub struct Game {
    pub tags: Vec<(String, String)>,
    pub start_fen: String,
    pub moves: Vec<Move>,
    pub result: String,
}

/// Read and replay every game in `path`.
pub fn read(path: &str, rules: &dyn GameRules) -> Result<Vec<Game>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read PGN {path:?}: {e}"))?;
    parse(&text, rules).map_err(|e| format!("{path}: {e}"))
}

/// Write every game in canonical PGN form.
pub fn write(games: &[Game], rules: &dyn GameRules) -> Result<String, String> {
    let mut out = String::new();
    for game in games {
        write_game(&mut out, game, rules)?;
    }
    Ok(out)
}

/// Parse PGN text and replay every move against `rules`.
pub fn parse(text: &str, rules: &dyn GameRules) -> Result<Vec<Game>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut games = Vec::new();
    let mut builder = Builder::default();
    let mut cleaner = Cleaner::default();
    let mut in_moves = false;

    for (line_index, raw) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        if !cleaner.in_comment && cleaner.variation == 0 && trimmed.starts_with('[') {
            if in_moves {
                builder.finish(rules, &mut games)?;
                in_moves = false;
            }
            builder.tags.push(parse_tag(trimmed, line_number)?);
            continue;
        }

        let line = cleaner.clean(trimmed, line_number)?;
        if line.trim().is_empty() {
            continue;
        }
        in_moves = true;
        for token in line.split_whitespace() {
            if token == "$" || token.starts_with('$') || token == "e.p." || token == "..." {
                continue;
            }
            if is_result(token) {
                builder.result = token.to_string();
                builder.finish(rules, &mut games)?;
                in_moves = false;
                continue;
            }
            let Some(token) = strip_move_number(token) else {
                continue;
            };
            if token.is_empty() {
                continue;
            }
            let (start_fen, position) = builder.position(rules)?;
            let mv = parse_san(&position, rules, token)
                .map_err(|e| format!("line {line_number}: {e}"))?;
            let mut next = position.clone();
            next.make(mv, rules.variant());
            builder.start_fen = Some(start_fen);
            builder.moves.push(mv);
            builder.pos = Some(next);
        }
    }
    cleaner.finish()?;
    builder.finish(rules, &mut games)?;
    Ok(games)
}

/// Format a legal move as SAN, including disambiguation and check/mate suffix.
pub fn san(pos: &Position, rules: &dyn GameRules, mv: Move) -> Result<String, String> {
    let v = rules.variant();
    let legal = legal_moves(pos, rules);
    if !legal.contains(&mv) {
        return Err(format!("illegal move in {}", pos.fen(v)));
    }
    if mv.is_state_change() {
        return Err("state-change moves have no standard SAN representation".into());
    }

    let mut text = if mv.is_castle() {
        castle_text(pos, v, mv)?
    } else if mv.is_drop() {
        let kind = mv.aux();
        if kind == 0 {
            return Err("drop move has no piece".into());
        }
        format!(
            "{}@{}",
            v.piece(pos.turn, kind).sym.to_ascii_uppercase(),
            pos.geom.algebraic(mv.to())
        )
    } else {
        let piece = pos.square(mv.from());
        if piece.is_empty() {
            return Err("move starts from an empty square".into());
        }
        let capture = is_capture(pos, mv);
        let pawn = v.pawn_kinds[pos.turn.idx()] == Some(piece.kind);
        let mut text = String::new();
        if pawn {
            if capture {
                text.push((b'a' + pos.geom.x(mv.from())) as char);
                text.push('x');
            }
            text.push_str(&pos.geom.algebraic(mv.to()));
        } else {
            text.push(v.piece(pos.turn, piece.kind).sym.to_ascii_uppercase());
            text.push_str(&disambiguation(pos, &legal, mv));
            if capture {
                text.push('x');
            }
            text.push_str(&pos.geom.algebraic(mv.to()));
        }
        if mv.is_promotion() {
            text.push('=');
            text.push(v.piece(pos.turn, mv.promo()).sym.to_ascii_uppercase());
        }
        text
    };
    text.push_str(&check_suffix(pos, rules, mv));
    Ok(text)
}

/// Parse one SAN token into the unique legal move it names.
pub fn parse_san(pos: &Position, rules: &dyn GameRules, text: &str) -> Result<Move, String> {
    let v = rules.variant();
    let raw = text.trim();
    if raw.is_empty() {
        return Err("empty SAN token".into());
    }
    let text = strip_annotations(raw);
    if text.is_empty() {
        return Err(format!("SAN {raw:?} has no move"));
    }
    let legal = legal_moves(pos, rules);

    let normalized = text.replace('0', "O");
    if normalized == "O-O" || normalized == "O-O-O" {
        let long = normalized == "O-O-O";
        let mut candidates = legal
            .iter()
            .copied()
            .filter(|mv| mv.is_castle() && castle_is_queenside(pos, v, *mv) == long);
        return unique(candidates.next(), candidates.next(), raw, pos, v);
    }

    if let Some((piece_text, dest_text)) = text.split_once('@') {
        let piece_text = piece_text.trim();
        if piece_text.chars().count() != 1 {
            return Err(format!("drop SAN {raw:?} needs one piece letter"));
        }
        let ch = piece_text.chars().next().unwrap();
        let kind = v
            .find_kind(pos.turn, ch.to_ascii_lowercase())
            .ok_or_else(|| format!("unknown drop piece {ch:?}"))?;
        let to = pos
            .geom
            .parse_sq(dest_text)
            .ok_or_else(|| format!("bad drop square {dest_text:?}"))?;
        let mut candidates = legal
            .iter()
            .copied()
            .filter(|mv| mv.is_drop() && mv.aux() == kind && mv.to() == to);
        return unique(candidates.next(), candidates.next(), raw, pos, v);
    }

    let (body, promo) = match text.split_once('=') {
        Some((body, suffix)) => {
            let mut chars = suffix.chars();
            let ch = chars
                .next()
                .ok_or_else(|| format!("promotion in {raw:?} has no piece"))?;
            if chars.next().is_some() {
                return Err(format!("promotion in {raw:?} must name one piece"));
            }
            (body, Some(ch))
        }
        None => (text, None),
    };

    let (capture, core) = match body.split_once('x') {
        Some((prefix, destination)) => (true, format!("{prefix}{destination}")),
        None => (false, body.to_string()),
    };
    if !core.is_ascii() || core.len() < 2 {
        return Err(format!("SAN {raw:?} has no destination square"));
    }
    let split = core.len() - 2;
    let destination = &core[split..];
    let prefix = &core[..split];
    let to = pos
        .geom
        .parse_sq(destination)
        .ok_or_else(|| format!("bad destination square {destination:?}"))?;

    let mut piece_kind = None;
    let mut source_file = None;
    let mut source_rank = None;
    if let Some(first) = prefix.chars().next() {
        if first.is_ascii_uppercase() {
            let kind = v
                .find_kind(pos.turn, first.to_ascii_lowercase())
                .ok_or_else(|| format!("unknown piece {first:?} in SAN {raw:?}"))?;
            piece_kind = Some(kind);
            let rest = &prefix[1..];
            parse_disambiguation(rest, &mut source_file, &mut source_rank)?;
        } else {
            if capture {
                if prefix.len() != 1 || !prefix.chars().next().unwrap().is_ascii_alphabetic() {
                    return Err(format!("pawn capture SAN {raw:?} needs one source file"));
                }
                source_file = Some(prefix.as_bytes()[0] as char);
            } else if !prefix.is_empty() {
                return Err(format!("pawn SAN {raw:?} has an unexpected source"));
            }
        }
    } else if capture {
        return Err(format!("pawn capture SAN {raw:?} needs a source file"));
    }

    let pawn_kind = if piece_kind.is_none() {
        Some(
            v.pawn_kinds[pos.turn.idx()]
                .ok_or_else(|| format!("SAN {raw:?} names a pawn, but the variant has none"))?,
        )
    } else {
        None
    };
    let promo_kind = match promo {
        Some(sym) => {
            let kind = v
                .find_kind(pos.turn, sym.to_ascii_lowercase())
                .ok_or_else(|| format!("unknown promotion piece {sym:?}"))?;
            if kind == 0 || v.piece(pos.turn, kind).royal {
                return Err(format!("invalid promotion piece {sym:?}"));
            }
            Some(kind)
        }
        None => None,
    };

    let mut candidates = legal.iter().copied().filter(|mv| {
        if mv.is_drop() || mv.is_castle() || mv.is_state_change() || mv.to() != to {
            return false;
        }
        let piece = pos.square(mv.from());
        if piece.is_empty() {
            return false;
        }
        let kind = piece_kind
            .or(pawn_kind)
            .expect("piece or pawn kind is always selected");
        if piece.kind != kind {
            return false;
        }
        if is_capture(pos, *mv) != capture {
            return false;
        }
        if let Some(file) = source_file {
            if (b'a' + pos.geom.x(mv.from())) as char != file {
                return false;
            }
        }
        if let Some(rank) = source_rank {
            if pos.geom.y(mv.from()) + 1 != rank {
                return false;
            }
        }
        if let Some(promo) = promo_kind {
            mv.is_promotion() && mv.promo() == promo
        } else {
            !mv.is_promotion()
        }
    });
    unique(candidates.next(), candidates.next(), raw, pos, v)
}

fn unique(
    first: Option<Move>,
    second: Option<Move>,
    raw: &str,
    pos: &Position,
    v: &Variant,
) -> Result<Move, String> {
    match (first, second) {
        (None, _) => Err(format!("illegal SAN {raw:?} in {}", pos.fen(v))),
        (Some(mv), None) => Ok(mv),
        (Some(_), Some(_)) => Err(format!("ambiguous SAN {raw:?} in {}", pos.fen(v))),
    }
}

fn legal_moves(pos: &Position, rules: &dyn GameRules) -> Vec<Move> {
    let mut copy = pos.clone();
    let mut legal = Vec::new();
    movegen::generate_legal_into(&mut copy, rules, &mut legal);
    legal
}

fn is_capture(pos: &Position, mv: Move) -> bool {
    !mv.is_drop()
        && !mv.is_state_change()
        && (mv.is_en_passant() || !pos.square(mv.to()).is_empty())
}

fn castle_is_queenside(pos: &Position, v: &Variant, mv: Move) -> bool {
    v.castlings
        .get(mv.aux() as usize)
        .map(|spec| spec.is_queenside(&pos.geom))
        .unwrap_or_else(|| pos.geom.x(mv.to()) < pos.geom.x(mv.from()))
}

fn castle_text(pos: &Position, v: &Variant, mv: Move) -> Result<String, String> {
    let spec = v
        .castlings
        .get(mv.aux() as usize)
        .ok_or("castling move has no variant rule")?;
    Ok(if spec.is_queenside(&pos.geom) {
        "O-O-O".into()
    } else {
        "O-O".into()
    })
}

fn disambiguation(pos: &Position, legal: &[Move], mv: Move) -> String {
    let piece = pos.square(mv.from());
    let alternatives: Vec<Move> = legal
        .iter()
        .copied()
        .filter(|other| {
            *other != mv
                && !other.is_drop()
                && !other.is_castle()
                && !other.is_state_change()
                && other.to() == mv.to()
                && !pos.square(other.from()).is_empty()
                && pos.square(other.from()).kind == piece.kind
        })
        .collect();
    if alternatives.is_empty() {
        return String::new();
    }
    let file = pos.geom.x(mv.from());
    let rank = pos.geom.y(mv.from());
    if alternatives
        .iter()
        .all(|other| pos.geom.x(other.from()) != file)
    {
        return ((b'a' + file) as char).to_string();
    }
    if alternatives
        .iter()
        .all(|other| pos.geom.y(other.from()) != rank)
    {
        return (rank + 1).to_string();
    }
    format!("{}{}", (b'a' + file) as char, rank + 1)
}

fn check_suffix(pos: &Position, rules: &dyn GameRules, mv: Move) -> String {
    if !rules.checks_apply() {
        return String::new();
    }
    let v = rules.variant();
    let mut next = pos.clone();
    next.make(mv, v);
    if !movegen::in_check(&next, next.turn, v) {
        return String::new();
    }
    let mut mate_probe = next.clone();
    if movegen::has_legal_move(&mut mate_probe, rules) {
        "+".into()
    } else {
        "#".into()
    }
}

fn parse_disambiguation(
    rest: &str,
    file: &mut Option<char>,
    rank: &mut Option<u8>,
) -> Result<(), String> {
    match rest.len() {
        0 => Ok(()),
        1 => {
            let c = rest.chars().next().unwrap();
            if c.is_ascii_alphabetic() {
                *file = Some(c.to_ascii_lowercase());
                Ok(())
            } else if let Some(value) = c.to_digit(10) {
                *rank = Some(value as u8);
                Ok(())
            } else {
                Err(format!("bad SAN disambiguation {rest:?}"))
            }
        }
        2 => {
            let mut chars = rest.chars();
            let f = chars.next().unwrap();
            let r = chars.next().unwrap();
            if !f.is_ascii_alphabetic() {
                return Err(format!("bad SAN disambiguation {rest:?}"));
            }
            let Some(rank_value) = r.to_digit(10) else {
                return Err(format!("bad SAN disambiguation {rest:?}"));
            };
            *file = Some(f.to_ascii_lowercase());
            *rank = Some(rank_value as u8);
            Ok(())
        }
        _ => Err(format!("bad SAN disambiguation {rest:?}")),
    }
}

fn strip_annotations(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        if let Some(stripped) = text.strip_suffix("e.p.") {
            text = stripped.trim_end();
            continue;
        }
        if let Some(last) = text.chars().last() {
            if "+#!?".contains(last) {
                text = &text[..text.len() - last.len_utf8()];
                continue;
            }
        }
        break;
    }
    text
}

fn strip_move_number(token: &str) -> Option<&str> {
    let bytes = token.as_bytes();
    let mut digits = 0;
    while digits < bytes.len() && bytes[digits].is_ascii_digit() {
        digits += 1;
    }
    if digits == 0 || digits == bytes.len() || bytes[digits] != b'.' {
        return Some(token);
    }
    let mut dots = digits;
    while dots < bytes.len() && bytes[dots] == b'.' {
        dots += 1;
    }
    let rest = &token[dots..];
    if rest.is_empty() {
        None
    } else {
        Some(rest)
    }
}

fn is_result(token: &str) -> bool {
    matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*")
}

/// Remove comments and variations from a movetext line while keeping tag-free text.
#[derive(Default)]
struct Cleaner {
    in_comment: bool,
    variation: usize,
}

impl Cleaner {
    fn clean(&mut self, line: &str, line_number: usize) -> Result<String, String> {
        let mut out = String::new();
        for ch in line.chars() {
            if self.in_comment {
                if ch == '}' {
                    self.in_comment = false;
                }
                continue;
            }
            if self.variation > 0 {
                match ch {
                    '(' => self.variation += 1,
                    ')' => self.variation -= 1,
                    _ => {}
                }
                continue;
            }
            match ch {
                '{' => self.in_comment = true,
                ';' => break,
                '(' => self.variation = 1,
                ')' => {
                    return Err(format!("line {line_number}: unmatched ')' in movetext"));
                }
                _ => out.push(ch),
            }
        }
        Ok(out)
    }

    fn finish(&self) -> Result<(), String> {
        if self.in_comment {
            return Err("unterminated PGN comment".into());
        }
        if self.variation > 0 {
            return Err("unterminated PGN variation".into());
        }
        Ok(())
    }
}

/// A game being assembled from tags and SAN tokens.
#[derive(Default)]
struct Builder {
    tags: Vec<(String, String)>,
    start_fen: Option<String>,
    moves: Vec<Move>,
    pos: Option<Position>,
    result: String,
}

impl Builder {
    fn has_game(&self) -> bool {
        !self.tags.is_empty() || !self.moves.is_empty() || self.pos.is_some()
    }

    fn position(&mut self, rules: &dyn GameRules) -> Result<(String, Position), String> {
        if let Some(pos) = self.pos.as_ref() {
            return Ok((
                self.start_fen
                    .clone()
                    .unwrap_or_else(|| rules.start_fen().into()),
                pos.clone(),
            ));
        }
        let fen = self
            .tags
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("FEN"))
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| rules.start_fen().to_string());
        let pos = rules.position(&fen)?;
        self.start_fen = Some(fen.clone());
        self.pos = Some(pos.clone());
        Ok((fen, pos))
    }

    fn finish(&mut self, rules: &dyn GameRules, out: &mut Vec<Game>) -> Result<(), String> {
        if !self.has_game() {
            return Ok(());
        }
        let start_fen = self
            .start_fen
            .clone()
            .or_else(|| {
                self.tags
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case("FEN"))
                    .map(|(_, value)| value.clone())
            })
            .unwrap_or_else(|| rules.start_fen().to_string());
        // Validate a tagged-only game too, so a bad FEN is never silently written back.
        rules.position(&start_fen)?;
        let result = if self.result.is_empty() {
            self.tags
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("Result"))
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| "*".into())
        } else {
            self.result.clone()
        };
        out.push(Game {
            tags: std::mem::take(&mut self.tags),
            start_fen,
            moves: std::mem::take(&mut self.moves),
            result,
        });
        self.start_fen = None;
        self.pos = None;
        self.result.clear();
        Ok(())
    }
}

fn parse_tag(line: &str, line_number: usize) -> Result<(String, String), String> {
    let inner = line
        .strip_prefix('[')
        .and_then(|line| line.strip_suffix(']'))
        .ok_or_else(|| format!("line {line_number}: malformed tag pair"))?
        .trim();
    let key_end = inner
        .find(char::is_whitespace)
        .ok_or_else(|| format!("line {line_number}: tag has no value"))?;
    let key = inner[..key_end].trim();
    if key.is_empty() {
        return Err(format!("line {line_number}: tag has no name"));
    }
    let rest = inner[key_end..].trim();
    let mut chars = rest.chars();
    if chars.next() != Some('"') {
        return Err(format!(
            "line {line_number}: tag {key:?} needs a quoted value"
        ));
    }
    let mut value = String::new();
    let mut escaped = false;
    let mut closed = false;
    for ch in chars.by_ref() {
        if escaped {
            value.push(match ch {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            closed = true;
            break;
        } else {
            value.push(ch);
        }
    }
    if !closed {
        return Err(format!("line {line_number}: unterminated tag value"));
    }
    let trailing: String = chars.collect();
    if !trailing.trim().is_empty() {
        return Err(format!(
            "line {line_number}: unexpected text after tag {key:?}"
        ));
    }
    Ok((key.to_string(), value))
}

fn write_game(out: &mut String, game: &Game, rules: &dyn GameRules) -> Result<(), String> {
    let mut tags = game.tags.clone();
    if tags.is_empty() {
        tags.push(("Event".into(), "?".into()));
    }
    set_tag(&mut tags, "Result", &game.result);
    if game.start_fen != rules.start_fen() {
        set_tag(&mut tags, "SetUp", "1");
        set_tag(&mut tags, "FEN", &game.start_fen);
    }
    for (key, value) in &tags {
        out.push('[');
        out.push_str(key);
        out.push_str(" \"");
        out.push_str(&escape(value));
        out.push_str("\"]\n");
    }
    out.push('\n');

    let mut pos = rules.position(&game.start_fen)?;
    let mut line = String::new();
    for (index, &mv) in game.moves.iter().enumerate() {
        let text = san(&pos, rules, mv)?;
        // A duck turn is a piece move and a placement, so number the token that opens a turn
        // and let its placement follow unnumbered; every other variant keeps one number per
        // move pair, plus one for black when the game starts on black's move.
        let begins_turn = index == 0
            || match rules.variant().duck_kind {
                Some(_) => !pos.duck_pending,
                None => pos.turn == Side::White,
            };
        let token = match (begins_turn, pos.turn) {
            (false, _) => text,
            (true, Side::White) => format!("{}. {text}", pos.fullmove),
            (true, Side::Black) => format!("{}... {text}", pos.fullmove),
        };
        if !line.is_empty() && line.len() + token.len() + 1 > 79 {
            out.push_str(line.trim_end());
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&token);
        pos.make(mv, rules.variant());
    }
    if !line.is_empty() {
        out.push_str(line.trim_end());
        out.push(' ');
    }
    out.push_str(&game.result);
    out.push_str("\n\n");
    Ok(())
}

fn set_tag(tags: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some((_, old)) = tags
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
    {
        *old = value.to_string();
    } else {
        tags.push((key.to_string(), value.to_string()));
    }
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use crate::uci;

    fn rules() -> Box<dyn GameRules> {
        rules::find("orthodox").unwrap()
    }

    fn legal(pos: &Position, rules: &dyn GameRules) -> Vec<Move> {
        legal_moves(pos, rules)
    }

    fn find(pos: &Position, rules: &dyn GameRules, text: &str) -> Move {
        uci::parse_move(rules.variant(), pos, &legal(pos, rules), text)
            .unwrap_or_else(|| panic!("{text} is legal in {}", pos.fen(rules.variant())))
    }

    #[test]
    fn formats_and_parses_the_san_cases() {
        let rules = rules();
        let cases = [
            (
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                "e2e4",
                "e4",
            ),
            ("4k3/8/8/8/8/8/8/1N2KN2 w - - 0 1", "b1d2", "Nbd2"),
            ("4k3/8/8/8/8/R7/8/R3K3 w - - 0 1", "a1a2", "R1a2"),
            ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1g1", "O-O"),
            ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1c1", "O-O-O"),
            ("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6", "exd6"),
            ("4k3/8/8/8/4N3/8/5p2/4K3 w - - 0 1", "e4f2", "Nxf2"),
            ("8/P7/8/4k3/8/8/8/4K3 w - - 0 1", "a7a8q", "a8=Q"),
            ("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", "a1a8", "Ra8#"),
            ("4k3/8/8/8/8/8/8/4K1Q1 w - - 0 1", "g1g8", "Qg8+"),
        ];
        for (fen, uci_text, san_text) in cases {
            let pos = rules.position(fen).unwrap();
            let mv = find(&pos, rules.as_ref(), uci_text);
            assert_eq!(san(&pos, rules.as_ref(), mv).unwrap(), san_text, "{fen}");
            let parsed = parse_san(&pos, rules.as_ref(), san_text).unwrap();
            assert_eq!(parsed, mv, "{san_text} in {fen}");
        }
    }

    #[test]
    fn rejects_illegal_and_ambiguous_san() {
        let rules = rules();
        let start = rules.start_position();
        assert!(parse_san(&start, rules.as_ref(), "e5")
            .unwrap_err()
            .contains("illegal"));
        assert!(parse_san(&start, rules.as_ref(), "Nf3x")
            .unwrap_err()
            .contains("illegal"));
        let ambiguous = rules.position("4k3/8/8/8/8/8/8/1N2KN2 w - - 0 1").unwrap();
        assert!(parse_san(&ambiguous, rules.as_ref(), "Nd2")
            .unwrap_err()
            .contains("ambiguous"));
        assert!(parse_san(&start, rules.as_ref(), "O-O")
            .unwrap_err()
            .contains("illegal"));
    }

    #[test]
    fn replays_and_rewrites_a_pgn_game() {
        let rules = rules();
        let text = r#"
[Event "round trip"]
[Site "?"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 1-0
"#;
        let games = parse(text, rules.as_ref()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].moves.len(), 10);
        assert_eq!(games[0].result, "1-0");
        let written = write(&games, rules.as_ref()).unwrap();
        let again = parse(&written, rules.as_ref()).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].moves, games[0].moves);
        assert_eq!(again[0].result, "1-0");
    }

    #[test]
    fn accepts_comments_variations_and_a_fen_start() {
        let rules = rules();
        let text = r#"
[Event "setup"]
[SetUp "1"]
[FEN "4k3/4p3/8/8/8/8/4P3/4K3 w - - 0 1"]
[Result "*"]

1. e4 {a comment} (1... e5 2. Nf3) 1... e5 *
"#;
        let games = parse(text, rules.as_ref()).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].start_fen, "4k3/4p3/8/8/8/8/4P3/4K3 w - - 0 1");
        assert_eq!(games[0].moves.len(), 2);
        let written = write(&games, rules.as_ref()).unwrap();
        assert!(written.contains("[SetUp \"1\"]"));
        assert!(written.contains("[FEN \""));
        let again = parse(&written, rules.as_ref()).unwrap();
        assert_eq!(again[0].start_fen, games[0].start_fen);
        assert_eq!(again[0].moves, games[0].moves);
    }

    #[test]
    fn writes_a_black_to_move_start() {
        let rules = rules();
        let text = r#"
[Event "black" ]
[SetUp "1"]
[FEN "4k3/4p3/8/8/8/8/4P3/4K3 b - - 1 1"]
[Result "*"]

1... e5 *
"#;
        let games = parse(text, rules.as_ref()).unwrap();
        assert_eq!(games[0].moves.len(), 1);
        let written = write(&games, rules.as_ref()).unwrap();
        assert!(written.contains("1... e5"), "{written}");
        assert_eq!(
            parse(&written, rules.as_ref()).unwrap()[0].moves,
            games[0].moves
        );
    }

    #[test]
    fn reads_multiple_games() {
        let rules = rules();
        let text = r#"
[Event "one"]
[Result "1-0"]

1. e4 1-0

[Event "two"]
[Result "0-1"]

1. d4 0-1
"#;
        let games = parse(text, rules.as_ref()).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].moves.len(), 1);
        assert_eq!(games[1].moves.len(), 1);
        assert_eq!(games[1].result, "0-1");
        let written = write(&games, rules.as_ref()).unwrap();
        assert_eq!(parse(&written, rules.as_ref()).unwrap().len(), 2);
    }

    #[test]
    fn rejects_bad_pgn_moves_and_comments() {
        let rules = rules();
        assert!(parse(
            "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Qxf7 1-0",
            rules.as_ref()
        )
        .is_err());
        assert!(parse("1. e4 {lost 1-0", rules.as_ref())
            .unwrap_err()
            .contains("comment"));
        assert!(parse("1. e4 (1... e5 1-0", rules.as_ref())
            .unwrap_err()
            .contains("variation"));
        assert!(parse("[Event \"x\" junk]", rules.as_ref())
            .unwrap_err()
            .contains("unexpected text"));
    }
}
