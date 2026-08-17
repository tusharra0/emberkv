use emberkv::Store;
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        return Err(usage().into());
    }

    let mut store = Store::open(&args[0])?;
    match args[1].as_str() {
        "set" if args.len() == 4 => {
            store.set(args[2].as_bytes(), args[3].as_bytes())?;
            println!("ok");
        }
        "get" if args.len() == 3 => match store.get(args[2].as_bytes())? {
            Some(value) => println!("{}", String::from_utf8_lossy(&value)),
            None => println!("(nil)"),
        },
        "delete" if args.len() == 3 => {
            println!(
                "{}",
                if store.delete(args[2].as_bytes())? {
                    1
                } else {
                    0
                }
            );
        }
        "compact" if args.len() == 2 => {
            let before = store.stats()?.log_bytes;
            store.compact()?;
            let after = store.stats()?.log_bytes;
            println!("compacted {before} bytes to {after} bytes");
        }
        "stats" if args.len() == 2 => {
            let stats = store.stats()?;
            println!("live keys: {}", stats.live_keys);
            println!("log bytes: {}", stats.log_bytes);
        }
        _ => return Err(usage().into()),
    }
    Ok(())
}

fn usage() -> &'static str {
    "usage:\n  emberkv <database> set <key> <value>\n  emberkv <database> get <key>\n  emberkv <database> delete <key>\n  emberkv <database> compact\n  emberkv <database> stats"
}
