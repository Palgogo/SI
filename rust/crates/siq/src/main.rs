use std::{env, fs::File, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("Usage: siq-model <pack.siq>");
        return ExitCode::FAILURE;
    };
    let result = File::open(path)
        .map_err(|e| e.to_string())
        .and_then(siq::load);
    match result {
        Ok(package) => {
            for file in package.missing_media() {
                eprintln!("Missing referenced media: {file}");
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
