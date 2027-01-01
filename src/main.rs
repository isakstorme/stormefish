//! The Stormefish engine. Without arguments it speaks UCI on standard input and
//! output; `bench` and `perft` are tools for developing it.

use stormefish::position::Position;
use stormefish::{bench, perft, uci};

const USAGE: &str = "usage: stormefish                      play over UCI
       stormefish bench [depth]        nodes and speed on fixed positions
       stormefish bench-layers [pairs] what small layers in the network would cost
       stormefish perft <depth> [fen]  count positions, to test move generation";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["bench"] => run_bench(None),
        ["bench", depth] => run_bench(Some(depth)),
        ["bench-layers"] => run_bench_layers("15"),
        ["bench-layers", pairs] => run_bench_layers(pairs),
        ["perft", depth, ref fen @ ..] => run_perft(depth, &fen.join(" ")),
        ["bench" | "perft", ..] => Err(USAGE.to_string()),
        _ => {
            uci::run();
            Ok(())
        }
    };
    if let Err(message) = result {
        eprintln!("{message}");
        std::process::exit(2);
    }
}

fn parse_depth(text: &str) -> Result<u32, String> {
    text.parse().ok().filter(|depth| (1..=100).contains(depth)).ok_or(USAGE.to_string())
}

fn run_bench(depth: Option<&str>) -> Result<(), String> {
    bench::run(depth.map_or(Ok(bench::DEFAULT_DEPTH), |text| parse_depth(text).map(|d| d as i32))?);
    Ok(())
}

fn run_bench_layers(pairs: &str) -> Result<(), String> {
    bench::compare_layers(pairs.parse().ok().filter(|&pairs| pairs > 0).ok_or(USAGE)?);
    Ok(())
}

fn run_perft(depth: &str, fen: &str) -> Result<(), String> {
    let depth = parse_depth(depth)?;
    let position = if fen.is_empty() {
        Position::default()
    } else {
        fen.parse().map_err(|e| format!("invalid position: {e}"))?
    };
    perft::run(&position, depth);
    Ok(())
}
