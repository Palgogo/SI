use std::{env, fs::File, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [arg] = args.as_slice() else {
        eprintln!("Usage: si-engine <pack.siq>");
        return ExitCode::FAILURE;
    };
    let path = Path::new(arg);
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        eprintln!("Invalid pack filename");
        return ExitCode::FAILURE;
    };
    let result = File::open(path)
        .map_err(|e| e.to_string())
        .and_then(siq::load_for_legacy_host)
        .and_then(|package| si_engine::classic_trace(package, name));
    match result {
        Ok(trace) => {
            print!("{trace}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Game failed: {error}");
            ExitCode::FAILURE
        }
    }
}
