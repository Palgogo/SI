use std::{path::PathBuf, process::Command};

fn reference(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/Common/SIEngine.Trace.Tests/Golden")
        .join(name)
}

#[test]
fn cli_validates_and_compares_reference() {
    let trace = reference("synthetic-features.Classic.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_si-trace"))
        .arg("validate")
        .arg(&trace)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Valid trace:"));
    let output = Command::new(env!("CARGO_BIN_EXE_si-trace"))
        .arg("compare")
        .arg(&trace)
        .arg(&trace)
        .output()
        .unwrap();
    assert!(output.status.success());
}

#[test]
fn cli_reports_different_reference_traces() {
    let output = Command::new(env!("CARGO_BIN_EXE_si-trace"))
        .arg("compare")
        .arg(reference("synthetic-features.Classic.jsonl"))
        .arg(reference("synthetic-features.Quiz.jsonl"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("line 1:"));
}
