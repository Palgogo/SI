use si_trace::compare_traces;
use std::{fs, path::PathBuf, process::Command};

#[test]
fn cli_emits_csharp_compatible_model_and_fails_for_unreadable_input() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let result = Command::new(env!("CARGO_BIN_EXE_siq-model"))
        .arg(root.join("test/Common/SIPackages.Tests/test.siq"))
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let expected =
        fs::read_to_string(root.join("test/Common/SIEngine.Trace.Tests/Golden/test.model.jsonl"))
            .unwrap();
    compare_traces(&expected, &String::from_utf8(result.stdout).unwrap()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_siq-model"))
        .arg(root.join("rust/Cargo.toml"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("SIQ load failed"));
}

#[test]
fn validate_fails_on_missing_references_while_inspection_still_reports_metadata() {
    use std::{
        io::Write,
        time::{SystemTime, UNIX_EPOCH},
    };
    use zip::{ZipWriter, write::SimpleFileOptions};
    let filename = format!(
        "siq-cli-missing-{}-{}.siq",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(filename);
    let file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    let mut zip = ZipWriter::new(file);
    let xml = include_str!("../../../fixtures/minimal-text/content.xml")
        .replace("<item>", r#"<item type="video" isRef="True">"#)
        .replace("Сколько будет 2 &amp; 2, если их сложить?", "missing.mp4");
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.finish().unwrap();
    let inspect = Command::new(env!("CARGO_BIN_EXE_siq-model"))
        .arg(&path)
        .output()
        .unwrap();
    let validate = Command::new(env!("CARGO_BIN_EXE_siq-model"))
        .arg("--validate")
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(&path).unwrap();
    assert!(inspect.status.success());
    assert!(!inspect.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&inspect.stderr)
            .contains("Missing referenced media: Video/missing.mp4")
    );
    assert!(!validate.status.success());
    assert!(validate.stdout.is_empty());
    assert!(String::from_utf8_lossy(&validate.stderr).contains("SIQ validation failed: 1 missing"));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let valid = Command::new(env!("CARGO_BIN_EXE_siq-model"))
        .arg("--validate")
        .arg(root.join("test/Common/SIPackages.Tests/test.siq"))
        .output()
        .unwrap();
    assert!(valid.status.success());
    assert!(valid.stderr.is_empty());
    assert!(!valid.stdout.is_empty());
}
