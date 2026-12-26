//! Shared JSONL trace validation and comparison for the Rust port.
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub struct TraceError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for TraceError {}

/// Check the JSONL envelope used by the C# engine and package model traces.
///
/// This does not claim engine compatibility: comparing the actual Rust engine's
/// emitted lines to these reference lines is the next milestone.
pub fn validate_trace(trace: &str) -> Result<usize, TraceError> {
    if trace.is_empty() {
        return Err(error(1, "empty trace"));
    }
    if !trace.ends_with('\n') {
        return Err(error(trace.lines().count(), "missing final LF"));
    }

    let mut count = 0;
    for (index, line) in trace.split_terminator('\n').enumerate() {
        let line_number = index + 1;
        if line.contains('\r') {
            return Err(error(line_number, "CR is not allowed; expected LF"));
        }
        let event: serde_json::Value =
            serde_json::from_str(line).map_err(|source| error(line_number, source.to_string()))?;
        if !event
            .get("e")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|name| !name.is_empty())
        {
            return Err(error(line_number, "expected a non-empty event name (e)"));
        }
        count += 1;
    }
    Ok(count)
}

/// Compare canonical JSONL traces line by line, including key order and spacing.
/// Reports the first different, missing, or additional line (one-based).
pub fn compare_traces(expected: &str, actual: &str) -> Result<(), TraceError> {
    validate_trace(expected)
        .map_err(|source| error(source.line, format!("reference: {}", source.message)))?;
    validate_trace(actual)
        .map_err(|source| error(source.line, format!("actual: {}", source.message)))?;
    let mut left = expected.split_terminator('\n');
    let mut right = actual.split_terminator('\n');
    let mut line = 1;
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ok(()),
            (Some(expected), Some(actual)) if expected == actual => {}
            (Some(_), None) => return Err(error(line, "actual trace is missing an event")),
            (None, Some(_)) => return Err(error(line, "actual trace has an extra event")),
            (Some(_), Some(_)) => return Err(error(line, "event differs from reference")),
        }
        line += 1;
    }
}

fn error(line: usize, message: impl Into<String>) -> TraceError {
    TraceError {
        line,
        message: message.into(),
    }
}
