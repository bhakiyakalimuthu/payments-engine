use std::{env, fs::File, io, path::PathBuf, process::ExitCode};

use payments_engine::{input::process_csv, output::write_accounts};

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .ok_or("Usage: payments-engine <transactions.csv>")?;

    if args.next().is_some() {
        return Err("Usage: payments-engine <transactions.csv>".to_owned());
    }

    let file =
        File::open(&path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;

    let (engine, rejected) =
        process_csv(file).map_err(|error| format!("Cannot process input: {error:?}"))?;
    let stdout = io::stdout();

    write_accounts(&engine, stdout.lock())
        .map_err(|error| format!("Cannot write output: {error:?}"))?;
    if rejected > 0 {
        eprintln!("Rejected transactions: {rejected}");
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
