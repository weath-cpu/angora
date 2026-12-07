//! Replay lost games from a saved match record.
//!
//! `angora match --save FILE` writes one line per game:
//! `fen|side|result|e2e4 e7e5 ...`, where `side` is `white` or `black` and `result` is
//! `win`, `draw` or `loss` for the engine. A `# variant NAME` comment records the rules the
//! games were played under; records without it (older files) are orthodox. The replay prints
//! every lost game's moves and, with `--reference`, the first engine move where a stronger
//! UCI engine disagrees, which is the point of loss.

use std::io::{BufRead, BufReader, Write};

use crate::movegen;
use crate::piece::Side;
use crate::rules;
use crate::uci::{self, ForeignEngine};

/// The header written by a match record.
pub const HEADER: &str = "# angora match record 1";

/// The comment that names the rules a record was played under.
pub const VARIANT_PREFIX: &str = "# variant ";

/// What a replay did.
#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub lost: usize,
    pub points: usize,
}

struct SavedGame {
    fen: String,
    engine_white: bool,
    lost: bool,
    moves: Vec<String>,
}

/// Read a record and the variant its games were played under (orthodox when unstated).
fn read_record(path: &str) -> Result<(String, Vec<SavedGame>), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open {path:?}: {e}"))?;
    let mut games = Vec::new();
    let mut variant = "orthodox".to_string();
    for (n, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| format!("cannot read {path:?}: {e}"))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix(VARIANT_PREFIX) {
            let name = name.trim();
            if name.is_empty() {
                return Err(format!("{path}:{}: empty variant name", n + 1));
            }
            variant = name.to_string();
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.splitn(4, '|').collect();
        if fields.len() != 4 {
            return Err(format!("{path}:{}: expected fen|side|result|moves", n + 1));
        }
        let engine_white = match fields[1] {
            "white" => true,
            "black" => false,
            other => {
                return Err(format!(
                    "{path}:{}: side must be white or black, found {other:?}",
                    n + 1
                ))
            }
        };
        let lost = match fields[2] {
            "loss" => true,
            "win" | "draw" => false,
            other => {
                return Err(format!(
                    "{path}:{}: result must be win, draw or loss, found {other:?}",
                    n + 1
                ))
            }
        };
        games.push(SavedGame {
            fen: fields[0].to_string(),
            engine_white,
            lost,
            moves: fields[3].split_whitespace().map(str::to_string).collect(),
        });
    }
    Ok((variant, games))
}

/// Replay every lost game in `path`, printing its moves. With `reference`, ask it for
/// its move before every engine move until the first disagreement, then print the point
/// of loss. Every saved move must be legal or the replay fails.
pub fn run(path: &str, reference: Option<&str>, ref_movetime: u64) -> Result<Summary, String> {
    let (variant, games) = read_record(path)?;
    let rules = rules::find(&variant)
        .ok_or_else(|| format!("the recorded variant {variant:?} is not built in"))?;
    let v = rules.variant();
    let mut reference = match reference {
        Some(command) => Some(ForeignEngine::spawn(command)?),
        None => None,
    };
    let mut summary = Summary::default();
    for (index, game) in games.iter().enumerate() {
        if !game.lost {
            continue;
        }
        summary.lost += 1;
        println!(
            "game {}: {} as {}, {} moves",
            index + 1,
            game.fen,
            if game.engine_white { "white" } else { "black" },
            game.moves.len()
        );
        if let Some(reference) = reference.as_mut() {
            reference.new_game()?;
        }
        let mut pos = rules.position(&game.fen)?;
        let mut history: Vec<String> = Vec::new();
        let mut point = None;
        for text in &game.moves {
            let mut legal = Vec::new();
            movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
            let mv = uci::parse_move(v, &pos, &legal, text).ok_or_else(|| {
                format!(
                    "game {}: saved move {text:?} is illegal in {}",
                    index + 1,
                    pos.fen(v)
                )
            })?;
            let engine_to_move = (pos.turn == Side::White) == game.engine_white;
            if engine_to_move && point.is_none() {
                if let Some(reference) = reference.as_mut() {
                    if let Some(best) = reference.best_move(
                        &game.fen,
                        &history,
                        crate::search::Limits::movetime(std::time::Duration::from_millis(
                            ref_movetime,
                        )),
                    )? {
                        if best != *text {
                            point = Some((pos.fullmove, text.clone(), best));
                        }
                    }
                }
            }
            println!(
                "{:>3}{} {}",
                pos.fullmove,
                if pos.turn == Side::White { "." } else { "..." },
                text
            );
            history.push(text.clone());
            pos.make(mv, v);
        }
        match point {
            Some((fullmove, played, best)) => {
                summary.points += 1;
                println!(
                    "point of loss at move {fullmove}: engine played {played}, reference plays {best}"
                );
            }
            None if reference.is_some() => {
                println!("no divergence from the reference on the engine's moves");
            }
            None => {}
        }
    }
    Ok(summary)
}

/// Write one game line into a record.
pub fn write_game(
    file: &mut impl Write,
    fen: &str,
    engine_white: bool,
    result: &str,
    moves: &[String],
) -> Result<(), String> {
    writeln!(
        file,
        "{}|{}|{}|{}",
        fen,
        if engine_white { "white" } else { "black" },
        result,
        moves.join(" ")
    )
    .map_err(|e| format!("cannot write the match record: {e}"))
}
