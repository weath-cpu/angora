//! Weight files: a tuned `[eval]`/`[play]` set kept outside a variant file, merged file over
//! file and applied from the CLI.
//!
//! The point of the format is that a weight set can be *combined*: a shared base, a delta per
//! variant, a key overridden by the last file. These tests pin the merge order, the round trip
//! through a written table, the error messages (the variant file's, with the line named), that a
//! set applies on top of a variant file's own weights, and — the part that matters — that a set
//! read from a file changes which move the engine plays, both in-process and through the CLI.

use std::process::Command;

use angora::eval::{EvalWeights, PlayWeights};
use angora::rules::{self, GameRules};
use angora::search::{self, Limits};
use angora::uci;
use angora::weights::{self, WeightSet};

/// The depth-one choice on a position where a rook can take a defended pawn: the shipped
/// weights decline it, a capture weight takes it. (The same position `tests/uci.rs` uses.)
const SACRIFICE: &str = "4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1";

fn best(rules: &mut Box<dyn GameRules>, fen: &str) -> String {
    let mut pos = rules.position(fen).expect("valid FEN");
    let mv = search::search(&mut pos, rules.as_ref(), Limits::depth(1))
        .best
        .expect("a legal move");
    uci::move_text(&pos, rules.variant(), mv)
}

#[test]
fn a_weight_file_changes_which_move_the_engine_plays() {
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    assert_eq!(best(&mut rules, SACRIFICE), "d1d4");

    let set = WeightSet::parse("[play]\ncapture = 400\n").expect("a valid weight file");
    assert_eq!(set.play.len(), 1, "a file sets only the keys it names");
    assert!(set.eval.is_empty());
    set.apply(rules.as_mut()).expect("the set applies");
    assert_eq!(
        best(&mut rules, SACRIFICE),
        "d1d5",
        "the capture weight read from a file reached the root choice"
    );

    // Applying a set twice is idempotent for the keys in it, and an eval weight is read too.
    set.apply(rules.as_mut()).expect("the set applies again");
    assert_eq!(best(&mut rules, SACRIFICE), "d1d5");
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    WeightSet::parse("[eval]\ntempo = 210\n")
        .unwrap()
        .apply(rules.as_mut())
        .unwrap();
    assert_eq!(rules.variant().weights.tempo, 210);
    assert_eq!(rules.variant().play, PlayWeights::default());
}

#[test]
fn merging_weight_files_takes_the_later_key_and_keeps_the_rest() {
    let base = WeightSet::parse("[play]\ncapture = 400\ncastle = 80\n").expect("base file");
    let delta =
        WeightSet::parse("[play]\ncapture = 60\n\n[eval]\nmobility = 6\n").expect("delta file");
    let mut merged = base.clone();
    merged.merge(&delta);

    let (eval, play) = merged
        .effective(EvalWeights::default(), PlayWeights::default())
        .expect("the merged set applies");
    assert_eq!(play.capture, 60, "the later file wins where they overlap");
    assert_eq!(play.castle, 80, "a key only the base names survives");
    assert_eq!(play.promotion, 0, "a key nobody names keeps the default");
    assert_eq!(eval.mobility, 6);
    assert_eq!(eval.tempo, EvalWeights::default().tempo);

    // Merging is order-sensitive in the documented direction only.
    let mut flipped = delta;
    flipped.merge(&base);
    let (_, play) = flipped
        .effective(EvalWeights::default(), PlayWeights::default())
        .unwrap();
    assert_eq!(play.capture, 400, "the other order keeps the other value");
}

#[test]
fn a_written_table_reloads_to_the_same_weights() {
    let set = WeightSet::parse("[eval]\nmobility = 6\npassed = 14\n[play]\ncapture = 120\n")
        .expect("a valid weight file");
    let (eval, play) = set
        .effective(EvalWeights::default(), PlayWeights::default())
        .unwrap();
    let text = weights::to_toml(eval, play);
    assert!(
        text.contains("mobility = 6") && text.contains("capture = 120"),
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|line| line.contains(" = ")).count(),
        EvalWeights::KEYS.len() + PlayWeights::KEYS.len(),
        "a written table spells out every key: {text}"
    );

    let reloaded = WeightSet::parse(&text).expect("the written table parses");
    let (eval2, play2) = reloaded
        .effective(EvalWeights::default(), PlayWeights::default())
        .unwrap();
    assert_eq!((eval2, play2), (eval, play));
}

#[test]
fn a_weight_file_applies_on_top_of_a_variant_files_own_weights() {
    // A variant file may already tune its weights; a CLI weight set overrides only what it
    // names, which is what makes a per-variant delta possible.
    let file = r#"
[variant]
name = "weighted-orthodox"
start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1"

[board]
width = 8
height = 8

[eval]
mobility = 6

[play]
capture = 40

[pieces.king]
betza = "K"
royal = true

[pieces.queen]
betza = "Q"
value = 900

[pieces.rook]
betza = "R"
value = 500

[pieces.bishop]
betza = "B"
value = 330

[pieces.knight]
symbol = "n"
betza = "N"
value = 320

[pieces.pawn]
betza = "P"
"#;
    let mut rules = angora::variant_file::parse(file, "weighted").expect("the variant file parses");
    assert_eq!(rules.variant().weights.mobility, 6);
    assert_eq!(rules.variant().play.capture, 40);

    WeightSet::parse("[eval]\nmobility = 9\n")
        .unwrap()
        .apply(rules.as_mut())
        .unwrap();
    assert_eq!(rules.variant().weights.mobility, 9, "the CLI set wins");
    assert_eq!(
        rules.variant().play.capture,
        40,
        "and leaves the file's play weight"
    );
}

#[test]
fn weight_files_reject_bad_lines_with_the_line_number() {
    let cases = [
        ("[variant]\nname = \"x\"\n", "only [eval]"),
        ("[eval]\nmoblity = 3\n", "line 2: unknown [eval] weight"),
        ("[eval]\nmobility = 9999\n", "between 0 and 100"),
        ("[play]\n", "no error here"),
        ("capture = 3\n", "outside a section"),
        (
            "[play]\ncapture = 3\n[play]\ncastle = 4\n",
            "duplicate section [play]",
        ),
        ("[eval]\ntempo = 1\ntempo = 2\n", "duplicate key"),
    ];
    for (text, expected) in cases {
        match WeightSet::parse(text) {
            Ok(_) => assert!(
                expected == "no error here",
                "{text:?} parsed but should have failed with {expected:?}"
            ),
            Err(message) => assert!(
                message.contains(expected),
                "{text:?} gave {message:?}, expected {expected:?}"
            ),
        }
    }
}

#[test]
fn the_cli_prints_and_merges_weight_files() {
    let dir = std::env::temp_dir();
    let base = dir.join(format!("angora-weights-base-{}.toml", std::process::id()));
    let delta = dir.join(format!("angora-weights-delta-{}.toml", std::process::id()));
    std::fs::write(
        &base,
        "[play]\ncapture = 400\ncastle = 80\n[play.pieces]\nknight = 40\n",
    )
    .unwrap();
    std::fs::write(&delta, "[play]\ncapture = 60\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "weights",
            "orthodox",
            "--from",
            base.to_str().unwrap(),
            "--from",
            delta.to_str().unwrap(),
        ])
        .output()
        .expect("angora weights runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("capture = 60"), "the later file wins: {text}");
    assert!(
        text.contains("castle = 80"),
        "the earlier key survives: {text}"
    );
    assert!(
        text.contains("mobility = 2"),
        "the table names every weight, defaults included: {text}"
    );
    assert!(
        text.contains("[play.pieces]") && text.contains("knight = 40"),
        "the table carries the piece rows: {text}"
    );

    // The printed table is itself a weight file.
    let written = dir.join(format!("angora-weights-out-{}.toml", std::process::id()));
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["weights", "orthodox", "--out", written.to_str().unwrap()])
        .output()
        .expect("angora weights --out runs");
    assert!(output.status.success());
    let reloaded = WeightSet::load(written.to_str().unwrap()).expect("the written table loads");
    assert_eq!(reloaded.eval.len(), EvalWeights::KEYS.len());
    assert_eq!(reloaded.play.len(), PlayWeights::KEYS.len());
    assert!(
        reloaded.eval_pieces.is_empty(),
        "orthodox has no piece rows"
    );
    assert!(reloaded.play_pieces.is_empty());

    let _ = std::fs::remove_file(&base);
    let _ = std::fs::remove_file(&delta);
    let _ = std::fs::remove_file(&written);
}

/// Drive one `go depth 1` through a freshly spawned `angora uci` and return its bestmove.
/// The search must answer before `quit`, or the quit stops it mid-iteration.
fn uci_best(args: &[&str], fen: &str) -> String {
    use std::io::{BufRead, BufReader, Write};
    let mut child = Command::new(env!("CARGO_BIN_EXE_angora"))
        .arg("uci")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the UCI server starts");
    let stdin = child.stdin.as_mut().expect("stdin");
    writeln!(stdin, "uci").unwrap();
    stdin.flush().unwrap();
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        assert!(
            reader.read_line(&mut line).unwrap() > 0,
            "the server closed"
        );
        if line.starts_with("uciok") {
            break;
        }
    }
    writeln!(stdin, "position fen {fen}\ngo depth 1").unwrap();
    stdin.flush().unwrap();
    let best = loop {
        line.clear();
        assert!(
            reader.read_line(&mut line).unwrap() > 0,
            "the server closed"
        );
        if let Some(mv) = line.trim().strip_prefix("bestmove ") {
            break mv.to_string();
        }
    };
    writeln!(stdin, "quit").unwrap();
    stdin.flush().unwrap();
    child.wait().expect("the server exits");
    best
}

#[test]
fn the_cli_applies_a_weight_file_to_the_engine() {
    let path = std::env::temp_dir().join(format!("angora-weights-uci-{}.toml", std::process::id()));
    std::fs::write(&path, "[play]\ncapture = 400\n").unwrap();

    assert_eq!(
        uci_best(&[], SACRIFICE),
        "d1d4",
        "the shipped engine declines the defended pawn"
    );
    assert_eq!(
        uci_best(&["--weights", path.to_str().unwrap()], SACRIFICE),
        "d1d5",
        "the weight file reached the search through the CLI"
    );

    let _ = std::fs::remove_file(&path);
}

/// The tool that builds a variant file's weight section uses the same tables as the loader, so
/// a generated key can never be one the loader rejects.
#[test]
fn every_generated_key_loads_back() {
    let set = WeightSet::parse(&weights::to_toml(
        EvalWeights::default(),
        PlayWeights::default(),
    ))
    .expect("the shipped table is a valid weight file");
    assert!(set.eval.len() == EvalWeights::KEYS.len());
    assert!(set.play.len() == PlayWeights::KEYS.len());
    for name in ["atomic", "duckchess", "threecheck"] {
        let mut rules = rules::find(name).unwrap_or_else(|| panic!("{name} is a built-in"));
        set.apply(rules.as_mut()).expect("applies to any variant");
        assert_eq!(rules.variant().weights, EvalWeights::default());
        assert_eq!(rules.variant().play, PlayWeights::default());
    }
}

#[test]
fn a_weight_file_changes_the_move_a_matched_side_plays() {
    // The match harness is the same code `angora match` runs, so this is the matched engine's
    // own move: deep enough to see the sacrifice, shallow enough to be instant.
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let play = |rules: &dyn GameRules| {
        angora::matches::play_game_record(
            rules,
            SACRIFICE,
            angora::matches::Player::Engine(Limits::depth(1)),
            angora::matches::Player::Random(4),
            2,
        )
        .expect("the game plays")
        .moves
    };

    assert_eq!(
        play(rules.as_ref())[0],
        "d1d4",
        "the shipped weights decline the pawn"
    );
    WeightSet::parse("[play]\ncapture = 400\n")
        .expect("a valid weight file")
        .apply(rules.as_mut())
        .expect("the set applies");
    assert_eq!(
        play(rules.as_ref())[0],
        "d1d5",
        "the weight file reached the move a matched side plays"
    );
}

#[test]
fn match_accepts_repeated_weight_files_for_both_sides() {
    let dir = std::env::temp_dir().join(format!("angora-match-weights-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let eval = dir.join("eval.toml");
    let play = dir.join("play.toml");
    std::fs::write(&eval, "[eval]\nmobility = 6\n").expect("write");
    std::fs::write(&play, "[play]\ncapture = 40\n").expect("write");

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "match",
            "--games",
            "2",
            "--depth",
            "1",
            "--openings",
            "default",
            "--threads",
            "1",
            "--weights",
            eval.to_str().unwrap(),
            "--weights",
            play.to_str().unwrap(),
        ])
        .output()
        .expect("angora match runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "match failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("match: --weights applied to both sides (1 eval key, 1 play key)"),
        "the match should report the merged set, got:\n{stdout}"
    );

    // A set that cannot be read is an error, never a silently ignored flag.
    let missing = dir.join("absent.toml");
    let bad = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "match",
            "--games",
            "1",
            "--weights",
            missing.to_str().unwrap(),
        ])
        .output()
        .expect("angora match runs");
    assert!(!bad.status.success(), "a missing weight file must fail");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("cannot read weight file"),
        "got: {}",
        String::from_utf8_lossy(&bad.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_weight_set_patches_a_variant_files_piece_rows() {
    let file = r#"
[variant]
name = "favourite-knight"
start_fen = "4k3/8/8/8/8/8/4P3/1N2K3 w - - 0 1"

[board]
width = 8
height = 8

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.pawn]
betza = "P"

[pieces.knight]
symbol = "n"
betza = "N"
value = 320

[eval.pieces]
knight = 30

[play.pieces]
knight = 400
"#;
    let mut rules = angora::variant_file::parse(file, "favourite.toml").expect("the file parses");
    let fen = "4k3/8/8/8/8/8/4P3/1N2K3 w - - 0 1";
    assert_eq!(best(&mut rules, fen), "b1c3");

    WeightSet::parse("[eval]\nmobility = 6\n")
        .expect("a fixed-key set")
        .apply(rules.as_mut())
        .expect("the set applies");
    assert_eq!(
        best(&mut rules, fen),
        "b1c3",
        "an eval-only set keeps the play row"
    );
    let v = rules.variant();
    let (side, kind) = v.kinds_named("knight")[0];
    assert_eq!(v.eval_piece_delta[side][kind as usize], 30);
    assert_eq!(v.play_piece_bonus[side][kind as usize], 400);

    WeightSet::parse("[play.pieces]\nknight = -500\n")
        .expect("a play-piece set")
        .apply(rules.as_mut())
        .expect("the set applies");
    assert_eq!(
        best(&mut rules, fen),
        "e2e3",
        "the named row overrides the base"
    );
    let v = rules.variant();
    assert_eq!(
        v.eval_piece_delta[side][kind as usize], 30,
        "a table the set does not name stays"
    );
}

#[test]
fn per_piece_rows_resolve_by_name_and_round_trip() {
    let set = WeightSet::parse("[eval.pieces]\nrook = -20\n[play.pieces]\nknight = 40\n")
        .expect("valid piece sections");
    assert_eq!(set.eval_pieces, vec![("rook".to_string(), -20)]);
    assert_eq!(set.play_pieces, vec![("knight".to_string(), 40)]);

    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    set.apply(rules.as_mut()).expect("the names resolve");
    let (side, kind) = rules.variant().kinds_named("knight")[0];
    assert_eq!(rules.variant().play_piece_bonus[side][kind as usize], 40);
    let (side, kind) = rules.variant().kinds_named("rook")[0];
    assert_eq!(rules.variant().eval_piece_delta[side][kind as usize], -20);

    let v = rules.variant();
    let text = weights::to_toml_with_pieces(
        v.weights,
        v.play,
        &[("rook".to_string(), -20)],
        &[("knight".to_string(), 40)],
    );
    assert!(text.contains("[eval.pieces]") && text.contains("[play.pieces]"));
    let again = WeightSet::parse(&text).expect("the printed table loads");
    assert_eq!(again.eval_pieces, set.eval_pieces);
    assert_eq!(again.play_pieces, set.play_pieces);
    again
        .apply(rules.as_mut())
        .expect("the printed table applies");
}

#[test]
fn an_unknown_piece_weight_names_the_variant_and_the_section() {
    let set = WeightSet::parse("[play.pieces]\ngriffin = 40\n").expect("a valid weight file");
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    let err = set
        .apply(rules.as_mut())
        .expect_err("griffin is not in orthodox");
    assert!(err.contains("unknown piece \"griffin\""), "{err}");
    assert!(err.contains("[play.pieces]"), "{err}");
    assert!(err.contains("orthodox"), "{err}");
}

#[test]
fn merging_piece_rows_keeps_the_later_value() {
    let mut set =
        WeightSet::parse("[play.pieces]\nknight = 40\nrook = 20\n").expect("base piece rows");
    set.merge(&WeightSet::parse("[play.pieces]\nknight = 70\n").expect("delta"));
    let mut rules = rules::find("orthodox").expect("orthodox is a built-in");
    set.apply(rules.as_mut()).expect("the rows resolve");
    let (side, kind) = rules.variant().kinds_named("knight")[0];
    assert_eq!(rules.variant().play_piece_bonus[side][kind as usize], 70);
    let (side, kind) = rules.variant().kinds_named("rook")[0];
    assert_eq!(rules.variant().play_piece_bonus[side][kind as usize], 20);
}

#[test]
fn the_cli_rejects_a_piece_row_the_variant_lacks() {
    let path = std::env::temp_dir().join(format!("angora-piece-cli-{}.toml", std::process::id()));
    std::fs::write(&path, "[play.pieces]\ngriffin = 40\n").expect("write");
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["weights", "orthodox", "--from", path.to_str().unwrap()])
        .output()
        .expect("angora weights runs");
    assert!(
        !output.status.success(),
        "the printed table must be usable with the variant it names"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown piece") && stderr.contains("griffin"),
        "got: {stderr}"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn match_rejects_per_piece_weights_with_a_foreign_engine() {
    let path = std::env::temp_dir().join(format!("angora-piece-match-{}.toml", std::process::id()));
    std::fs::write(&path, "[play.pieces]\nknight = 40\n").expect("write");
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "match",
            "--games",
            "1",
            "--weights",
            path.to_str().unwrap(),
            "--engine",
            "true",
        ])
        .output()
        .expect("angora match runs");
    assert!(!output.status.success(), "a half-tuned match must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("per-piece rows") && stderr.contains("knight"),
        "the error should name the rows, got: {stderr}"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_piece_weight_must_be_in_range_and_named_once() {
    for text in [
        "[play.pieces]\nknight = 501\n",
        "[eval.pieces]\nrook = -501\n",
    ] {
        let err = WeightSet::parse(text).expect_err("out of range");
        assert!(err.contains("between -500 and 500"), "{text:?}: {err}");
    }
    let err = WeightSet::parse("[play.pieces]\nknight = 1\nKnight = 2\n")
        .expect_err("one name in two cases is one piece");
    assert!(err.contains("duplicate key"), "{err}");
    let err = WeightSet::parse("[play.pieces]\nknight = \"fast\"\n").expect_err("not an integer");
    assert!(err.contains("needs an integer"), "{err}");
}
