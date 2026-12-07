//! A small tactical suite with known answers, run by `angora tactics`.
//!
//! Each case is a legal orthodox position. A mate case only requires a mate score (a
//! position can have more than one mate); a tactic requires the known best move. A case
//! that cannot be parsed or searched is an error, never a skip.

use crate::rules;
use crate::search::{self, Limits, MATE};
use crate::uci;

pub struct Case {
    pub name: &'static str,
    pub fen: &'static str,
    /// The known best move, or `None` when any mate is accepted.
    pub best: Option<&'static str>,
    pub mate: bool,
}

pub const CASES: [Case; 5] = [
    Case {
        name: "mate1-rook",
        fen: "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
        best: None,
        mate: true,
    },
    Case {
        name: "mate1-queen",
        fen: "7k/5K2/6Q1/8/8/8/8/8 w - - 0 1",
        best: None,
        mate: true,
    },
    Case {
        name: "back-rank-queen",
        fen: "6k1/5ppp/8/8/8/8/8/1Q4K1 w - - 0 1",
        best: None,
        mate: true,
    },
    Case {
        name: "knight-fork",
        fen: "q3k3/8/4N3/8/8/8/8/4K3 w - - 0 1",
        best: Some("e6c7"),
        mate: false,
    },
    Case {
        name: "pin-the-queen",
        fen: "4k3/8/8/8/8/8/4q3/4R1K1 w - - 0 1",
        best: Some("e1e2"),
        mate: false,
    },
];

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub passed: usize,
    pub failed: usize,
    pub failures: Vec<String>,
}

/// Run every case at `limits`, returning the pass/fail count and each failure.
pub fn check(limits: Limits) -> Result<Report, String> {
    let rules = rules::find("orthodox").ok_or("the orthodox variant is missing")?;
    let v = rules.variant();
    let mut report = Report::default();
    for case in &CASES {
        let mut pos = rules.position(case.fen)?;
        let result = search::search(&mut pos, rules.as_ref(), limits);
        let failure = match result.best {
            None => Some("no move returned".to_string()),
            Some(_) if case.mate => {
                if result.score <= MATE - 100 {
                    Some(format!("no mate score (score {})", result.score))
                } else {
                    None
                }
            }
            Some(best) => {
                let text = uci::move_text(&pos, v, best);
                match case.best {
                    Some(expected) if text != expected => {
                        Some(format!("played {text}, expected {expected}"))
                    }
                    _ => None,
                }
            }
        };
        match failure {
            Some(detail) => {
                report.failed += 1;
                report.failures.push(format!("{}: {detail}", case.name));
            }
            None => report.passed += 1,
        }
    }
    Ok(report)
}
