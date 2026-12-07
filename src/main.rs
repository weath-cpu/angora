use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

use angora::board::Move;
use angora::perft::{perft, perft_divide};
use angora::rules::{self, GameRules, Outcome};
use angora::search::{self, Limits};
use angora::{Position, Side};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(|s| s.as_str()) {
        None | Some("help") | Some("--help") | Some("-h") => {
            usage();
            Ok(())
        }
        Some("variants") => {
            list_variants();
            Ok(())
        }
        Some("fen") => cmd_fen(&args[1..]),
        Some("perft") => cmd_perft(&args[1..]),
        Some("divide") => cmd_divide(&args[1..]),
        Some("play") => cmd_play(&args[1..]),
        Some("move") => cmd_move(&args[1..]),
        Some("pgn") => cmd_pgn(&args[1..]),
        Some("uci") => cmd_uci(&args[1..]),
        Some("tactics") => cmd_tactics(&args[1..]),
        Some("bench") => cmd_bench(),
        Some("stats") => cmd_stats(&args[1..]),
        Some("match") => cmd_match(&args[1..]),
        Some(other) => Err(format!("unknown command {other:?} (try `angora help`)")),
    };
    if let Err(message) = result {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

fn usage() {
    println!("angora {}", angora::VERSION);
    println!("usage:");
    println!("  angora variants                 list built-in variants");
    println!("  angora fen <variant> [fen]      print / round-trip a FEN");
    println!("  angora perft <variant> <depth> [fen]");
    println!("  angora divide <variant> <depth> [fen]");
    println!("  angora play <variant> [depth] [fen]");
    println!("  angora move <variant> <fen> <moves...>   apply moves and print the result");
    println!("  angora pgn <variant> <file> [--out FILE]  replay and rewrite canonical PGN");
    println!(
        "  replace <variant> with --variant-file FILE in fen, perft, divide, play, move, pgn and uci"
    );
    println!("  angora bench                    perft suite + search benchmark");
    println!("  angora stats WINS DRAWS LOSSES  score, Elo and 95% interval for a recorded tally");
    println!("  angora uci [variant]           speak UCI on stdin/stdout");
    println!("  angora tactics [--depth D | --movetime MS] [--replay FILE [--reference CMD [--ref-movetime MS]]]");
    println!(
        "                                  run the known tactical suite; replay a match record;"
    );
    println!("                                  --ref-movetime sets the reference clock (default 100 ms)");
    println!("  angora match [--games N] [--variant NAME] [--depth D | --movetime MS | --nodes N] [--ref-depth D] [--engine CMD] [--engine-option NAME=VALUE] [--engine-tuning current|aggressive] [--seed N] [--openings default|long] [--opening-offset N] [--threads N] [--save FILE]");
    println!(
        "                                  --opening-offset starts a batch at an opening index;"
    );
    println!("                                  --engine-elo N / --engine-skill N limit a foreign engine;");
    println!("                                  --engine-nodes N sets its node budget");
    println!("                [--opponent self|reference|random|baseline]");
    println!("                                  self-play / reference match with an elo estimate;");
    println!("                                  --movetime gives the engine MS per move instead of a depth;");
    println!(
        "                                  --nodes fixes its work per move (the foreign default)"
    );
    println!("                                  --threads N runs N games concurrently (default: all cores, max 8)");
}

fn ruleset(name: &str) -> Result<Box<dyn GameRules>, String> {
    rules::find(name).ok_or_else(|| format!("unknown variant {name:?} (try `angora variants`)"))
}

/// A built-in name in the first argument, or `--variant-file FILE`.
fn rules_from_args(args: &[String]) -> Result<(Box<dyn GameRules>, usize), String> {
    if args.first().map(String::as_str) == Some("--variant-file") {
        let path = args.get(1).ok_or("--variant-file needs a file path")?;
        Ok((angora::variant_file::load(path)?, 2))
    } else {
        let name = args
            .first()
            .ok_or("expected a variant name or --variant-file FILE")?;
        Ok((ruleset(name)?, 1))
    }
}

fn position_from(rules: &dyn GameRules, args: &[String]) -> Result<Position, String> {
    if args.is_empty() {
        Ok(rules.start_position())
    } else {
        rules.position(&args.join(" "))
    }
}

fn list_variants() {
    for rules in rules::builtins() {
        let v = rules.variant();
        let pieces: String = v.pieces[0].iter().skip(1).map(|p| p.sym).collect();
        println!(
            "{:<12} {}x{}  pieces: {:<8} castlings: {}",
            rules.name(),
            v.width,
            v.height,
            pieces,
            v.castlings.len()
        );
    }
}

fn cmd_fen(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let fen = if args.len() > used {
        args[used..].join(" ")
    } else {
        rules.start_fen().to_string()
    };
    let pos = rules.position(&fen)?;
    println!("{}", pos.fen(rules.variant()));
    Ok(())
}

fn cmd_perft(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let depth: u32 = args
        .get(used)
        .ok_or("perft needs a depth")?
        .parse()
        .map_err(|_| "depth must be a number")?;
    let mut pos = position_from(rules.as_ref(), args.get(used + 1..).unwrap_or(&[]))?;
    let started = Instant::now();
    let nodes = perft(&mut pos, rules.as_ref(), depth);
    let elapsed = started.elapsed();
    println!(
        "{} perft {} = {} nodes ({:.0} nps, {:.3}s)",
        rules.name(),
        depth,
        nodes,
        nodes as f64 / elapsed.as_secs_f64().max(1e-9),
        elapsed.as_secs_f64()
    );
    Ok(())
}

fn cmd_divide(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let depth: u32 = args
        .get(used)
        .ok_or("divide needs a depth")?
        .parse()
        .map_err(|_| "depth must be a number")?;
    let mut pos = position_from(rules.as_ref(), args.get(used + 1..).unwrap_or(&[]))?;
    let mut total = 0;
    for (mv, nodes) in perft_divide(&mut pos, rules.as_ref(), depth) {
        println!("{:>10}  {}", nodes, move_string(&pos, rules.as_ref(), mv));
        total += nodes;
    }
    println!("total {}", total);
    Ok(())
}

fn cmd_move(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let fen = args
        .get(used)
        .ok_or("move needs a quoted FEN followed by moves")?;
    let mut pos = rules.position(fen)?;
    let v = rules.variant();
    for text in &args[used + 1..] {
        let mut legal = Vec::new();
        angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let mv = angora::uci::parse_move(v, &pos, &legal, text)
            .ok_or_else(|| format!("illegal move {text:?} in {}", pos.fen(v)))?;
        pos.make(mv, v);
    }
    println!("{}", pos.fen(v));
    print!("{}", pos.to_ascii(v));
    Ok(())
}

fn move_string(pos: &Position, rules: &dyn GameRules, mv: Move) -> String {
    let mut out = angora::uci::move_text(pos, rules.variant(), mv);
    if mv.is_en_passant() {
        out.push_str("(ep)");
    }
    out
}

fn cmd_pgn(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let input = args.get(used).ok_or("pgn needs a PGN file")?;
    let mut output = None;
    let mut i = used + 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                output = Some(args.get(i + 1).ok_or("--out needs a file")?.clone());
                i += 2;
            }
            other => return Err(format!("unknown pgn argument {other:?}")),
        }
    }
    let games = angora::pgn::read(input, rules.as_ref())?;
    if games.is_empty() {
        return Err(format!("no PGN games found in {input:?}"));
    }
    let text = angora::pgn::write(&games, rules.as_ref())?;
    match output {
        Some(path) => {
            std::fs::write(&path, text).map_err(|e| format!("cannot write PGN {path:?}: {e}"))?;
            eprintln!("pgn: {} game(s) written to {path}", games.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

fn cmd_play(args: &[String]) -> Result<(), String> {
    let (rules, used) = rules_from_args(args)?;
    let depth: u32 = match args.get(used) {
        Some(text) => text.parse().map_err(|_| "depth must be a number")?,
        None => 6,
    };
    let mut pos = position_from(rules.as_ref(), args.get(used + 1..).unwrap_or(&[]))?;
    let v = rules.variant();
    println!(
        "angora {} — variant {} ({}x{})",
        angora::VERSION,
        rules.name(),
        v.width,
        v.height
    );
    println!("type a move like e2e4; add a piece letter to promote (e7e8q); `quit` exits");
    if v.drops {
        println!("drop a held piece with a piece letter and @, e.g. Q@e4");
    }
    println!();
    let stdin = io::stdin();
    loop {
        print!("{}", pos.to_ascii(v));
        if let Some(outcome) = rules.outcome(&pos) {
            println!("game over: {outcome:?}");
            return Ok(());
        }
        print!("{} to move: ", pos.turn);
        io::stdout().flush().ok();

        let mut line = String::new();
        if stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Ok(());
        }
        let text = line.trim();
        match text {
            "" => continue,
            "quit" | "exit" | "q" => return Ok(()),
            _ => {}
        }

        let mut legal = Vec::new();
        angora::movegen::generate_legal_into(&mut pos, rules.as_ref(), &mut legal);
        let Some(mv) = angora::uci::parse_move(v, &pos, &legal, text) else {
            println!("not a legal move: {text:?}");
            continue;
        };
        pos.make(mv, v);

        let started = Instant::now();
        let result = search::search(&mut pos, rules.as_ref(), Limits::depth(depth));
        let elapsed = started.elapsed();
        match result.best {
            Some(best) => {
                println!(
                    "angora plays {}  (depth {} score {} nodes {} {:.0} knps)",
                    move_string(&pos, rules.as_ref(), best),
                    result.depth,
                    result.score,
                    result.nodes,
                    result.nodes as f64 / elapsed.as_secs_f64().max(1e-9) / 1000.0
                );
                pos.make(best, v);
            }
            None => println!("angora has no moves"),
        }
    }
}

fn cmd_bench() -> Result<(), String> {
    let orthodox = rules::find("orthodox").unwrap();
    let cases: [(&str, &str, u32, u64); 8] = [
        ("startpos", rules::ORTHODOX_FEN, 1, 20),
        ("startpos", rules::ORTHODOX_FEN, 2, 400),
        ("startpos", rules::ORTHODOX_FEN, 3, 8_902),
        ("startpos", rules::ORTHODOX_FEN, 4, 197_281),
        (
            "kiwipete",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            2,
            2_039,
        ),
        (
            "position3",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            3,
            2_812,
        ),
        (
            "position4",
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            3,
            9_467,
        ),
        (
            "promotions",
            "n1n5/PPPk4/8/8/8/8/4Kppp/5N1N b - - 0 1",
            2,
            496,
        ),
    ];
    let mut failures = 0;
    for (name, fen, depth, expected) in cases {
        let mut pos = orthodox.position(fen)?;
        let nodes = perft(&mut pos, orthodox.as_ref(), depth);
        let status = if nodes == expected { "ok" } else { "FAIL" };
        if nodes != expected {
            failures += 1;
        }
        println!("{status:>4}  {name:<10} depth {depth}: {nodes} (expected {expected})");
    }

    println!();
    // Deterministic: the same engine always searches the same tree, so this is the number to
    // compare between evaluator versions.
    let mut pos = orthodox.start_position();
    let started = Instant::now();
    let result = search::search(&mut pos, orthodox.as_ref(), Limits::depth(6));
    let elapsed = started.elapsed();
    println!(
        "depth-6 benchmark: depth {} score {} best {} nodes {} ({:.0} knps) in {:.3}s",
        result.depth,
        result.score,
        result
            .best
            .map(|mv| move_string(&pos, orthodox.as_ref(), mv))
            .unwrap_or_else(|| "none".into()),
        result.nodes,
        result.nodes as f64 / elapsed.as_secs_f64().max(1e-9) / 1000.0,
        elapsed.as_secs_f64()
    );

    // A small fixed-depth suite: changing a search threshold should move these deterministic
    // node counts and scores, while the times make a throughput loss visible. Kiwipete and
    // position 4 are the standard perft positions; knight-fork is the tactical suite's
    // non-mate case. Run this in release mode and compare every column, not only the start.
    let search_cases: [(&str, &str, u32); 4] = [
        ("pawn-ending", "4k3/8/8/3p4/3P4/8/8/4K3 w - - 0 1", 8),
        (
            "kiwipete",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            5,
        ),
        (
            "position4",
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            5,
        ),
        ("knight-fork", "q3k3/8/4N3/8/8/8/8/4K3 w - - 0 1", 6),
    ];
    println!("fixed-depth search suite:");
    for (name, fen, depth) in search_cases {
        let mut pos = orthodox.position(fen)?;
        let started = Instant::now();
        let result = search::search(&mut pos, orthodox.as_ref(), Limits::depth(depth));
        let elapsed = started.elapsed();
        println!(
            "  {name:<10} depth {} score {:>5} best {:<5} nodes {:>7} {:.3}s ({:.0} knps)",
            result.depth,
            result.score,
            result
                .best
                .map(|mv| move_string(&pos, orthodox.as_ref(), mv))
                .unwrap_or_else(|| "none".into()),
            result.nodes,
            elapsed.as_secs_f64(),
            result.nodes as f64 / elapsed.as_secs_f64().max(1e-9) / 1000.0
        );
    }

    let mut pos = orthodox.start_position();
    let started = Instant::now();
    let result = search::search(
        &mut pos,
        orthodox.as_ref(),
        Limits::movetime(Duration::from_millis(1_500)),
    );
    println!(
        "search: depth {} score {} best {} nodes {} ({:.0} knps) in {:.2}s",
        result.depth,
        result.score,
        result
            .best
            .map(|mv| move_string(&pos, orthodox.as_ref(), mv))
            .unwrap_or_else(|| "none".into()),
        result.nodes,
        result.nodes as f64 / started.elapsed().as_secs_f64().max(1e-9) / 1000.0,
        result.elapsed.as_secs_f64()
    );
    for rules in rules::builtins() {
        let pos = rules.start_position();
        println!(
            "{:<12} static eval {:>6}  fen {}",
            rules.name(),
            angora::eval::evaluate(&pos, rules.variant()),
            pos.fen(rules.variant())
        );
    }

    if failures > 0 {
        return Err(format!("{failures} perft case(s) failed"));
    }
    Ok(())
}

fn cmd_uci(args: &[String]) -> Result<(), String> {
    let rules = if args.is_empty() {
        ruleset("orthodox")?
    } else {
        rules_from_args(args)?.0
    };
    angora::uci::serve(rules.as_ref())
}

fn cmd_tactics(args: &[String]) -> Result<(), String> {
    let mut depth = 6u32;
    let mut movetime: Option<u64> = None;
    let mut replay: Option<String> = None;
    let mut reference: Option<String> = None;
    let mut ref_movetime: Option<u64> = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--depth" => depth = value.parse().map_err(|_| "--depth needs a number")?,
            "--movetime" => {
                movetime = Some(value.parse().map_err(|_| "--movetime needs milliseconds")?)
            }
            "--replay" => replay = Some(value.clone()),
            "--reference" => reference = Some(value.clone()),
            "--ref-movetime" => {
                ref_movetime = Some(
                    value
                        .parse()
                        .map_err(|_| "--ref-movetime needs milliseconds")?,
                )
            }
            other => return Err(format!("unknown tactics flag {other:?}")),
        }
        i += 2;
    }
    if replay.is_none() && (reference.is_some() || ref_movetime.is_some()) {
        return Err("--reference and --ref-movetime need --replay".into());
    }
    if reference.is_none() && ref_movetime.is_some() {
        return Err("--ref-movetime needs --reference".into());
    }
    let limits = match movetime {
        Some(ms) => Limits::movetime(Duration::from_millis(ms)),
        None => Limits::depth(depth),
    };
    println!(
        "tactics: {} known positions at {}",
        angora::tactics::CASES.len(),
        limit_label(limits)
    );
    let report = angora::tactics::check(limits)?;
    for failure in &report.failures {
        println!("FAIL {failure}");
    }
    println!(
        "tactics: {} passed, {} failed",
        report.passed, report.failed
    );
    if let Some(path) = replay {
        let summary =
            angora::replay::run(&path, reference.as_deref(), ref_movetime.unwrap_or(100))?;
        println!(
            "replay: {} lost games, {} points of loss",
            summary.lost, summary.points
        );
    }
    if report.failed > 0 {
        return Err(format!("{} tactical failures", report.failed));
    }
    Ok(())
}

fn limit_label(limits: Limits) -> String {
    match (limits.movetime, limits.nodes) {
        (Some(duration), _) => format!("{} ms/move", duration.as_millis()),
        (None, nodes) if nodes != u64::MAX => format!("{nodes} nodes/move"),
        (None, _) => format!("depth {}", limits.depth),
    }
}

fn cmd_match(args: &[String]) -> Result<(), String> {
    let mut games = 8usize;
    let mut depth = 4u32;
    let mut movetime: Option<u64> = None;
    let mut nodes: Option<u64> = None;
    let mut engine_nodes: Option<u64> = None;
    let mut ref_depth = 1u32;
    let mut threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8);
    let mut opponent = "reference";
    let mut variant = "orthodox";
    let mut openings = "default";
    let mut opening_offset = 0usize;
    let mut engine_command: Option<String> = None;
    let mut engine_elo: Option<u32> = None;
    let mut engine_skill: Option<u32> = None;
    let mut engine_option_args: Vec<(String, String)> = Vec::new();
    let mut engine_tuning = "current";
    let mut seed = 0x2026_1206u64;
    let mut save: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--games" => games = value.parse().map_err(|_| "--games needs a number")?,
            "--depth" => depth = value.parse().map_err(|_| "--depth needs a number")?,
            "--movetime" => {
                movetime = Some(value.parse().map_err(|_| "--movetime needs milliseconds")?)
            }
            "--nodes" => nodes = Some(value.parse().map_err(|_| "--nodes needs a number")?),
            "--engine-nodes" => {
                engine_nodes = Some(value.parse().map_err(|_| "--engine-nodes needs a number")?)
            }
            "--ref-depth" => ref_depth = value.parse().map_err(|_| "--ref-depth needs a number")?,
            "--threads" => threads = value.parse().map_err(|_| "--threads needs a number")?,
            "--variant" => variant = value,
            "--opponent" => opponent = value,
            "--openings" => openings = value,
            "--opening-offset" => {
                opening_offset = value
                    .parse()
                    .map_err(|_| "--opening-offset needs a number")?
            }
            "--engine" => engine_command = Some(value.clone()),
            "--engine-option" => {
                let (name, value) = value
                    .split_once('=')
                    .ok_or("--engine-option needs NAME=VALUE")?;
                if name.is_empty() {
                    return Err("--engine-option needs a name".into());
                }
                engine_option_args.push((name.to_string(), value.to_string()));
            }
            "--engine-tuning" => engine_tuning = value,
            "--seed" => seed = value.parse().map_err(|_| "--seed needs a number")?,
            "--engine-elo" => {
                engine_elo = Some(value.parse().map_err(|_| "--engine-elo needs a number")?)
            }
            "--engine-skill" => {
                engine_skill = Some(value.parse().map_err(|_| "--engine-skill needs a number")?)
            }
            "--save" => save = Some(value.clone()),
            other => return Err(format!("unknown match flag {other:?}")),
        }
        i += 2;
    }
    if games == 0 {
        return Err("--games must be at least 1".into());
    }
    if threads == 0 {
        return Err("--threads must be at least 1".into());
    }
    if nodes == Some(0) || engine_nodes == Some(0) {
        return Err("--nodes and --engine-nodes must be at least 1".into());
    }
    if nodes.is_some() && movetime.is_some() {
        return Err("--nodes and --movetime are mutually exclusive".into());
    }
    if engine_command.is_none()
        && (engine_elo.is_some() || engine_skill.is_some() || engine_nodes.is_some())
    {
        return Err("--engine-elo, --engine-skill and --engine-nodes need --engine".into());
    }
    if engine_command.is_some() && engine_tuning != "current" {
        return Err("--engine-tuning is for the built-in engine".into());
    }
    if engine_command.is_none() && !engine_option_args.is_empty() {
        return Err("--engine-option needs --engine".into());
    }
    if !matches!(engine_tuning, "current" | "aggressive") {
        return Err(format!(
            "unknown engine tuning {engine_tuning:?} (try current or aggressive)"
        ));
    }
    let predator_eval_opponent = opponent == "baseline";
    if predator_eval_opponent && variant != "predator" {
        return Err("--opponent baseline needs --variant predator".into());
    }
    if engine_command.is_some() && predator_eval_opponent {
        return Err("--opponent baseline is for the built-in Predator engine".into());
    }
    if engine_command.is_some() && !matches!(variant, "orthodox" | "predator") {
        return Err("--engine currently requires the orthodox or predator variant".into());
    }

    let rules = ruleset(variant)?;
    let limits = match nodes {
        Some(nodes) => Limits::nodes(nodes),
        None => match movetime {
            Some(ms) => Limits::movetime(Duration::from_millis(ms)),
            None => Limits::depth(depth),
        },
    };
    let engine_options: Vec<(String, String)> = {
        let mut options = Vec::new();
        if let Some(elo) = engine_elo {
            options.push(("UCI_LimitStrength".to_string(), "true".to_string()));
            options.push(("UCI_Elo".to_string(), elo.to_string()));
        }
        if let Some(skill) = engine_skill {
            options.push(("Skill Level".to_string(), skill.to_string()));
        }
        options.extend(engine_option_args.iter().cloned());
        options
    };
    let foreign_limits = match (engine_nodes.or(nodes), movetime) {
        (Some(nodes), _) => Limits::nodes(nodes),
        (None, Some(ms)) => Limits::movetime(Duration::from_millis(ms)),
        (None, None) => Limits::movetime(Duration::from_millis(100)),
    };
    let description = match &engine_command {
        Some(command) => {
            let mut detail = String::new();
            if let Some(elo) = engine_elo {
                detail.push_str(&format!(", limited to elo {elo}"));
            }
            if let Some(skill) = engine_skill {
                detail.push_str(&format!(", skill {skill}"));
            }
            format!(
                "the foreign engine {command:?} at {}{detail}",
                limit_label(foreign_limits)
            )
        }
        None => match opponent {
            "self" => "itself".to_string(),
            "reference" => format!("the same search at depth {ref_depth}"),
            "random" => "a random mover".to_string(),
            "baseline" => "Predator's baseline evaluator".to_string(),
            other => {
                return Err(format!(
                    "unknown opponent {other:?} (try self, reference, random or baseline)"
                ))
            }
        },
    };

    let list: &[&str] = match openings {
        "default" => &angora::matches::OPENINGS,
        "long" => &angora::matches::LONG_OPENINGS,
        other => return Err(format!("unknown openings {other:?} (try default or long)")),
    };
    // Drop transposed or repeated lines, so the sample cannot be inflated by the opening
    // list itself. Each opening is played from both colours.
    let fens = angora::matches::distinct_openings(list);
    if opening_offset >= fens.len() {
        return Err(format!(
            "--opening-offset must be less than {} for this opening set",
            fens.len()
        ));
    }
    // A complete opening set is `fens.len() * 2` games; a longer match repeats
    // it in the same order, so `--games 32` really plays 32 games, not 16. The
    // optional offset starts a batch at a different opening.
    let pairs = angora::matches::opening_pairs(&fens, opening_offset, games);
    let (openings_used, played_distinct) = angora::matches::distinct_game_budget(fens.len(), games);
    let repeats = games - played_distinct;
    let engine_spec = if variant == "predator" {
        format!("Predator evaluator, {}", limit_label(limits))
    } else if engine_tuning == "aggressive" {
        format!("{} (aggressive null/LMR)", limit_label(limits))
    } else {
        limit_label(limits)
    };
    println!(
        "match: engine {engine_spec} vs {description} over {} games from {} distinct openings ({} distinct games{})",
        pairs.len(),
        openings_used,
        played_distinct,
        if repeats > 0 {
            format!(", {repeats} repeated")
        } else {
            String::new()
        },
    );

    let mut record = match &save {
        Some(path) => {
            let mut file =
                std::fs::File::create(path).map_err(|e| format!("cannot create {path:?}: {e}"))?;
            writeln!(file, "{}", angora::replay::HEADER)
                .map_err(|e| format!("cannot write {path:?}: {e}"))?;
            writeln!(file, "{}{variant}", angora::replay::VARIANT_PREFIX)
                .map_err(|e| format!("cannot write {path:?}: {e}"))?;
            Some(file)
        }
        None => None,
    };
    let started = Instant::now();
    let (mut wins, mut draws, mut losses) = (0usize, 0usize, 0usize);
    let play = |n: usize| -> Result<angora::matches::GameRecord, String> {
        let (fen, engine_is_white) = pairs[n];
        let engine = match engine_tuning {
            "aggressive" => angora::matches::Player::EngineTuned {
                limits,
                tuning: search::SearchTuning::aggressive(),
            },
            _ => angora::matches::Player::Engine(limits),
        };
        let other = match &engine_command {
            Some(command) => angora::matches::Player::Uci {
                engine: angora::uci::ForeignEngine::spawn_with_options(command, &engine_options)?,
                limits: foreign_limits,
            },
            None => match opponent {
                "self" => angora::matches::Player::Engine(limits),
                "reference" => angora::matches::Player::Reference(ref_depth),
                "baseline" => angora::matches::Player::EngineRules {
                    limits,
                    rules: Box::new(angora::predator::PredatorRules::baseline()),
                },
                _ => angora::matches::Player::Random(seed),
            },
        };
        let (white, black) = if engine_is_white {
            (engine, other)
        } else {
            (other, engine)
        };
        angora::matches::play_game_record(
            rules.as_ref(),
            fen,
            white,
            black,
            angora::matches::MAX_PLIES,
        )
    };
    let games = angora::matches::play_games_parallel(pairs.len(), threads, play);
    for (n, game) in games.into_iter().enumerate() {
        let (fen, engine_is_white) = pairs[n];
        let game = game?;
        let outcome = game.outcome;
        let plies = game.plies;
        let engine_side = if engine_is_white {
            Side::White
        } else {
            Side::Black
        };
        let result = match outcome {
            Some(Outcome::Win { winner, .. }) if winner == engine_side => {
                wins += 1;
                "win"
            }
            Some(Outcome::Win { .. }) => {
                losses += 1;
                "loss"
            }
            _ => {
                draws += 1;
                "draw"
            }
        };
        println!(
            "game {:>2}: opening {} engine as {}: {result} in {plies} plies ({})",
            n + 1,
            n / 2 % fens.len() + 1,
            if engine_is_white { "white" } else { "black" },
            match outcome {
                Some(o) => format!("{o:?}"),
                None => "capped".to_string(),
            }
        );
        if let Some(file) = record.as_mut() {
            angora::replay::write_game(file, fen, engine_is_white, result, &game.moves)?;
        }
    }

    let stats = angora::matches::MatchStats::new(wins, draws, losses);
    print_match_stats(&stats);
    println!("elapsed {:.2}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn print_match_stats(stats: &angora::matches::MatchStats) {
    let (elo_low, elo_high) = stats.elo_interval_95();
    println!(
        "games {}: {} wins {} draws {} losses, score {:.1}% ({:.2}), elo {:+.0} (95% {:.0}..{:.0})",
        stats.games,
        stats.wins,
        stats.draws,
        stats.losses,
        stats.score() * 100.0,
        stats.score(),
        stats.elo(),
        elo_low,
        elo_high
    );
}

fn cmd_stats(args: &[String]) -> Result<(), String> {
    if args.len() != 3 {
        return Err("stats needs WINS DRAWS LOSSES".into());
    }
    let wins = args[0]
        .parse()
        .map_err(|_| "stats needs WINS as a non-negative integer")?;
    let draws = args[1]
        .parse()
        .map_err(|_| "stats needs DRAWS as a non-negative integer")?;
    let losses = args[2]
        .parse()
        .map_err(|_| "stats needs LOSSES as a non-negative integer")?;
    print_match_stats(&angora::matches::MatchStats::new(wins, draws, losses));
    Ok(())
}
