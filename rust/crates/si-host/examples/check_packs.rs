//! Load every pack given on the command line the way the host does and print
//! whether it opens and how long loading took.
use si_host::Host;
use std::{fs::File, time::Instant};

fn main() {
    let mut failed = 0;
    for path in std::env::args().skip(1) {
        let start = Instant::now();
        let result = (|| {
            let mut file = File::open(&path).map_err(|e| e.to_string())?;
            let package = siq::load_for_legacy_host(&mut file)?;
            let assets = siq::read_image_assets(file, &package)?;
            let images = assets.len();
            Host::with_image_assets(package, vec!["A".into(), "B".into()], assets).map(|_| images)
        })();
        let ms = start.elapsed().as_millis();
        match result {
            Ok(images) => println!("OK   {ms:>6} ms {images:>4} images  {path}"),
            Err(error) => {
                failed += 1;
                println!("FAIL {ms:>6} ms  {path}: {error}")
            }
        }
    }
    std::process::exit(if failed > 0 { 1 } else { 0 });
}
