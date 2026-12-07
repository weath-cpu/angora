use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use angora::movegen;
use angora::rules;
use angora::search::Limits;
use angora::uci;

#[test]
fn move_text_round_trips_through_parse() {
    let rules = rules::find("orthodox").unwrap();
    let mut pos = rules.position(rules::ORTHODOX_FEN).unwrap();
    let v = rules.variant();
    for text in ["e2e4", "e7e5", "g1f3", "b8c6"] {
        let mut legal = Vec::new();
        movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let mv = uci::parse_move(v, &pos, &legal, text).expect(text);
        assert_eq!(uci::move_text(&pos, v, mv), text);
        pos.make(mv, v);
    }
    let mut legal = Vec::new();
    movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
    assert!(
        uci::parse_move(v, &pos, &legal, "é2e4").is_none(),
        "a malformed non-ASCII move is rejected, not a panic"
    );
}

#[test]
fn promotion_carries_its_letter() {
    let rules = rules::find("orthodox").unwrap();
    let pos = rules.position("8/P7/8/8/8/8/k7/7K w - - 0 1").unwrap();
    let v = rules.variant();
    let mut legal = Vec::new();
    movegen::generate_legal_into(&mut pos.clone(), rules.as_ref(), &mut legal);
    let mv = uci::parse_move(v, &pos, &legal, "a7a8q").expect("a7a8q");
    assert_eq!(uci::move_text(&pos, v, mv), "a7a8q");
    assert!(
        uci::parse_move(v, &pos, &legal, "a7a8k").is_none(),
        "a king promotion is never legal"
    );
}

#[test]
fn castling_is_king_from_to() {
    let rules = rules::find("orthodox").unwrap();
    let pos = rules
        .position("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")
        .unwrap();
    let v = rules.variant();
    let mut legal = Vec::new();
    movegen::generate_legal_into(&mut pos.clone(), rules.as_ref(), &mut legal);
    let mv = uci::parse_move(v, &pos, &legal, "e1g1").expect("e1g1");
    assert_eq!(uci::move_text(&pos, v, mv), "e1g1");
}

fn spawn_server() -> (Child, ChildStdin) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_angora"))
        .arg("uci")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    (child, stdin)
}

fn spawn_output_reader(stdout: ChildStdout) -> (mpsc::Receiver<String>, thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (rx, reader)
}

fn wait_for_child(mut child: Child, timeout: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().expect("wait for UCI server") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("UCI server did not finish within {timeout:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_output(mut child: Child, timeout: Duration) -> String {
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        BufReader::new(stdout)
            .read_to_string(&mut text)
            .expect("read UCI stdout");
        text
    });
    let status = wait_for_child(child, timeout);
    let text = reader.join().unwrap_or_default();
    assert!(status.success(), "UCI server failed: {text}");
    text
}

#[test]
fn the_server_answers_uci() {
    let (mut child, mut stdin) = spawn_server();
    let stdout = child.stdout.take().unwrap();
    let (rx, reader) = spawn_output_reader(stdout);
    writeln!(stdin, "uci\nisready\nposition startpos\ngo depth 2").unwrap();
    stdin.flush().unwrap();

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut text = String::new();
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let done = line.starts_with("bestmove ");
                text.push_str(&line);
                text.push('\n');
                if done {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(text.contains("uciok"), "{text}");
    assert!(text.contains("readyok"), "{text}");
    assert!(text.contains("info depth 1 "), "{text}");
    assert!(text.contains("info depth 2 "), "{text}");
    assert!(text.contains("score cp "), "{text}");
    assert!(text.contains(" nodes "), "{text}");
    assert!(text.contains(" pv "), "{text}");
    assert!(text.contains("bestmove "), "{text}");

    writeln!(stdin, "quit").unwrap();
    drop(stdin);
    let status = wait_for_child(child, Duration::from_secs(2));
    assert!(status.success(), "UCI server failed: {text}");
    reader.join().unwrap();
}

#[test]
fn the_server_uses_the_clock_and_answers_stop() {
    let (child, mut stdin) = spawn_server();
    writeln!(stdin, "uci\nposition startpos\ngo wtime 1000 btime 1000").unwrap();
    stdin.flush().unwrap();
    thread::sleep(Duration::from_millis(20));
    writeln!(stdin, "isready\nstop\nquit").unwrap();
    drop(stdin);
    let text = wait_for_output(child, Duration::from_secs(3));
    assert!(text.contains("readyok"), "{text}");
    assert!(text.contains("bestmove "), "{text}");
}

#[test]
fn infinite_search_stops_on_stop() {
    let (mut child, mut stdin) = spawn_server();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    writeln!(stdin, "uci\nposition startpos\ngo infinite\nisready").unwrap();
    stdin.flush().unwrap();

    // Wait for the server to prove it is still reading commands while the search runs.
    let mut saw_ready = false;
    let ready_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < ready_deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) if line == "readyok" => {
                saw_ready = true;
                break;
            }
            Ok(line) => assert!(
                !line.starts_with("bestmove "),
                "the infinite search ended before stop: {line}"
            ),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the UCI server closed its output before readyok")
            }
        }
    }
    assert!(
        saw_ready,
        "the server did not answer isready during the search"
    );

    // An infinite search must still be alive after a real interval, with no bestmove.
    thread::sleep(Duration::from_millis(150));
    while let Ok(line) = rx.try_recv() {
        assert!(
            !line.starts_with("bestmove "),
            "the infinite search ended before stop: {line}"
        );
    }
    assert!(
        child.try_wait().unwrap().is_none(),
        "the UCI server exited before stop"
    );

    writeln!(stdin, "stop").unwrap();
    stdin.flush().unwrap();
    let stop_deadline = Instant::now() + Duration::from_secs(2);
    let mut bestmove = None;
    while Instant::now() < stop_deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) if line.starts_with("bestmove ") => {
                bestmove = Some(line);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the UCI server closed before answering stop")
            }
        }
    }
    assert!(
        bestmove.is_some(),
        "stop did not interrupt the running infinite search"
    );

    writeln!(stdin, "quit").unwrap();
    drop(stdin);
    let exit_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "the UCI server failed after stop");
            break;
        }
        if Instant::now() >= exit_deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the UCI server did not exit after quit");
        }
        thread::sleep(Duration::from_millis(10));
    }
    reader.join().unwrap();
}

#[test]
fn the_server_accepts_a_node_limit() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_angora"))
        .arg("uci")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "uci\nisready\nposition startpos\ngo nodes 1\nquit").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("bestmove "), "{text}");
}

#[test]
fn the_server_reports_a_bad_position_and_keeps_serving() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_angora"))
        .arg("uci")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "uci\nisready\nposition\nposition fen not-a-fen\ngo depth 1\nquit"
    )
    .unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "the server exited after a bad position: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        text.matches("info string position error:").count(),
        2,
        "{text}"
    );
    assert!(text.contains("bestmove "), "{text}");
}

#[test]
fn options_are_sent_before_the_handshake() {
    let script = std::env::temp_dir().join(format!("angora-uci-{}.sh", std::process::id()));
    let out = std::env::temp_dir().join(format!("angora-uci-{}.log", std::process::id()));
    std::fs::write(
        &script,
        "seen=0\nwhile read line; do\n  case \"$line\" in\n    uci) echo uciok ;;\n    setoption*) seen=1; echo \"$line\" >> \"$1\" ;;\n    isready) if [ \"$seen\" = 1 ]; then echo readyok; else exit 1; fi ;;\n    go*) echo bestmove e2e4 ;;\n    quit) exit 0 ;;\n  esac\ndone\n",
    )
    .unwrap();
    let _ = std::fs::remove_file(&out);
    let command = format!("sh {} {}", script.display(), out.display());
    let options = vec![("UCI_Elo".to_string(), "1320".to_string())];
    let mut engine = uci::ForeignEngine::spawn_with_options(&command, &options).unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        written.contains("setoption name UCI_Elo value 1320"),
        "{written}"
    );
    let mv = engine
        .best_move(
            rules::ORTHODOX_FEN,
            &[],
            Limits::movetime(std::time::Duration::from_millis(20)),
        )
        .unwrap();
    assert_eq!(mv.as_deref(), Some("e2e4"));
    drop(engine);
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_file(out);
}

#[test]
fn a_foreign_engine_is_driven() {
    // A minimal UCI engine: always answers e2e4 on the start position.
    let command = "while read line; do case \"$line\" in uci) echo uciok;; isready) echo readyok;; go*) echo bestmove e2e4;; quit) exit 0;; esac; done";
    let mut engine = uci::ForeignEngine::spawn(command).unwrap();
    let mv = engine
        .best_move(
            rules::ORTHODOX_FEN,
            &[],
            Limits::movetime(std::time::Duration::from_millis(50)),
        )
        .unwrap();
    assert_eq!(mv.as_deref(), Some("e2e4"));
}

#[test]
fn a_foreign_engine_gets_a_node_limit() {
    let script = std::env::temp_dir().join(format!("angora-nodes-{}.sh", std::process::id()));
    let out = std::env::temp_dir().join(format!("angora-nodes-{}.log", std::process::id()));
    std::fs::write(
        &script,
        "while read line; do\n  case \"$line\" in\n    uci) echo uciok ;;\n    isready) echo readyok ;;\n    go*) echo \"$line\" >> \"$1\"; echo bestmove e2e4 ;;\n    quit) exit 0 ;;\n  esac\ndone\n",
    )
    .unwrap();
    let _ = std::fs::remove_file(&out);
    let command = format!("sh {} {}", script.display(), out.display());
    let mut engine = uci::ForeignEngine::spawn(&command).unwrap();
    let mv = engine
        .best_move(rules::ORTHODOX_FEN, &[], Limits::nodes(1_234))
        .unwrap();
    assert_eq!(mv.as_deref(), Some("e2e4"));
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("go nodes 1234"), "{written}");
    drop(engine);
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_file(out);
}
