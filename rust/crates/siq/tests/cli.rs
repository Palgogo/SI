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
