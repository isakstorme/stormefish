//! The Stormefish engine: speaks UCI on standard input and output, or runs the
//! benchmark with `stormefish bench [depth]`.

use stormefish::{bench, uci};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_none_or(|arg| arg != "bench") {
        return uci::run();
    }
    let depth = args.get(1).map_or(Ok(bench::DEFAULT_DEPTH), |arg| arg.parse());
    match depth {
        Ok(depth @ 1..=100) if args.len() <= 2 => bench::run(depth),
        _ => {
            eprintln!("usage: stormefish bench [depth from 1 to 100]");
            std::process::exit(2);
        }
    }
}
