use si_trace::{compare_traces, validate_trace};
use std::{env, fs, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[std::ffi::OsString]) -> Result<String, String> {
    match args {
        [command, path] if command == "validate" => {
            let trace = read(Path::new(path))?;
            let count = validate_trace(&trace).map_err(|e| e.to_string())?;
            Ok(format!("Valid trace: {count} events"))
        }
        [command, expected, actual] if command == "compare" => {
            compare_traces(&read(Path::new(expected))?, &read(Path::new(actual))?)
                .map_err(|e| e.to_string())?;
            Ok("Traces match".into())
        }
        _ => Err(
            "Usage: si-trace validate <trace.jsonl> | compare <expected.jsonl> <actual.jsonl>"
                .into(),
        ),
    }
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
