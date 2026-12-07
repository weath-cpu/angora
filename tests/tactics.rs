use std::process::Command;

use angora::search::Limits;

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("angora-tactics-{}-{name}", std::process::id()))
}

fn run(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(args)
        .output()
        .expect("the angora binary runs");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
    )
}

#[test]
fn the_suite_passes_at_its_depth() {
    let report = angora::tactics::check(Limits::depth(6)).unwrap();
    assert_eq!(report.failed, 0, "{:?}", report.failures);
    assert_eq!(report.passed, angora::tactics::CASES.len());
}

#[test]
fn a_shallow_run_fails_loudly() {
    // A one-node budget cannot search, so the suite must count the cases it misses as
    // failures, not skip them.
    let report = angora::tactics::check(Limits::nodes(1)).unwrap();
    assert!(report.failed > 0, "an unsearchable suite must not pass");
    assert_eq!(report.failed, report.failures.len());
}

#[test]
fn the_command_runs_the_suite() {
    let (ok, text) = run(&["tactics", "--depth", "6"]);
    assert!(ok, "{text}");
    assert!(text.contains("tactics: 5 passed, 0 failed"), "{text}");
}

#[test]
fn a_match_is_saved_and_replayed() {
    let path = temp("record");
    let path_text = path.to_str().unwrap();
    let (ok, text) = run(&[
        "match",
        "--games",
        "2",
        "--depth",
        "2",
        "--ref-depth",
        "4",
        "--save",
        path_text,
    ]);
    assert!(ok, "{text}");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with(angora::replay::HEADER), "{saved}");
    assert!(saved.contains("# variant orthodox"), "{saved}");
    let records: Vec<&str> = saved
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(records.len(), 2, "{saved}");
    for line in records {
        let fields: Vec<&str> = line.splitn(4, '|').collect();
        assert_eq!(fields.len(), 4, "{line}");
        assert!(matches!(fields[1], "white" | "black"), "{line}");
        assert!(matches!(fields[2], "win" | "draw" | "loss"), "{line}");
        assert!(!fields[3].is_empty(), "{line}");
    }
    let (ok, text) = run(&["tactics", "--depth", "6", "--replay", path_text]);
    assert!(ok, "{text}");
    assert!(text.contains("replay:"), "{text}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_record_replays_under_its_own_variant() {
    // An orthodox replay would reject the blessing move c3d4 (a bishop cannot move onto its
    // own piece), so this record only replays when the variant line is honoured.
    let path = temp("remorse");
    std::fs::write(
        &path,
        format!(
            "{}\n{}remorse\n{}|white|loss|d1d4 e8e7 c3d4\n",
            angora::replay::HEADER,
            angora::replay::VARIANT_PREFIX,
            "4k3/8/8/8/3p4/2B5/8/3RK3 w - - 0 1"
        ),
    )
    .unwrap();
    let summary = angora::replay::run(path.to_str().unwrap(), None, 100)
        .expect("a Remorse record must replay under Remorse rules");
    assert_eq!(summary.lost, 1);
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_illegal_record_fails_loudly() {
    let path = temp("illegal");
    std::fs::write(
        &path,
        format!(
            "{}\n{}|white|loss|e2e4 e7e5 e2e4\n",
            angora::replay::HEADER,
            angora::rules::ORTHODOX_FEN
        ),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args([
            "tactics",
            "--depth",
            "6",
            "--replay",
            path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success(), "an illegal record must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("illegal"), "{stderr}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn old_records_with_each_result_load() {
    let path = temp("results");
    std::fs::write(
        &path,
        format!(
            "{}\n{}|white|win|e2e4\n{}|black|draw|e2e4\n{}|white|loss|e2e4\n",
            angora::replay::HEADER,
            angora::rules::ORTHODOX_FEN,
            angora::rules::ORTHODOX_FEN,
            angora::rules::ORTHODOX_FEN
        ),
    )
    .unwrap();
    let summary = angora::replay::run(path.to_str().unwrap(), None, 100).unwrap();
    assert_eq!(summary.lost, 1, "only the loss is replayed");
    assert_eq!(summary.points, 0, "no reference, so no point of loss");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_lost_game_marks_where_the_reference_disagrees() {
    let path = temp("lost");
    std::fs::write(
        &path,
        format!(
            "{}\n{}|white|loss|e2e4 e7e5\n",
            angora::replay::HEADER,
            angora::rules::ORTHODOX_FEN
        ),
    )
    .unwrap();
    let reference = "while read line; do case \"$line\" in uci) echo uciok;; isready) echo readyok;; go*) echo bestmove d2d4;; quit) exit 0;; esac; done";
    let (ok, text) = run(&[
        "tactics",
        "--depth",
        "6",
        "--replay",
        path.to_str().unwrap(),
        "--reference",
        reference,
        "--ref-movetime",
        "20",
    ]);
    assert!(ok, "{text}");
    assert!(text.contains("point of loss"), "{text}");
    assert!(text.contains("engine played e2e4"), "{text}");
    assert!(text.contains("reference plays d2d4"), "{text}");
    let _ = std::fs::remove_file(path);
}
