//! Optional local corpus check: open the original package exactly as the host
//! does, including referenced image decoding. No GUI or media playback.
//! By default reports only ordinals and fixed stage labels, not private names.
use si_host::Host;
use std::{ffi::OsString, fs::File, path::Path, time::Instant};

fn open_host(path: &Path) -> Result<usize, (&'static str, String)> {
    let mut file = File::open(path).map_err(|e| ("open", e.to_string()))?;
    let package = siq::load_for_legacy_host(&mut file).map_err(|e| ("parser", e))?;
    let assets = siq::read_image_assets(file, &package).map_err(|e| ("image-read", e))?;
    let images = assets.len();
    Host::with_image_assets(package, vec!["QA1".into(), "QA2".into()], assets)
        .map_err(|e| ("host", e))
        .map(|_| images)
}

fn trace(path: &Path) -> Result<(), (&'static str, String)> {
    let file = File::open(path).map_err(|e| ("open", e.to_string()))?;
    let package = siq::load_for_legacy_host(file).map_err(|e| ("parser", e))?;
    // The full trace can contain answers. Drop it without writing or printing.
    si_engine::classic_trace(package, "private-corpus")
        .map(|_| ())
        .map_err(|e| ("engine", e))
}

fn failure(ordinal: usize, stage: &str, ms: u128, detail: &str, path: &Path, verbose: bool) {
    println!("FAIL pack={ordinal} stage={stage} ms={ms}");
    if verbose {
        eprintln!("{}: {detail}", path.display());
    }
}

fn main() {
    let mut with_trace = false;
    let mut verbose = false;
    let mut positional = false;
    let mut paths: Vec<OsString> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        if positional {
            paths.push(arg);
        } else if arg == "--" {
            positional = true;
        } else if arg == "--private" {
            verbose = false;
        } else if arg == "--verbose" {
            verbose = true;
        } else if arg == "--trace" {
            with_trace = true;
        } else if arg == "--help" || arg == "-h" {
            println!("check_packs [--private | --verbose] [--trace] [--] PACK...");
            return;
        } else {
            paths.push(arg);
        }
    }
    if paths.is_empty() {
        eprintln!("provide at least one local SIQ path");
        std::process::exit(2);
    }
    let mut failed = false;
    for (index, arg) in paths.iter().enumerate() {
        let path = Path::new(arg);
        let ordinal = index + 1;
        let start = Instant::now();
        match open_host(path) {
            Ok(images) => println!(
                "OK pack={ordinal} stage=host ms={} image_entries={images}",
                start.elapsed().as_millis()
            ),
            Err((stage, error)) => {
                failed = true;
                failure(
                    ordinal,
                    stage,
                    start.elapsed().as_millis(),
                    &error,
                    path,
                    verbose,
                );
            }
        }
        if with_trace {
            let start = Instant::now();
            match trace(path) {
                Ok(()) => println!(
                    "OK pack={ordinal} stage=engine ms={}",
                    start.elapsed().as_millis()
                ),
                Err((stage, error)) => {
                    failed = true;
                    failure(
                        ordinal,
                        stage,
                        start.elapsed().as_millis(),
                        &error,
                        path,
                        verbose,
                    );
                }
            }
        }
    }
    std::process::exit(if failed { 1 } else { 0 });
}
