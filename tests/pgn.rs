use std::process::Command;

const INPUT: &str = r#"[Event "CLI round trip"]
[Site "?"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 1-0
"#;

#[test]
fn cli_replays_and_rewrites_a_pgn_file() {
    let path =
        std::env::temp_dir().join(format!("angora-pgn-{}-{}.pgn", std::process::id(), line!()));
    std::fs::write(&path, INPUT).unwrap();
    let path_text = path.to_str().unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["pgn", "orthodox", path_text])
        .output()
        .expect("run pgn");
    assert!(
        output.status.success(),
        "pgn failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1. e4 e5"));
    assert!(stdout.contains("5. O-O Be7"));

    let rules = angora::rules::find("orthodox").expect("orthodox");
    let input = angora::pgn::parse(INPUT, rules.as_ref()).expect("the input is valid PGN");
    let games = angora::pgn::parse(&stdout, rules.as_ref()).expect("the CLI output is valid PGN");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].moves, input[0].moves);
    assert_eq!(games[0].result, input[0].result);
    assert_eq!(games[0].moves.len(), 10);
    assert_eq!(games[0].result, "1-0");

    let out_path = std::env::temp_dir().join(format!(
        "angora-pgn-out-{}-{}.pgn",
        std::process::id(),
        line!()
    ));
    let out_text = out_path.to_str().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["pgn", "orthodox", path_text, "--out", out_text])
        .output()
        .expect("run pgn --out");
    assert!(
        out.status.success(),
        "pgn --out failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let written = std::fs::read_to_string(&out_path).unwrap();
    assert_eq!(written, stdout);
    assert!(String::from_utf8_lossy(&out.stderr).contains("1 game(s) written"));

    std::fs::remove_file(path).ok();
    std::fs::remove_file(out_path).ok();
}

#[test]
fn cli_rejects_an_illegal_pgn_file() {
    let path = std::env::temp_dir().join(format!(
        "angora-bad-pgn-{}-{}.pgn",
        std::process::id(),
        line!()
    ));
    std::fs::write(&path, "1. e4 e5 2. Qxf7 1-0\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["pgn", "orthodox", path.to_str().unwrap()])
        .output()
        .expect("run pgn");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("illegal SAN"));
    std::fs::remove_file(path).ok();
}
