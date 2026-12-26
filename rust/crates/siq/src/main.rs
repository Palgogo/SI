use std::{env, fs::File, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (path, validate) = match args.as_slice() {
        [path] => (path, false),
        [flag, path] if flag == "--validate" => (path, true),
        _ => {
            eprintln!("Usage: siq-model [--validate] <pack.siq>");
            return ExitCode::FAILURE;
        }
    };
    let path = Path::new(path);
    let result = File::open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))
        .and_then(siq::load);
    match result {
        Ok(package) => {
            let missing = package.missing_media();
            for file in &missing {
                eprintln!("Missing referenced media: {file}");
            }
            if validate && !missing.is_empty() {
                eprintln!(
                    "SIQ validation failed: {} missing internal media references",
                    missing.len()
                );
                return ExitCode::FAILURE;
            }
            print!("{}", package.model_trace());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("SIQ load failed: {error}");
            ExitCode::FAILURE
        }
    }
}
