mod engine;
mod types;

use std::env;
use std::fs::File;
use std::io;
use std::process;

use engine::Engine;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        eprintln!("Usage: {} <transactions.csv>", args[0]);
        process::exit(1);
    }

    let file = match File::open(&args[1]) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Error opening {}: {}", args[1], e);
            process::exit(1);
        }
    };

    let mut engine = Engine::new();

    if let Err(e) = engine.process(file) {
        eprintln!("Error processing transactions: {}", e);
        process::exit(1);
    }

    if let Err(e) = engine.output(io::stdout().lock()) {
        eprintln!("Error writing output: {}", e);
        process::exit(1);
    }
}
