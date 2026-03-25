/// Transaction stream generator for testing.
///
/// Generates N deposit rows to stdout, simulating a stream.
/// Pipe into the engine: cargo run --bin generate -- 1000000 | cargo run -- /dev/stdin
///
/// Or use a named pipe:
///   mkfifo /tmp/txns.csv
///   cargo run --bin generate -- 1000000 > /tmp/txns.csv &
///   cargo run -- /tmp/txns.csv
///
/// Flags:
///   --with-disputes   adds a dispute every 1000 deposits (for the tx 500 rows back)
///   --clients N       number of clients (default: 3)
use std::env;
use std::io::{self, BufWriter, ErrorKind, Write};


fn main() {
    let args: Vec<String> = env::args().collect();

    let mut num_rows: u64 = 10_000;
    let mut num_clients: u16 = 3;
    let mut with_disputes = false;

    // Simple arg parsing
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--with-disputes" => with_disputes = true,
            "--clients" => {
                i += 1;
                num_clients = args[i].parse().expect("invalid --clients value");
            }
            other => {
                num_rows = other
                    .parse()
                    .expect("Usage: generate [num_rows] [--with-disputes] [--clients N]");
            }
        }
        i += 1;
    }

    // BufWriter batches writes — critical for performance at scale
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());

    writeln!(out, "type,client,tx,amount")
        .or_else(|e| {
            if e.kind() == ErrorKind::BrokenPipe {
                std::process::exit(0)
            } else {
                Err(e)
            }
        })
        .unwrap();

    let progress_file = std::path::Path::new("/tmp/dispute_progress.txt");
    let mut tx_id: u32 = 0;

    for row in 0..num_rows {
        if row % 100_000 == 0 {
            let _ = std::fs::write(progress_file, format!("{}", row));
        }
        let client = (row % num_clients as u64) as u16 + 1;

        // Insert a dispute every 1000 rows for the deposit 500 rows back
        if with_disputes && row > 500 && row % 1000 == 0 {
            let dispute_tx = tx_id.wrapping_sub(500);
            writeln!(out, "dispute,{},{},", client, dispute_tx)
                .or_else(|e| {
                    if e.kind() == ErrorKind::BrokenPipe {
                        std::process::exit(0)
                    } else {
                        Err(e)
                    }
                })
                .unwrap();
            continue;
        }

        // Deterministic but varied amount (4 decimal places)
        let whole = (tx_id as u64 * 7 + 3) % 10_000;
        let frac = (tx_id as u64 * 13 + 7) % 10_000;
        writeln!(out, "deposit,{},{},{}.{:04}", client, tx_id, whole, frac)
            .or_else(|e| {
                if e.kind() == ErrorKind::BrokenPipe {
                    std::process::exit(0)
                } else {
                    Err(e)
                }
            })
            .unwrap();

        tx_id = tx_id.wrapping_add(1);
    }
}
