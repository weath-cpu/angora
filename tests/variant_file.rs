use std::io::Write;
use std::process::{Command, Stdio};

const FILE: &str = r#"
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
fn cli_commands_accept_a_variant_file() {
    let path = std::env::temp_dir().join(format!(
        "angora-variant-file-{}-{}.toml",
        std::process::id(),
        line!()
    ));
    std::fs::write(&path, FILE).unwrap();
    let path_text = path.to_str().unwrap();

    let rules = angora::variant_file::load(path_text).expect("variant file loads");
    assert_eq!(rules.name(), "archbishop-lite");
    assert_eq!(rules.variant().find_kind(angora::Side::White, 'a'), Some(3));

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["perft", "--variant-file", path_text, "1"])
        .output()
        .expect("run perft");
    assert!(
        output.status.success(),
        "perft failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("perft 1 ="));

    let mut child = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["play", "--variant-file", path_text, "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run play");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"quit\n")
        .expect("send quit");
    let output = child.wait_with_output().expect("finish play");
    assert!(
        output.status.success(),
        "play failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("variant archbishop-lite"));

    std::fs::remove_file(path).ok();
}
