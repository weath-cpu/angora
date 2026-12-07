//! UCI adapter for the orthodox variant: speak the protocol as an engine, and drive a
//! foreign engine in matches.
//!
//! The server is the usual command loop (`uci`, `isready`, `position`, `go`, `quit`);
//! the client spawns a foreign process (`--engine CMD`) and asks it for a move. Moves are
//! coordinate strings (`e2e4`, `e7e8q`), so a promotion carries its piece letter. A malformed
//! `position` is reported with `info string` and the previous position is kept; it does not
//! terminate the server.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

use crate::board::{Move, Position};
use crate::movegen;
use crate::rules::GameRules;
use crate::search::{self, Limits};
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
    let mut text = format!(
        "{}{}",
        pos.geom.algebraic(mv.from()),
        pos.geom.algebraic(mv.to())
    );
    if mv.is_promotion() {
        text.push(v.piece(pos.turn, mv.promo()).sym.to_ascii_lowercase());
    }
    text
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
        if mv.is_drop() || mv.from() != from || mv.to() != to {
            return false;
        }
        match promo {
            Some(ch) => {
                mv.is_promotion()
                    && v.piece(pos.turn, mv.promo())
                        .sym
                        .eq_ignore_ascii_case(&(ch as char))
            }
            None => !mv.is_promotion(),
        }
    })
}

/// Serve UCI on stdin/stdout until `quit` (or end of input).
pub fn serve(rules: &dyn GameRules) -> Result<(), String> {
    let mut pos = rules.start_position();
    let v = rules.variant();
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("cannot read stdin: {e}"))?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(command) = tokens.first().copied() else {
            continue;
        };
        match command {
            "uci" => {
                println!("id name angora {}", crate::VERSION);
                println!("id author the angora authors");
                println!("uciok");
            }
            "isready" => println!("readyok"),
            "ucinewgame" => pos = rules.start_position(),
            "position" => {
                if let Err(message) = apply_position(rules, &mut pos, &tokens[1..]) {
                    println!("info string position error: {message}");
                }
            }
            "go" => {
                let limits = parse_go(&tokens[1..]);
                let best = search::search(&mut pos, rules, limits).best;
                match best {
                    Some(mv) => println!("bestmove {}", move_text(&pos, v, mv)),
                    None => println!("bestmove 0000"),
                }
            }
            "quit" => break,
            "setoption" | "stop" | "ponderhit" | "debug" => {}
            other => eprintln!("unknown UCI command {other:?}"),
        }
    }
    Ok(())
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
fn parse_go(tokens: &[&str]) -> Limits {
    let mut depth = 6;
    let mut nodes = None;
    let mut movetime = None;
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "depth" => {
                if let Some(Ok(n)) = tokens.get(i + 1).map(|t| t.parse()) {
                    depth = n;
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
            _ => i += 1,
        }
    }
    match (nodes, movetime) {
        (Some(nodes), None) => Limits::nodes(nodes),
        (None, Some(ms)) => Limits::movetime(Duration::from_millis(ms)),
        (Some(nodes), Some(ms)) => Limits {
            depth: 64,
            nodes,
            movetime: Some(Duration::from_millis(ms)),
        },
        (None, None) => Limits::depth(depth),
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
