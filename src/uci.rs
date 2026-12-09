//! UCI adapter: speak the protocol as an engine, and drive a foreign engine in matches.
//!
//! The server is the usual command loop (`uci`, `isready`, `position`, `go`, `quit`);
//! the client spawns a foreign process (`--engine CMD`) and asks it for a move. The rule set
//! is a `UCI_Variant` option over the built-ins, so a match between this engine and a copy of
//! itself can be played in any variant, not only the one this server was started in. Moves are
//! coordinate strings (`e2e4`, `e7e8q`), so a promotion carries its piece letter. A malformed
//! `position` is reported with `info string` and the previous position is kept; it does not
//! terminate the server.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::board::{Move, Position};
use crate::eval::{EvalWeights, PlayWeights};
use crate::movegen;
use crate::piece::Side;
use crate::rules::{self, GameRules};
use crate::search::{self, Limits, SearchResult};
use crate::variant::Variant;

/// The UCI text for `mv` in `pos`, e.g. `e2e4` or `a7a8q`.
pub fn move_text(pos: &Position, v: &Variant, mv: Move) -> String {
    if mv.is_drop() {
        return format!(
            "{}@{}",
            v.piece(pos.turn, mv.aux()).sym.to_ascii_uppercase(),
            pos.geom.algebraic(mv.to())
        );
    }
    if mv.is_castle() {
        if let Some(spec) = v.castlings.get(mv.aux() as usize) {
            // In Chess960 a castle can land on a square the king could also reach with an
            // ordinary one-square move. Print the king-to-rook form there so the coordinate
            // string still names the castle uniquely.
            let (fx, fy) = pos.geom.xy(spec.king_from);
            let (tx, ty) = pos.geom.xy(spec.king_to);
            let adjacent = fx.abs_diff(tx) <= 1 && fy.abs_diff(ty) <= 1;
            if adjacent {
                return format!(
                    "{}{}",
                    pos.geom.algebraic(spec.king_from),
                    pos.geom.algebraic(spec.rook_from)
                );
            }
        }
    }
    let mut text = format!(
        "{}{}",
        pos.geom.algebraic(mv.from()),
        pos.geom.algebraic(mv.to())
    );
    if mv.is_promotion() {
        text.push(promotion_letter(v, pos.turn, mv.promo()));
    }
    text
}

/// The letter a promotion to `kind` carries on the UCI wire.
///
/// A variant whose promoted king is a separate non-royal kind (antichess) writes it as `k`,
/// which is how Fairy-Stockfish spells "promotion to king": the royal kind itself is never a
/// promotion target, so the letter is not ambiguous, and a match or GUI can name the move the
/// same way on both sides. Every other promotion keeps the piece's own symbol.
pub fn promotion_letter(v: &Variant, side: Side, kind: u8) -> char {
    let spec = v.piece(side, kind);
    let sym = spec.sym.to_ascii_lowercase();
    if spec.royal {
        return sym;
    }
    let royal = v.pieces[side.idx()]
        .iter()
        .position(|piece| piece.royal)
        .map(|index| index as u8);
    if let Some(royal) = royal {
        if v.piece(side, royal).atoms == spec.atoms {
            return 'k';
        }
    }
    sym
}

/// Parse a UCI move for `pos` from the legal moves in `legal`.
pub fn parse_move(v: &Variant, pos: &Position, legal: &[Move], text: &str) -> Option<Move> {
    let text = text.trim().to_ascii_lowercase();
    // A foreign engine's output is untrusted: only ASCII can be sliced by byte here.
    if text.len() < 4 || !text.is_ascii() {
        return None;
    }
    let geom = pos.geom;
    if let Some((piece, square)) = text.split_once('@') {
        if piece.len() != 1 {
            return None;
        }
        let kind = v.find_kind(pos.turn, piece.chars().next()?)?;
        if kind == 0 {
            return None;
        }
        let to = geom.parse_sq(square)?;
        return legal
            .iter()
            .copied()
            .find(|mv| mv.is_drop() && mv.aux() == kind && mv.to() == to);
    }
    let from = geom.parse_sq(&text[0..2])?;
    let to = geom.parse_sq(&text[2..4])?;
    let promo = text.as_bytes().get(4).copied();
    legal.iter().copied().find(|mv| {
        if mv.is_drop() || mv.from() != from {
            return false;
        }
        if mv.is_castle() {
            let rook_target = v
                .castlings
                .get(mv.aux() as usize)
                .is_some_and(|spec| spec.rook_from == to);
            if mv.to() != to && !rook_target {
                return false;
            }
        } else if mv.to() != to {
            return false;
        }
        match promo {
            Some(ch) => {
                mv.is_promotion() && promotion_letter(v, pos.turn, mv.promo()) == (ch as char)
            }
            None => !mv.is_promotion(),
        }
    })
}

fn emit(line: impl std::fmt::Display) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

/// Format one standard UCI `info` line for a completed search iteration.
fn info_text(pos: &Position, v: &Variant, result: &SearchResult) -> String {
    let (kind, score) = if result.score > search::MATE_BOUND {
        ("mate", (search::MATE - result.score + 1) / 2)
    } else if result.score < -search::MATE_BOUND {
        ("mate", -((search::MATE + result.score + 1) / 2))
    } else {
        ("cp", result.score)
    };
    let mut line = format!(
        "info depth {} score {kind} {score} nodes {}",
        result.depth, result.nodes
    );
    if !result.pv.is_empty() {
        line.push_str(" pv");
        let mut pv_pos = pos.clone();
        for &mv in &result.pv {
            line.push(' ');
            line.push_str(&move_text(&pv_pos, v, mv));
            pv_pos.make(mv, v);
        }
    }
    line
}

/// The `option name ...` lines for the `uci` handshake: the variant selector, then every
/// weight a GUI may tune, so a client discovers both in the handshake instead of editing a
/// variant file.
///
/// `UCI_Variant` lists the built-in rule sets by name and defaults to the one this server
/// started in, so a GUI or a match can put this engine in the same variant as its opponent;
/// `setoption` accepts exactly these values, case-insensitively. The weights' names, defaults
/// and ranges come from the weight tables, the same ones a variant file validates against.
pub fn option_lines(variant: &str) -> Vec<String> {
    let mut variant_line = format!("option name UCI_Variant type combo default {variant}");
    for name in variant_names() {
        variant_line.push_str(&format!(" var {name}"));
    }
    let mut out = vec![variant_line];
    let eval = EvalWeights::default();
    let play = PlayWeights::default();
    for &(key, low, high) in EvalWeights::KEYS {
        out.push(format!(
            "option name Eval {key} type spin default {} min {low} max {high}",
            eval.get(key).expect("KEYS lists only known weights")
        ));
    }
    for &(key, low, high) in PlayWeights::KEYS {
        out.push(format!(
            "option name Play {key} type spin default {} min {low} max {high}",
            play.get(key).expect("KEYS lists only known weights")
        ));
    }
    out
}

/// Every value the `UCI_Variant` option accepts: the built-in rule sets' names.
pub fn variant_names() -> Vec<String> {
    rules::builtins()
        .into_iter()
        .map(|rules| rules.name().to_string())
        .collect()
}

/// Apply one `setoption` command to `rules`.
///
/// `name UCI_Variant value <built-in>` returns the new rule set, which the caller swaps in so
/// the server can start that variant's position; `name Eval <key>` and `name Play <key>` write
/// one weight into `rules` and return `None`. Unknown options, unknown keys, unknown variants
/// and out-of-range values are errors, never silent no-ops.
pub fn apply_option(
    rules: &mut dyn GameRules,
    tokens: &[&str],
) -> Result<Option<Box<dyn GameRules>>, String> {
    let name_at = tokens
        .iter()
        .position(|token| *token == "name")
        .ok_or("setoption needs `name`")?;
    let value_at = tokens
        .iter()
        .position(|token| *token == "value")
        .ok_or("setoption needs `value`")?;
    if name_at >= value_at {
        return Err("setoption needs a name before its value".into());
    }
    let name = tokens[name_at + 1..value_at].join(" ");
    let text = tokens[value_at + 1..].join(" ");
    if name == "UCI_Variant" {
        return match rules::builtins()
            .into_iter()
            .find(|candidate| candidate.name().eq_ignore_ascii_case(&text))
        {
            Some(new_rules) => Ok(Some(new_rules)),
            None => Err(format!(
                "unknown UCI_Variant {text:?} (known: {})",
                variant_names().join(", ")
            )),
        };
    }
    let value: i64 = text
        .parse()
        .map_err(|_| format!("setoption {name:?} needs an integer value, got {text:?}"))?;
    let mut eval = rules.variant().weights;
    let mut play = rules.variant().play;
    match name.split_once(' ') {
        Some(("Eval", key)) => eval.set(key, value)?,
        Some(("Play", key)) => play.set(key, value)?,
        _ => return Err(format!("unknown option {name:?}")),
    }
    rules.set_weights(eval, play);
    Ok(None)
}

/// Serve UCI on stdin/stdout until `quit` (or end of input).
///
/// A search runs on a scoped worker so the command loop keeps reading while it
/// searches. That is what makes `stop` useful, and it also lets `isready` answer
/// during a search. `go` starts one search at a time; a new `go`, `setoption` or `quit` stops
/// and joins the previous worker before it changes or reads anything.
pub fn serve(rules: Box<dyn GameRules>) -> Result<(), String> {
    // `setoption` retunes the engine, so the rules live behind a lock: a search holds it for
    // its own lifetime and therefore never sees a weight or variant change under it. The box
    // is swappable because `UCI_Variant` replaces the whole rule set, not just its weights.
    let rules: Arc<Mutex<Box<dyn GameRules>>> = Arc::new(Mutex::new(rules));
    let mut pos = rules.lock().unwrap().start_position();
    let options = {
        let rules = rules.lock().unwrap();
        option_lines(rules.name())
    };
    let stdin = std::io::stdin();
    std::thread::scope(|scope| -> Result<(), String> {
        let mut running: Option<(std::thread::ScopedJoinHandle<'_, ()>, Arc<AtomicBool>)> = None;
        for line in stdin.lock().lines() {
            let line = line.map_err(|e| format!("cannot read stdin: {e}"))?;
            let tokens: Vec<&str> = line.split_whitespace().collect();
            let Some(command) = tokens.first().copied() else {
                continue;
            };
            match command {
                "uci" => {
                    emit(format_args!("id name angora {}", crate::VERSION));
                    emit("id author the angora authors");
                    for line in &options {
                        emit(line);
                    }
                    emit("uciok");
                }
                "isready" => emit("readyok"),
                "ucinewgame" => pos = rules.lock().unwrap().start_position(),
                "position" => {
                    let rules = rules.lock().unwrap();
                    if let Err(message) = apply_position(&**rules, &mut pos, &tokens[1..]) {
                        emit(format_args!("info string position error: {message}"));
                    }
                }
                "go" => {
                    if let Some((handle, stop)) = running.take() {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                    }
                    let limits = parse_go(&tokens[1..], pos.turn);
                    let stop = Arc::new(AtomicBool::new(false));
                    let thread_stop = Arc::clone(&stop);
                    let mut search_pos = pos.clone();
                    let info_pos = search_pos.clone();
                    let rules = Arc::clone(&rules);
                    let handle = scope.spawn(move || {
                        let guard = rules.lock().unwrap();
                        let rules: &dyn GameRules = &**guard;
                        let variant = rules.variant();
                        let mut info = |result: &SearchResult| {
                            emit(info_text(&info_pos, variant, result));
                        };
                        let result = search::search_with_stop_and_info(
                            &mut search_pos,
                            rules,
                            limits,
                            &thread_stop,
                            &mut info,
                        );
                        match result.best {
                            Some(mv) => emit(format_args!(
                                "bestmove {}",
                                move_text(&search_pos, rules.variant(), mv)
                            )),
                            None => emit("bestmove 0000"),
                        }
                    });
                    running = Some((handle, stop));
                }
                "stop" => {
                    if let Some((handle, stop)) = running.take() {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                    }
                }
                "quit" => {
                    if let Some((handle, stop)) = running.take() {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                    }
                    break;
                }
                "setoption" => {
                    if let Some((handle, stop)) = running.take() {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                    }
                    let mut guard = rules.lock().unwrap();
                    match apply_option(&mut **guard, &tokens[1..]) {
                        // A variant switch is a new game: the old position and the old weights
                        // belong to the variant just left, so the server starts the new one
                        // from its own start position and defaults. A GUI follows with
                        // `ucinewgame`; a match sends `position` before every move anyway.
                        Ok(Some(new_rules)) => {
                            pos = new_rules.start_position();
                            *guard = new_rules;
                        }
                        Ok(None) => {}
                        Err(message) => {
                            emit(format_args!("info string setoption error: {message}"))
                        }
                    }
                }
                "ponderhit" | "debug" => {}
                other => eprintln!("unknown UCI command {other:?}"),
            }
        }
        if let Some((handle, stop)) = running.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = handle.join();
        }
        Ok(())
    })
}

/// Set `pos` from a `position` command's arguments (`startpos`/`fen ... moves ...`).
fn apply_position(
    rules: &dyn GameRules,
    pos: &mut Position,
    tokens: &[&str],
) -> Result<(), String> {
    let mut i = 0;
    let fen = if tokens.get(i) == Some(&"startpos") {
        i += 1;
        rules.start_fen().to_string()
    } else if tokens.get(i) == Some(&"fen") {
        i += 1;
        let start = i;
        while i < tokens.len() && tokens[i] != "moves" {
            i += 1;
        }
        tokens[start..i].join(" ")
    } else {
        return Err("position needs startpos or fen".into());
    };
    let mut next = rules.position(&fen)?;
    if tokens.get(i) == Some(&"moves") {
        i += 1;
    }
    let mut legal = Vec::new();
    for text in &tokens[i..] {
        movegen::generate_legal_into(&mut next, rules, &mut legal);
        let mv = parse_move(rules.variant(), &next, &legal, text)
            .ok_or_else(|| format!("illegal move {text:?} in {}", next.fen(rules.variant())))?;
        next.make(mv, rules.variant());
    }
    *pos = next;
    Ok(())
}

/// The search limit from a `go` command; unknown tokens are ignored.
///
/// Explicit `movetime` wins over a clock. Otherwise the side to move's remaining
/// time is split over the moves to the next control (or a conservative default of
/// 30 moves) and a little over half of its increment is added. `infinite` has no
/// deadline and relies on the external stop flag.
fn parse_go(tokens: &[&str], turn: Side) -> Limits {
    let mut depth: Option<u32> = None;
    let mut nodes: Option<u64> = None;
    let mut movetime: Option<u64> = None;
    let mut wtime: Option<u64> = None;
    let mut btime: Option<u64> = None;
    let mut winc = 0u64;
    let mut binc = 0u64;
    let mut movestogo: Option<u64> = None;
    let mut infinite = false;
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "depth" => {
                if let Some(Ok(n)) = tokens.get(i + 1).map(|t| t.parse()) {
                    depth = Some(n);
                }
                i += 2;
            }
            "nodes" => {
                if let Some(Ok(n)) = tokens.get(i + 1).map(|t| t.parse()) {
                    nodes = Some(n);
                }
                i += 2;
            }
            "movetime" => {
                if let Some(Ok(ms)) = tokens.get(i + 1).map(|t| t.parse()) {
                    movetime = Some(ms);
                }
                i += 2;
            }
            "wtime" => {
                if let Some(Ok(ms)) = tokens.get(i + 1).map(|t| t.parse()) {
                    wtime = Some(ms);
                }
                i += 2;
            }
            "btime" => {
                if let Some(Ok(ms)) = tokens.get(i + 1).map(|t| t.parse()) {
                    btime = Some(ms);
                }
                i += 2;
            }
            "winc" => {
                if let Some(Ok(ms)) = tokens.get(i + 1).map(|t| t.parse()) {
                    winc = ms;
                }
                i += 2;
            }
            "binc" => {
                if let Some(Ok(ms)) = tokens.get(i + 1).map(|t| t.parse()) {
                    binc = ms;
                }
                i += 2;
            }
            "movestogo" => {
                if let Some(Ok(n)) = tokens.get(i + 1).map(|t| t.parse()) {
                    movestogo = Some(n);
                }
                i += 2;
            }
            "infinite" => {
                infinite = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if infinite {
        return Limits::default();
    }

    let clock = match turn {
        Side::White => wtime,
        Side::Black => btime,
    };
    let increment = match turn {
        Side::White => winc,
        Side::Black => binc,
    };
    let clock_movetime = clock.map(|remaining| {
        let moves = movestogo.unwrap_or(30).max(1);
        let budget = (remaining / moves).saturating_add(increment.saturating_mul(3) / 4);
        Duration::from_millis(budget.max(1).min(remaining.max(1)))
    });
    let movetime = movetime.map(Duration::from_millis).or(clock_movetime);

    let depth = depth.unwrap_or_else(|| {
        if movetime.is_some() || nodes.is_some() {
            64
        } else {
            6
        }
    });
    Limits {
        depth,
        nodes: nodes.unwrap_or(u64::MAX),
        movetime,
    }
}

/// A foreign UCI engine process.
pub struct ForeignEngine {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl ForeignEngine {
    /// Spawn `command` and complete the `uci`/`isready` handshake.
    pub fn spawn(command: &str) -> Result<ForeignEngine, String> {
        ForeignEngine::spawn_with_options(command, &[])
    }

    /// Spawn `command`, send each UCI option, then complete the handshake. A
    /// calibrated opponent (e.g. Stockfish's `UCI_Elo`) keeps the match from
    /// saturating at the elo clamp.
    pub fn spawn_with_options(
        command: &str,
        options: &[(String, String)],
    ) -> Result<ForeignEngine, String> {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("cannot spawn {command:?}: {e}"))?;
        let stdin = child.stdin.take().ok_or("the engine has no stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("the engine has no stdout")?);
        let mut engine = ForeignEngine {
            child,
            stdin,
            stdout,
        };
        engine.send("uci")?;
        engine.wait_for("uciok")?;
        for (name, value) in options {
            engine.send(&format!("setoption name {name} value {value}"))?;
        }
        engine.new_game()?;
        Ok(engine)
    }

    /// Start a new game in the engine (one game per spawn unless this is called).
    pub fn new_game(&mut self) -> Result<(), String> {
        self.send("ucinewgame")?;
        self.send("isready")?;
        self.wait_for("readyok")
    }

    fn send(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.stdin, "{line}")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("cannot write to the engine: {e}"))
    }

    fn wait_for(&mut self, token: &str) -> Result<(), String> {
        let mut line = String::new();
        loop {
            line.clear();
            let n = self
                .stdout
                .read_line(&mut line)
                .map_err(|e| format!("cannot read the engine: {e}"))?;
            if n == 0 {
                return Err(format!("the engine closed before {token}"));
            }
            if line.trim() == token {
                return Ok(());
            }
        }
    }

    /// Ask for a move from `fen` after `moves`, under `limits` per move. One
    /// `ForeignEngine` is one game; `spawn` starts its new game once.
    pub fn best_move(
        &mut self,
        fen: &str,
        moves: &[String],
        limits: Limits,
    ) -> Result<Option<String>, String> {
        let mut position = format!("position fen {fen}");
        if !moves.is_empty() {
            position.push_str(" moves");
            for mv in moves {
                position.push(' ');
                position.push_str(mv);
            }
        }
        self.send(&position)?;
        let go = match (limits.movetime, limits.nodes) {
            (Some(duration), _) => format!("go movetime {}", duration.as_millis()),
            (None, nodes) if nodes != u64::MAX => format!("go nodes {nodes}"),
            (None, _) => format!("go depth {}", limits.depth),
        };
        self.send(&go)?;
        loop {
            let mut line = String::new();
            let n = self
                .stdout
                .read_line(&mut line)
                .map_err(|e| format!("cannot read the engine: {e}"))?;
            if n == 0 {
                return Err("the engine closed before bestmove".into());
            }
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("bestmove") {
                let mv = rest.split_whitespace().next().unwrap_or("(none)");
                return Ok(if mv.is_empty() || mv == "(none)" {
                    None
                } else {
                    Some(mv.to_string())
                });
            }
        }
    }
}

impl Drop for ForeignEngine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        // Kill after asking, so a hung or still-searching engine can never block.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl std::fmt::Debug for ForeignEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForeignEngine").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_limits_follow_the_side_to_move() {
        let limits = parse_go(
            &[
                "wtime",
                "60000",
                "btime",
                "120000",
                "winc",
                "1000",
                "binc",
                "2000",
                "movestogo",
                "20",
            ],
            Side::White,
        );
        assert_eq!(limits.depth, 64);
        assert_eq!(limits.movetime, Some(Duration::from_millis(3750)));

        let limits = parse_go(
            &[
                "wtime",
                "60000",
                "btime",
                "120000",
                "winc",
                "1000",
                "binc",
                "2000",
                "movestogo",
                "20",
            ],
            Side::Black,
        );
        assert_eq!(limits.movetime, Some(Duration::from_millis(7500)));
    }

    #[test]
    fn explicit_limits_and_infinite_are_preserved() {
        let depth = parse_go(&["depth", "4"], Side::White);
        assert_eq!(depth.depth, 4);
        assert_eq!(depth.movetime, None);

        let nodes = parse_go(&["nodes", "123"], Side::White);
        assert_eq!(nodes.nodes, 123);
        assert_eq!(nodes.depth, 64);

        let movetime = parse_go(&["movetime", "50"], Side::White);
        assert_eq!(movetime.movetime, Some(Duration::from_millis(50)));
        assert_eq!(movetime.depth, 64);

        let infinite = parse_go(&["infinite", "wtime", "1000"], Side::White);
        assert_eq!(infinite.depth, 64);
        assert_eq!(infinite.nodes, u64::MAX);
        assert_eq!(infinite.movetime, None);
    }

    #[test]
    fn a_bare_go_keeps_the_old_depth_default() {
        let limits = parse_go(&[], Side::White);
        assert_eq!(limits.depth, 6);
        assert_eq!(limits.movetime, None);
    }
}
