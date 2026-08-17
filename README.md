# EmberKV

EmberKV is a small, crash-safe embedded key-value store written in Rust. It is
designed to make storage-engine fundamentals easy to inspect: every mutation is
a checksummed record in an append-only log, while reads use a rebuilt in-memory
index.

## What it demonstrates

- Durable writes with an append-only write-ahead log
- CRC32 corruption detection and bounded record decoding
- Startup recovery that safely truncates incomplete trailing writes
- Fast reads through an in-memory hash index
- Cross-platform, crash-recoverable log compaction
- Integration tests for persistence, recovery, corruption, and compaction

## Quick start

Requires stable Rust.

```bash
cargo build --release

cargo run -- data.ekv set user:1 Tushar
cargo run -- data.ekv get user:1
cargo run -- data.ekv delete user:1
cargo run -- data.ekv stats
cargo run -- data.ekv compact
```

The CLI prints `(nil)` for a missing key and `1` or `0` when a delete does or
does not remove an existing key.

## Storage format

Each record uses a fixed 17-byte header followed by key and value bytes:

| Field | Bytes | Description |
| --- | ---: | --- |
| Magic | 4 | `EKV1` format marker |
| Checksum | 4 | CRC32 over the operation, lengths, key, and value |
| Operation | 1 | `SET` or `DELETE` |
| Key length | 4 | Little-endian unsigned integer |
| Value length | 4 | Little-endian unsigned integer |

On startup, EmberKV scans the log and rebuilds the latest location for each
key. A partial final record is treated as an interrupted write and truncated.
A complete record with an invalid checksum is reported as corruption instead of
silently returning damaged data.

Compaction writes the current live set to a temporary log, flushes it, and uses
a backup-and-rename protocol. If the process stops during the swap, the next
`Store::open` restores a valid log.

## Benchmark

Run the included benchmark in release mode:

```bash
cargo run --release --bin emberkv-bench -- --records 10000
```

It reports durable writes per second, indexed reads per second, recovery time,
and log size. Write throughput includes an `fsync`-equivalent `sync_data` call
for every mutation; the benchmark does not hide durability costs.

One local run with 10,000 records on an Intel Core i7-10610U produced:

| Measurement | Result |
| --- | ---: |
| Durable writes | 830 operations/second |
| Indexed reads | 83,187 operations/second |
| Startup recovery | 406 milliseconds |
| Log size | 1.03 MiB |

Results vary with hardware and filesystem caching; use the included command to
reproduce them on your own machine.

## Development

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```

CI runs the same checks on Linux, Windows, and macOS.

## Current scope

EmberKV intentionally supports one process and one writer. Transactions,
networking, and concurrent access are outside its scope; shared in-process use
can wrap `Store` in a lock.

## License

[MIT](LICENSE)
