# Transaction Engine

A streaming payments engine that processes deposits, withdrawals, disputes, resolves, and chargebacks from any CSV source — files, pipes, or streams.

## Usage

```
cargo run -- transactions.csv > accounts.csv
```

## Design

**Streaming.** Input is read row-by-row via `csv::Reader` over generic `io::Read`. No upfront loading. Works with files, stdin, and pipes.

**Per-client state.** A single `HashMap<u16, Account>` holds all state. Each `Account` contains running balances and an embedded `HashMap<u32, DepositRecord>` for that client's deposit history. Deposit ownership is enforced by structure — cross-client access is impossible without runtime checks.

**Fixed-point arithmetic.** All amounts use `rust_decimal::Decimal` (128-bit, exact decimal math). No floats.

**Derived total.** `total` is computed as `available + held` on output, never stored. This eliminates invariant drift.

## Transaction Rules

| Type | Effect |
|------|--------|
| Deposit | Increase available. Store for dispute lookup. |
| Withdrawal | Decrease available if sufficient funds. |
| Dispute | Move amount from available to held. Mark disputed. |
| Resolve | Move amount from held to available. Clear dispute. |
| Chargeback | Remove amount from held. Lock account permanently. |

Locked accounts reject all further operations. Invalid references (nonexistent tx, undisputed resolve/chargeback, duplicate tx IDs) are silently ignored.

## Error Handling

- Malformed CSV rows are skipped with a warning to stderr
- No panics on user input paths
- All invalid operations are silent no-ops per spec

## Assumptions

- Only deposits are stored for dispute lookup. Withdrawals cannot be meaningfully disputed — the dispute mechanic (move from available to held) does not apply to already-withdrawn funds.
- Disputes can make `available` go negative. If a client deposits 100, withdraws 50, then the deposit is disputed, available becomes -50. This is correct — the client spent funds now under dispute.
- Duplicate transaction IDs are ignored (first deposit wins).
- Negative and zero amounts are rejected.
- A resolved transaction can be re-disputed.
- Transaction IDs are globally unique as stated in the spec. The per-client storage model relies on this guarantee.

## Scaling

Deposit history is stored in memory (~49 bytes per deposit with HashMap overhead). Memory grows linearly with deposits.

| Records | Memory |
|----------|--------|
| 1M | ~50 MB |
| 100M | ~5 GB |
| 706M+ | ~34 GB |

Tested with a streaming generator piping 706M+ transactions via `/dev/stdin` (non-seekable) on Apple M3 Max (64GB). The engine processes approximately 11M deposit records per GB of RAM at ~290K records/sec.

The ceiling is your RAM. Deposit records must be retained because a dispute or chargeback can reference any past transaction at any time — there is no expiration window. On the test machine (M3 Max, 64GB), the engine handled 706M+ records before being stopped. To cover the full `u32` range (~4.3B possible transactions) in memory would require ~200GB of RAM — impractical for a single machine. At that scale, deposit history would need to move to persistent storage: shard by `client_id` across machines, or spill deposit history to persistent storage (e.g., RocksDB, Redis). The `client_id` is `u16` (65K max), which makes it a natural sharding key with no cross-client coordination. Building these storage systems is beyond the focus of this engine — but the per-client data model was chosen specifically so that any of them can be plugged in without changing the core logic.

**Potential two-pass optimization.** If disputes are known to be sparse relative to total transactions (as is typical in real payment systems), a two-pass approach could dramatically reduce memory usage. Pass 1 scans the file and collects the set of transaction IDs referenced by disputes, resolves, and chargebacks. Pass 2 processes all transactions normally but only retains deposit records for those flagged IDs — all other deposits simply update the running balance and are discarded. Account balances themselves are trivial (65K clients max), so memory becomes proportional to the number of disputed deposits rather than total deposits. However, the spec does not guarantee dispute sparsity, so the engine conservatively retains all deposits.

The engine takes `io::Read`, so it works identically with files, pipes, and network streams.

## Testing

23 unit tests covering:
- Basic deposit/withdrawal arithmetic
- Full dispute lifecycle (dispute, resolve, chargeback)
- Invalid operations (nonexistent tx, undisputed resolve, double dispute, locked account)
- Edge cases (negative amounts, zero amounts, empty input, duplicate tx IDs, precision, large values)
- State transitions (chargeback after resolve, re-dispute after resolve, negative available)
- Robustness (mixed valid/invalid rows, malformed input)

18 CSV fixture files in `tests/data/` with input/output pairs.

```
cargo test
```

## Stress Testing

A streaming transaction generator is included for load testing:

```
cargo run --release --bin generate -- 1000000 --with-disputes | cargo run --release -- /dev/stdin
```

This validates streaming behavior with non-seekable input. See `src/bin/generate.rs`.

## Acknowledgments

Authored by Sergey Zabelin with assistance from Claude Code (Anthropic). Design review validated via ChatGPT (OpenAI) and Grok (xAI) through a [multi-model consensus workflow](https://github.com/szabelin/llm-consensus-rs).
