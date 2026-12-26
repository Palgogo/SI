use si_trace::{compare_traces, validate_trace};
use std::{fs, path::PathBuf};

const FIRST: &str =
    "{\"e\":\"driver.start\",\"pack\":\"synthetic-example.siq\",\"rules\":\"Classic\"}\n";
const LAST: &str = "{\"e\":\"driver.end\",\"steps\":1,\"stage\":\"None\"}\n";

#[test]
fn accepts_utf8_events_with_lf() {
    let trace = format!("{FIRST}{{\"e\":\"OnPackage\",\"name\":\"Тест\"}}\n{LAST}");
    assert_eq!(validate_trace(&trace), Ok(3));
}

#[test]
fn rejects_empty_or_unterminated_trace() {
    assert_eq!(validate_trace("").unwrap_err().line, 1);
    assert_eq!(validate_trace(FIRST.trim_end()).unwrap_err().line, 1);
}

#[test]
fn rejects_crlf_blank_invalid_and_missing_event_lines() {
    for invalid in [
        "{\"e\":\"OnPackage\"}\r\n",
        "\n",
        "not json\n",
        "[]\n",
        "{\"name\":\"test\"}\n",
        "{\"e\":123}\n",
        "{\"e\":\"\"}\n",
    ] {
        let trace = format!("{FIRST}{invalid}");
        assert_eq!(validate_trace(&trace).unwrap_err().line, 2, "{invalid:?}");
    }
}

#[test]
fn compares_exact_trace_and_reports_first_different_line() {
    let expected = format!("{FIRST}{LAST}");
    assert_eq!(compare_traces(&expected, &expected), Ok(()));
    let actual = expected.replace("\"steps\":1", "\"steps\":2");
    assert_eq!(compare_traces(&expected, &actual).unwrap_err().line, 2);
    // The existing contract is canonical JSONL, not just semantic JSON.
    let actual = expected.replace("\"steps\":1", "\"steps\": 1");
    assert_eq!(compare_traces(&expected, &actual).unwrap_err().line, 2);
}

#[test]
fn detects_missing_extra_or_invalid_events() {
    let expected = format!("{FIRST}{LAST}");
    assert_eq!(compare_traces(&expected, FIRST).unwrap_err().line, 2);
    assert_eq!(compare_traces(FIRST, &expected).unwrap_err().line, 2);
    assert!(compare_traces(FIRST, "invalid\n").is_err());
}

#[test]
fn consumes_existing_csharp_golden_corpus_without_copying_it() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/Common/SIEngine.Trace.Tests/Golden");
    let mut files = 0;
    for file in fs::read_dir(&dir).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
            continue;
        }
        let trace = fs::read_to_string(&path).unwrap();
        validate_trace(&trace).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        files += 1;
    }
    assert!(files > 0, "reference corpus unexpectedly empty");
    assert!(dir.join("synthetic-features.Classic.jsonl").is_file());
    assert!(dir.join("synthetic-features.model.jsonl").is_file());
    eprintln!("Validated {files} existing golden traces");
}
