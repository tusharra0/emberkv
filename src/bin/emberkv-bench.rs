use emberkv::Store;
use std::env;
use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let records = parse_records()?;
    let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let path = env::temp_dir().join(format!("emberkv-bench-{}-{unique}.ekv", std::process::id()));

    let mut store = Store::open(&path)?;
    let write_start = Instant::now();
    for i in 0..records {
        store.set(
            format!("key:{i:08}"),
            format!("value:{i:08}:{}", "x".repeat(64)),
        )?;
    }
    let write_time = write_start.elapsed();
    let log_bytes = store.stats()?.log_bytes;
    drop(store);

    let recovery_start = Instant::now();
    let mut store = Store::open(&path)?;
    let recovery_time = recovery_start.elapsed();

    let read_start = Instant::now();
    for i in 0..records {
        let key = format!("key:{i:08}");
        assert!(store.get(key)?.is_some());
    }
    let read_time = read_start.elapsed();

    println!("EmberKV benchmark ({records} durable records)");
    println!(
        "writes/sec: {:.0}",
        records as f64 / write_time.as_secs_f64()
    );
    println!(
        "reads/sec:  {:.0}",
        records as f64 / read_time.as_secs_f64()
    );
    println!("recovery:   {:.2?}", recovery_time);
    println!("log size:   {:.2} MiB", log_bytes as f64 / 1_048_576.0);

    drop(store);
    fs::remove_file(path)?;
    Ok(())
}

fn parse_records() -> Result<usize, Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    match (args.next().as_deref(), args.next(), args.next()) {
        (None, None, None) => Ok(10_000),
        (Some("--records"), Some(value), None) => Ok(value.parse()?),
        _ => Err("usage: emberkv-bench [--records <count>]".into()),
    }
}
