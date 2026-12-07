use std::io::Write;
use std::process::{Command, Stdio};

const CASTLE_FILE: &str = r#"
[variant]
name = "castle960"
start_fen = "rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1"

[board]
width = 8
height = 8

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.rook]
betza = "R"
value = 500

[castling.queenside]
side = "white"
king_from = "b1"
king_to = "c1"
rook_from = "a1"
rook_to = "d1"

[castling.kingside]
side = "white"
king_from = "b1"
king_to = "g1"
rook_from = "h1"
rook_to = "f1"

[castling.queenside-black]
side = "black"
king_from = "b8"
king_to = "c8"
rook_from = "a8"
rook_to = "d8"

[castling.kingside-black]
side = "black"
king_from = "b8"
king_to = "g8"
rook_from = "h8"
rook_to = "f8"
"#;

const CASTLE_FEN: &str = "rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1";

const STAY_CASTLE_FILE: &str = r#"
[variant]
name = "castle-stay"
start_fen = "4k3/8/8/8/8/8/8/6KR w K - 0 1"

[board]
width = 8
height = 8

[pieces.king]
symbol = "k"
betza = "K"
royal = true

[pieces.rook]
betza = "R"
value = 500

[castling.kingside]
side = "white"
king_from = "g1"
king_to = "g1"
rook_from = "h1"
rook_to = "f1"
"#;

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

#[test]
fn file_defined_castling_is_generated_applied_and_printed() {
    let rules = angora::variant_file::parse(CASTLE_FILE, "castle").expect("castling variant");
    assert_eq!(rules.variant().castlings.len(), 4);
    assert_eq!(
        rules.start_position().fen(rules.variant()),
        CASTLE_FEN,
        "K/Q rights follow the rook side, not section order"
    );

    let shredder = rules
        .position("rk5r/8/8/8/8/8/8/RK5R w HAha - 0 1")
        .expect("Shredder-FEN castle rights");
    assert_eq!(
        shredder.fen(rules.variant()),
        CASTLE_FEN,
        "file-letter rights normalise to the K/Q form"
    );

    let mut pos = rules.start_position();
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    let queenside = legal
        .iter()
        .copied()
        .find(|mv| {
            mv.is_castle()
                && mv.from() == pos.geom.parse_sq("b1").unwrap()
                && mv.to() == pos.geom.parse_sq("c1").unwrap()
        })
        .expect("white queenside castle");
    let kingside = legal
        .iter()
        .copied()
        .find(|mv| {
            mv.is_castle()
                && mv.from() == pos.geom.parse_sq("b1").unwrap()
                && mv.to() == pos.geom.parse_sq("g1").unwrap()
        })
        .expect("white kingside castle");
    assert!(
        legal.iter().any(|mv| !mv.is_castle()
            && mv.from() == queenside.from()
            && mv.to() == queenside.to()),
        "the ordinary king step still exists"
    );

    assert_eq!(
        angora::pgn::san(&pos, rules.as_ref(), queenside).unwrap(),
        "O-O-O"
    );
    assert_eq!(
        angora::uci::move_text(&pos, rules.variant(), queenside),
        "b1a1",
        "the ambiguous king step must use king-to-rook notation"
    );
    assert_eq!(
        angora::pgn::parse_san(&pos, rules.as_ref(), "O-O-O").unwrap(),
        queenside
    );
    assert_eq!(
        angora::pgn::san(&pos, rules.as_ref(), kingside).unwrap(),
        "O-O"
    );

    pos.make(queenside, rules.variant());
    assert_eq!(
        pos.fen(rules.variant()),
        "rk5r/8/8/8/8/8/8/2KR3R b kq - 1 1"
    );
    assert!(pos.square(pos.geom.parse_sq("a1").unwrap()).is_empty());
    assert!(!pos.square(pos.geom.parse_sq("d1").unwrap()).is_empty());
}

#[test]
fn chess960_castling_allows_the_king_to_stay_on_its_square() {
    let rules = angora::variant_file::parse(STAY_CASTLE_FILE, "stay").expect("stay castle");
    let mut pos = rules.start_position();
    let g1 = pos.geom.parse_sq("g1").unwrap();
    let h1 = pos.geom.parse_sq("h1").unwrap();
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    let castle = legal
        .iter()
        .copied()
        .find(|mv| mv.is_castle() && mv.from() == g1 && mv.to() == g1)
        .expect("king-stays castle");
    assert_eq!(
        angora::pgn::san(&pos, rules.as_ref(), castle).unwrap(),
        "O-O"
    );
    assert_eq!(
        angora::uci::move_text(&pos, rules.variant(), castle),
        "g1h1"
    );
    assert_eq!(
        angora::pgn::parse_san(&pos, rules.as_ref(), "O-O").unwrap(),
        castle
    );
    let start_fen = pos.fen(rules.variant());
    let start_hash = pos.hash();
    pos.make(castle, rules.variant());
    assert_eq!(pos.fen(rules.variant()), "4k3/8/8/8/8/8/8/5RK1 b - - 1 1");
    assert!(pos.square(h1).is_empty());
    pos.unmake(castle, rules.variant());
    assert_eq!(pos.fen(rules.variant()), start_fen);
    assert_eq!(pos.hash(), start_hash);
}

#[test]
fn chess960_castling_allows_the_rook_to_stay_on_its_square() {
    let text = STAY_CASTLE_FILE
        .replace("4k3/8/8/8/8/8/8/6KR w K", "4k3/8/8/8/8/8/8/4KR2 w K")
        .replace("king_from = \"g1\"", "king_from = \"e1\"")
        .replace("rook_from = \"h1\"", "rook_from = \"f1\"");
    let rules = angora::variant_file::parse(&text, "stay").expect("rook-stays castle");
    let pos = rules.start_position();
    let e1 = pos.geom.parse_sq("e1").unwrap();
    let g1 = pos.geom.parse_sq("g1").unwrap();
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut pos.clone(), rules.as_ref(), &mut legal);
    let castle = legal
        .iter()
        .copied()
        .find(|mv| mv.is_castle() && mv.from() == e1 && mv.to() == g1)
        .expect("rook-stays castle");
    assert_eq!(
        angora::uci::move_text(&pos, rules.variant(), castle),
        "e1g1"
    );
    let mut after = pos;
    after.make(castle, rules.variant());
    assert_eq!(after.fen(rules.variant()), "4k3/8/8/8/8/8/8/5RK1 b - - 1 1");
}

#[test]
fn file_defined_castling_round_trips_through_pgn() {
    let rules = angora::variant_file::parse(CASTLE_FILE, "castle").expect("castling variant");
    let text = r#"
[Event "castle960"]
[SetUp "1"]
[FEN "rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1"]
[Result "*"]

1. O-O-O O-O-O *

[Event "kingside"]
[SetUp "1"]
[FEN "rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1"]
[Result "*"]

1. O-O O-O-O *
"#;
    let games = angora::pgn::parse(text, rules.as_ref()).expect("parse custom castling PGN");
    assert_eq!(games.len(), 2);
    assert!(games.iter().all(|game| game.moves.len() == 2));
    assert!(games
        .iter()
        .flat_map(|game| &game.moves)
        .all(|mv| mv.is_castle()));
    let written = angora::pgn::write(&games, rules.as_ref()).expect("write custom castling PGN");
    assert!(written.contains("1. O-O-O O-O-O"), "{written}");
    assert!(written.contains("1. O-O O-O-O"), "{written}");
    let again = angora::pgn::parse(&written, rules.as_ref()).expect("reparse custom castling PGN");
    assert_eq!(again.len(), 2);
    assert_eq!(again[0].moves, games[0].moves);
    assert_eq!(again[1].moves, games[1].moves);
}

#[test]
fn file_defined_castling_rejects_bad_rules_and_illegal_castles() {
    // A rights flag without the piece it names is a data error, not a castle that silently
    // disappears from generation.
    let missing_rook = CASTLE_FILE.replace(
        "rk5r/8/8/8/8/8/8/RK5R w KQkq",
        "rk5r/8/8/8/8/8/8/1K5R w KQkq",
    );
    assert!(angora::variant_file::parse(&missing_rook, "castle")
        .err()
        .expect("missing castling rook is rejected")
        .contains("non-royal"));

    let duplicate_side = CASTLE_FILE.replace("rook_from = \"h1\"", "rook_from = \"a1\"");
    let duplicate_error = angora::variant_file::parse(&duplicate_side, "castle")
        .err()
        .expect("two kingside castles are rejected");
    assert!(duplicate_error.contains("already has"), "{duplicate_error}");

    // Without castling sections the old FEN-rights rejection still holds.
    let no_rules = CASTLE_FILE
        .replace("\n[castling.queenside]\nside = \"white\"\nking_from = \"b1\"\nking_to = \"c1\"\nrook_from = \"a1\"\nrook_to = \"d1\"\n", "")
        .replace("\n[castling.kingside]\nside = \"white\"\nking_from = \"b1\"\nking_to = \"g1\"\nrook_from = \"h1\"\nrook_to = \"f1\"\n", "")
        .replace("\n[castling.queenside-black]\nside = \"black\"\nking_from = \"b8\"\nking_to = \"c8\"\nrook_from = \"a8\"\nrook_to = \"d8\"\n", "")
        .replace("\n[castling.kingside-black]\nside = \"black\"\nking_from = \"b8\"\nking_to = \"g8\"\nrook_from = \"h8\"\nrook_to = \"f8\"\n", "");
    assert!(angora::variant_file::parse(&no_rules, "castle")
        .err()
        .expect("FEN rights without rules are rejected")
        .contains("no kingside"));

    let rules = angora::variant_file::parse(CASTLE_FILE, "castle").unwrap();
    let no_rights = rules.position("rk5r/8/8/8/8/8/8/RK5R w - - 0 1").unwrap();
    assert!(angora::pgn::parse_san(&no_rights, rules.as_ref(), "O-O-O")
        .unwrap_err()
        .contains("illegal"));

    // The c-file rook makes c1, a square the king crosses, unsafe.
    let attacked = rules
        .position("rkr4r/8/8/8/8/8/8/RK5R w KQkq - 0 1")
        .unwrap();
    let mut legal = Vec::new();
    angora::movegen::generate_legal_into(&mut attacked.clone(), rules.as_ref(), &mut legal);
    assert!(!legal.iter().any(|mv| mv.is_castle()));
    assert!(angora::pgn::parse_san(&attacked, rules.as_ref(), "O-O-O")
        .unwrap_err()
        .contains("illegal"));
}

#[test]
fn cli_uses_file_defined_castling_for_pgn_and_moves() {
    let dir = std::env::temp_dir();
    let tag = format!("{}-{}", std::process::id(), line!());
    let variant_path = dir.join(format!("angora-castle-{tag}.toml"));
    let pgn_path = dir.join(format!("angora-castle-{tag}.pgn"));
    std::fs::write(&variant_path, CASTLE_FILE).unwrap();
    std::fs::write(
        &pgn_path,
        "[Event \"cli castle\"]\n[SetUp \"1\"]\n[FEN \"rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1\"]\n[Result \"*\"]\n\n1. O-O-O O-O-O *\n",
    )
    .unwrap();
    let variant_text = variant_path.to_str().unwrap();
    let pgn_text = pgn_path.to_str().unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["pgn", "--variant-file", variant_text, pgn_text])
        .output()
        .expect("run pgn");
    assert!(
        output.status.success(),
        "pgn failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1. O-O-O O-O-O"), "{stdout}");

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["move", "--variant-file", variant_text, CASTLE_FEN, "b1a1"])
        .output()
        .expect("run move");
    assert!(
        output.status.success(),
        "move failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("2KR3R b kq - 1 1"));

    let output = Command::new(env!("CARGO_BIN_EXE_angora"))
        .args(["perft", "--variant-file", variant_text, "1"])
        .output()
        .expect("run perft");
    assert!(
        output.status.success(),
        "perft failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("perft 1 = 24 nodes"));

    std::fs::remove_file(variant_path).ok();
    std::fs::remove_file(pgn_path).ok();
}
