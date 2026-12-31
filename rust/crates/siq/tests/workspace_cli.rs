#![cfg(feature = "pack-cli")]
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}
fn okay(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["ok"], true);
    v
}
fn fail(out: &Output, code: &str) -> Value {
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let v: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], code, "{v}");
    v
}
struct Request {
    first: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}
struct Mock {
    url: String,
    thread: thread::JoinHandle<Request>,
}
fn mock(status: u16, body: Value, extra: &str) -> Mock {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let body = body.to_string();
    let extra = extra.to_owned();
    let thread = thread::spawn(move || {
        let start = Instant::now();
        let mut stream = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        start.elapsed() < Duration::from_secs(8),
                        "client did not connect"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("mock: {e}"),
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut r = Request {
            first: String::new(),
            headers: vec![],
            body: vec![],
        };
        {
            let mut reader = BufReader::new(&stream);
            reader.read_line(&mut r.first).unwrap();
            r.first = r.first.trim_end().to_owned();
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                let name = name.to_ascii_lowercase();
                let value = value.trim().to_owned();
                if name == "content-length" {
                    length = value.parse().unwrap();
                }
                r.headers.push((name, value));
            }
            r.body.resize(length, 0);
            reader.read_exact(&mut r.body).unwrap();
        }
        write!(stream,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",body.len()).unwrap();
        r
    });
    Mock { url, thread }
}
fn verify(m: Mock, path: &str, method: &str) -> Request {
    let r = m.thread.join().unwrap();
    assert_eq!(r.first, format!("{method} {path} HTTP/1.1"));
    assert_eq!(
        r.headers
            .iter()
            .filter(|(k, _)| k == "x-quiz-workspace")
            .count(),
        1
    );
    assert!(r.headers.contains(&("x-quiz-workspace".into(), "1".into())));
    assert!(
        r.headers
            .contains(&("accept".into(), "application/json".into()))
    );
    r
}
fn detail(rev: u64) -> Value {
    json!({"id":"draft-1","name":"Test draft","revision":rev,"current":{"rounds":[{"id":"round-1","themes":[{"id":"theme-1","questions":[{"id":"question-α"}]}]}]},"media":[],"merge":null})
}
fn result(rev: u64, dry: bool) -> Value {
    let mut v = detail(rev);
    v["dryRun"] = json!(dry);
    v["changes"] = json!(
        plan()["operations"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, op)| json!({"operationIndex": i, "op":op["op"]}))
            .collect::<Vec<_>>()
    );
    v
}
fn plan() -> Value {
    json!({"schema_version":1,"draft_id":"draft-1","revision":4,"description":"Local rationale", "operations":[
        {"op":"setPack","packId":"pack-1","fields":{"name":"Reviewed", "difficulty":4}},
        {"op":"setRound","roundId":"round-1","fields":{"name":"Round reviewed"}},
        {"op":"setTheme","themeId":"theme-1","fields":{"name":"Theme reviewed"}},
        {"op":"setQuestion","questionId":"question-α","fields":{"comment":"Reviewed"}},
        {"op":"setStep","questionId":"question-α","stepId":"step-β","fields":{"duration":12,"wait":false}},
        {"op":"copyTheme","sourceDraftId":"source-2","sourceRevision":7,"themeId":"theme-é","targetRoundId":"round-1"}
    ]})
}
#[test]
fn discovery_uses_stable_ids_and_context() {
    let context = json!({"session":"editor-1","draftId":"draft-1","roundId":"round-1","themeId":"theme-1","questionId":"question-α"});
    let m = mock(
        200,
        json!({"schema_version":1,"drafts":[{"id":"draft-1","name":"Name","revision":4}],"context":context}),
        "",
    );
    let v = okay(&cli(&["workspace", "--url", &m.url, "list"]));
    assert_eq!(v["drafts"][0]["revision"], 4);
    assert_eq!(v["context"], context);
    assert!(verify(m, "/api/workspace", "GET").body.is_empty());
    let m = mock(200, detail(4), "");
    let v = okay(&cli(&["workspace", "inspect", "draft-1", "--url", &m.url]));
    assert_eq!(
        v["current"]["rounds"][0]["themes"][0]["questions"][0]["id"],
        "question-α"
    );
    verify(m, "/api/workspace/drafts/draft-1", "GET");
    let m = mock(200, Value::Null, "");
    assert!(okay(&cli(&["workspace", "context", "--url", &m.url]))["context"].is_null());
    verify(m, "/api/workspace/context", "GET");
}
#[test]
fn focus_targets_explicit_session_and_contiguous_hierarchy() {
    for deep in [false, true] {
        let context = json!({"session":"editor-1","draftId":"draft-1","roundId":deep.then_some("round-1"),"themeId":deep.then_some("theme-1"),"questionId":deep.then_some("question-α")});
        let m = mock(200, context.clone(), "");
        let mut a = vec![
            "workspace",
            "--url",
            &m.url,
            "focus",
            "--session",
            "editor-1",
            "draft-1",
        ];
        if deep {
            a.extend([
                "--round-id",
                "round-1",
                "--theme-id",
                "theme-1",
                "--question-id",
                "question-α",
            ]);
        }
        assert_eq!(okay(&cli(&a))["context"], context);
        let r = verify(m, "/api/workspace/context", "PUT");
        assert_eq!(serde_json::from_slice::<Value>(&r.body).unwrap(), context);
    }
    let out = cli(&[
        "workspace",
        "focus",
        "--session",
        "editor-1",
        "draft-1",
        "--question-id",
        "q",
    ]);
    assert_eq!(out.status.code(), Some(2));
}
#[test]
fn apply_default_and_explicit_preview_only_execute_commits() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("plan.json");
    std::fs::write(&path, plan().to_string()).unwrap();
    for (flag, dry, rev) in [
        ("", true, 4),
        ("--dry-run", true, 4),
        ("--execute", false, 5),
    ] {
        let m = mock(200, result(rev, dry), "");
        let mut a = vec![
            "workspace",
            "--url",
            &m.url,
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ];
        if !flag.is_empty() {
            a.push(flag);
        }
        let v = okay(&cli(&a));
        assert_eq!(v["dryRun"], dry);
        assert_eq!(v["revision"], rev);
        let r = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
        assert!(
            r.headers
                .contains(&("content-type".into(), "application/json".into()))
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&r.body).unwrap(),
            json!({"revision":4,"operations":plan()["operations"],"dryRun":dry})
        );
    }
}
#[test]
fn conflict_preserves_revision_operation_index_without_retry() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("plan.json");
    std::fs::write(&path, plan().to_string()).unwrap();
    let m = mock(
        409,
        json!({"error":"stale revision","code":"revision_conflict","revision":5}),
        "",
    );
    let v = fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "apply",
            "--plan",
            path.to_str().unwrap(),
            "--execute",
        ]),
        "revision_conflict",
    );
    assert_eq!(v["error"]["http_status"], 409);
    assert_eq!(v["error"]["revision"], 5);
    verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let m = mock(
        409,
        json!({"error":"source changed","code":"stale_source","operationIndex":5}),
        "",
    );
    let v = fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ]),
        "stale_source",
    );
    assert_eq!(v["error"]["operation_index"], 5);
    verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
}
#[test]
fn refuses_invalid_plan_ids_remote_plaintext_before_network() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("plan.json");
    let mut p = plan();
    p["operations"][0]["op"] = json!("deletePack");
    std::fs::write(&path, p.to_string()).unwrap();
    fail(
        &cli(&[
            "workspace",
            "--url",
            "http://127.0.0.1:1",
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ]),
        "invalid_workspace_plan",
    );
    let mut p = plan();
    p["operations"][5]["sourceRevision"] = json!(0);
    std::fs::write(&path, p.to_string()).unwrap();
    fail(
        &cli(&[
            "workspace",
            "--url",
            "http://127.0.0.1:1",
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ]),
        "invalid_workspace_plan",
    );
    fail(
        &cli(&[
            "workspace",
            "--url",
            "http://127.0.0.1:1",
            "inspect",
            "../other",
        ]),
        "invalid_workspace_id",
    );
    for url in [
        "http://example.invalid:4173",
        "http://127.0.0.1:4173/extra",
        "https://user:pass@example.invalid",
        "http://127.0.0.1:4173?x=1",
        "file:///tmp/quiz",
        "http://localhost.example.invalid",
    ] {
        fail(
            &cli(&["workspace", "--allow-remote", "--url", url, "list"]),
            "invalid_workspace_url",
        );
    }
    fail(
        &cli(&["workspace", "--url", "https://example.invalid", "list"]),
        "invalid_workspace_url",
    );
}
#[test]
fn rejects_redirect_even_with_curlrc_and_reports_missing_curl() {
    let tmp = tempdir().unwrap();
    std::fs::write(tmp.path().join(".curlrc"), "location\ninsecure\n").unwrap();
    let m = mock(
        302,
        json!({"error":"redirect"}),
        "Location: http://127.0.0.1:1/private\r\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .args(["workspace", "--url", &m.url, "list", "--json"])
        .env("HOME", tmp.path())
        .env("CURL_HOME", tmp.path())
        .env("http_proxy", "http://127.0.0.1:1")
        .env("no_proxy", "")
        .output()
        .unwrap();
    assert_eq!(fail(&out, "workspace_http")["error"]["http_status"], 302);
    verify(m, "/api/workspace", "GET");
    let out = Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .args(["workspace", "list", "--json"])
        .env("PATH", tmp.path())
        .output()
        .unwrap();
    assert!(
        fail(&out, "workspace_transport")["error"]["message"]
            .as_str()
            .unwrap()
            .contains("install curl")
    );
}
#[test]
fn rejects_wrong_apply_response_and_duplicate_draft_ids() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("plan.json");
    std::fs::write(&path, plan().to_string()).unwrap();
    let m = mock(200, result(5, false), "");
    fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ]),
        "workspace_response",
    );
    verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let m = mock(
        200,
        json!({"schema_version":1,"drafts":[{"id":"draft-1","name":"A","revision":1},{"id":"draft-1","name":"B","revision":2}],"context":null}),
        "",
    );
    fail(
        &cli(&["workspace", "--url", &m.url, "list"]),
        "workspace_response",
    );
    verify(m, "/api/workspace", "GET");
}
#[test]
fn schema_and_help_are_offline_and_machine_readable() {
    let h = okay(&cli(&["workspace", "--url", "invalid", "agent-help"]));
    assert_eq!(h["default_dry_run"], true);
    assert!(h["commands"].as_array().unwrap().contains(&json!("media")));
    assert!(h["commands"].as_array().unwrap().contains(&json!("round")));
    assert_eq!(h["default_url"], "http://127.0.0.1:4173");
    assert!(h["commands"].as_array().unwrap().contains(&json!("focus")));
    let out = cli(&["workspace", "schema"]);
    assert!(out.status.success());
    let s: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(s["properties"]["operations"]["maxItems"], 128);
    let operations = s["properties"]["operations"]["items"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(operations.len(), 17);
    for name in ["createTheme", "createQuestion"] {
        assert!(
            operations
                .iter()
                .any(|op| op["properties"]["op"]["const"] == name)
        );
    }
    assert!(h["commands"].as_array().unwrap().contains(&json!("theme")));
    assert!(h["guide"].as_str().unwrap().contains("--correct-option"));
    assert!(
        operations
            .iter()
            .any(|op| op["properties"]["op"]["const"] == "insertRevealText")
    );
}

#[test]
fn history_and_restore_preview_are_pinned_to_retained_revision() {
    let m = mock(
        200,
        json!({"id":"draft-1","revision":4,"history":[{"revision":3},{"revision":1}]}),
        "",
    );
    let v = okay(&cli(&["workspace", "--url", &m.url, "history", "draft-1"]));
    assert_eq!(v["history"][0]["revision"], 3);
    verify(m, "/api/workspace/drafts/draft-1/history", "GET");
    for (flag, dry, rev) in [
        ("", true, 4),
        ("--dry-run", true, 4),
        ("--execute", false, 5),
    ] {
        let mut response = detail(rev);
        response["dryRun"] = json!(dry);
        response["restoreRevision"] = json!(3);
        let m = mock(200, response, "");
        let mut a = vec![
            "workspace",
            "--url",
            &m.url,
            "restore",
            "draft-1",
            "--revision",
            "4",
            "--restore-revision",
            "3",
        ];
        if !flag.is_empty() {
            a.push(flag);
        }
        let v = okay(&cli(&a));
        assert_eq!(v["revision"], rev);
        assert_eq!(v["restoreRevision"], 3);
        let r = verify(m, "/api/workspace/drafts/draft-1/restore", "POST");
        assert_eq!(
            serde_json::from_slice::<Value>(&r.body).unwrap(),
            json!({"revision":4,"restoreRevision":3,"dryRun":dry})
        );
    }
    let m = mock(
        404,
        json!({"code":"revision_not_found","error":"not retained"}),
        "",
    );
    let v = fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "undo",
            "draft-1",
            "--revision",
            "4",
            "--restore-revision",
            "2",
        ]),
        "revision_not_found",
    );
    assert_eq!(v["error"]["http_status"], 404);
    verify(m, "/api/workspace/drafts/draft-1/restore", "POST");
    fail(
        &cli(&[
            "workspace",
            "--url",
            "http://127.0.0.1:1",
            "restore",
            "draft-1",
            "--revision",
            "4",
            "--restore-revision",
            "4",
        ]),
        "invalid_workspace_plan",
    );
}

#[test]
fn unmigrated_preview_list_is_read_only_and_explicit_context_matches_session() {
    let m = mock(
        200,
        json!({"schema_version":1,"migrated":false,"legacy_revision":0,"drafts":[]}),
        "",
    );
    let v = okay(&cli(&["workspace", "--url", &m.url, "list"]));
    assert_eq!(v["migrated"], false);
    assert_eq!(v["legacy_revision"], 0);
    verify(m, "/api/workspace", "GET");
    let context = json!({"session":"editor-1","draftId":"draft-1","roundId":null,"themeId":null,"questionId":null});
    let m = mock(200, context.clone(), "");
    assert_eq!(
        okay(&cli(&[
            "workspace",
            "--url",
            &m.url,
            "context",
            "--session",
            "editor-1"
        ]))["context"],
        context
    );
    verify(m, "/api/workspace/context?session=editor%2D1", "GET");
    let m = mock(200, context, "");
    fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "context",
            "--session",
            "another",
        ]),
        "workspace_response",
    );
    verify(m, "/api/workspace/context?session=another", "GET");
}

#[test]
fn exact_model_answers_and_new_types_reach_server_dry_run_while_invalid_aliases_fail_locally() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("p.json");
    let mut p = json!({"schema_version":1,"draft_id":"draft-1","revision":4,"operations":[
        {"op":"setPack","packId":"pack","fields":{"difficulty":0}},
        {"op":"setQuestion","questionId":"question-α","fields":{"alternatives":["single\nmultiline"," other "],"wrong":["wrong\nline"],"type":"secretNoQuestion","cat":{"price":{"minimum":0,"maximum":100,"step":100}}}}
    ]});
    std::fs::write(&path, p.to_string()).unwrap();
    let mut res = detail(4);
    res["dryRun"] = json!(true);
    res["changes"] =
        json!([{"operationIndex":0,"op":"setPack"},{"operationIndex":1,"op":"setQuestion"}]);
    let m = mock(200, res, "");
    okay(&cli(&[
        "workspace",
        "--url",
        &m.url,
        "apply",
        "--plan",
        path.to_str().unwrap(),
    ]));
    let req = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["dryRun"], true);
    assert_eq!(body["operations"], p["operations"]);
    p["operations"][1]["fields"]["cat"]["price"]["min"] = json!(5);
    std::fs::write(&path, p.to_string()).unwrap();
    fail(
        &cli(&["workspace", "apply", "--plan", path.to_str().unwrap()]),
        "invalid_workspace_plan",
    );
}

#[test]
fn diff_pins_both_revisions_and_never_issues_write() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    l.set_nonblocking(true).unwrap();
    let th = thread::spawn(move || {
        let start = Instant::now();
        for (path, mut d) in [
            ("/api/workspace/drafts/draft-1", detail(4)),
            ("/api/workspace/drafts/draft-1/revisions/3", detail(3)),
        ] {
            d["current"]["description"] = json!(if d["revision"] == 4 { "New" } else { "Old" });
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(8));
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), format!("GET {path} HTTP/1.1"));
            while line != "\r\n" {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            }
            let body = d.to_string();
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    let diff = okay(&cli(&[
        "workspace",
        "--url",
        &url,
        "diff",
        "draft-1",
        "--revision",
        "4",
        "--from-revision",
        "3",
    ]));
    assert_eq!(diff["changeCount"], 1);
    assert_eq!(
        diff["changes"],
        json!([{"path":"/current/description","kind":"changed"}])
    );
    th.join().unwrap();
    let m = mock(200, detail(5), "");
    let e = fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "diff",
            "draft-1",
            "--revision",
            "4",
            "--from-revision",
            "3",
        ]),
        "revision_conflict",
    );
    assert_eq!(e["error"]["revision"], 5);
    verify(m, "/api/workspace/drafts/draft-1", "GET");
}

#[test]
fn export_never_overwrites_or_publishes_invalid_archive() {
    let tmp = tempdir().unwrap();
    let out = tmp.path().join("new.siq");
    let m = mock(200, json!({"not":"a ZIP"}), "");
    fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "export",
            "draft-1",
            "--revision",
            "4",
            "--output",
            out.to_str().unwrap(),
        ]),
        "invalid_export",
    );
    assert!(!out.exists());
    let req = m.thread.join().unwrap();
    assert_eq!(
        req.first,
        "GET /api/workspace/drafts/draft-1/export?revision=4 HTTP/1.1"
    );
    assert!(
        req.headers
            .contains(&("accept".into(), "application/zip".into()))
    );
    std::fs::write(&out, b"unchanged").unwrap();
    fail(
        &cli(&[
            "workspace",
            "export",
            "draft-1",
            "--revision",
            "4",
            "--output",
            out.to_str().unwrap(),
        ]),
        "output_exists",
    );
    assert_eq!(std::fs::read(&out).unwrap(), b"unchanged");
}

#[test]
fn inspect_retained_revision_is_explicit_and_checks_response() {
    let m = mock(200, detail(3), "");
    assert_eq!(
        okay(&cli(&[
            "workspace",
            "--url",
            &m.url,
            "inspect",
            "draft-1",
            "--revision",
            "3"
        ]))["revision"],
        3
    );
    verify(m, "/api/workspace/drafts/draft-1/revisions/3", "GET");
    let m = mock(200, detail(4), "");
    fail(
        &cli(&[
            "workspace",
            "--url",
            &m.url,
            "inspect",
            "draft-1",
            "--revision",
            "3",
        ]),
        "workspace_response",
    );
    verify(m, "/api/workspace/drafts/draft-1/revisions/3", "GET");
}

fn mock_sequence(
    responses: Vec<(&'static str, Value)>,
) -> (String, thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let th = thread::spawn(move || {
        let start = Instant::now();
        let mut bodies = Vec::new();
        for (expected, body) in responses {
            let mut s = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(8));
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), expected);
            let mut len = 0;
            while line != "\r\n" {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    len = value.trim().parse::<usize>().unwrap();
                }
            }
            if len > 0 {
                let mut raw = vec![0; len];
                reader.read_exact(&mut raw).unwrap();
                bodies.push(serde_json::from_slice(&raw).unwrap());
            }
            let raw = body.to_string();
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",raw.len(),raw).unwrap();
        }
        bodies
    });
    (url, th)
}
fn convenience_fixture() -> (Value, Value, Value) {
    let catalog = json!({"schema_version":1,"migrated":true,"drafts":[{"id":"source","name":"Source","revision":4},{"id":"target","name":"Target","revision":7}],"context":null});
    let source = json!({"id":"source","name":"Source","revision":4,"current":{"id":"source-p","rounds":[{"id":"source-r","name":"Round","themes":[{"id":"source-a","name":"A","questions":[{"id":"source-q-a","price":100}]},{"id":"source-b","name":"B","questions":[{"id":"source-q-b","price":200}]}]}]},"media":[],"merge":null});
    let target = json!({"id":"target","name":"Target","revision":7,"current":{"id":"target-p","rounds":[{"id":"target-r","name":"Target round","themes":[]}]},"media":[],"merge":null});
    (catalog, source, target)
}

#[test]
fn convenience_one_plan_resolves_exact_names_and_keeps_small_output() {
    let (catalog, source, target) = convenience_fixture();
    let mut res = target.clone();
    res["dryRun"] = json!(true);
    res["changes"] = json!([{"operationIndex":0,"op":"copyTheme","sourceDraftId":"source","sourceRevision":4,"sourceId":"source-a","targetId":"copy-a","destinationId":"target-r","ids":[{"kind":"question"}],"media":[]},
    {"operationIndex":1,"op":"copyTheme","sourceDraftId":"source","sourceRevision":4,"sourceId":"source-b","targetId":"copy-b","destinationId":"target-r","ids":[{"kind":"question"}],"media":[]}]);
    let (url, thread) = mock_sequence(vec![
        ("GET /api/workspace HTTP/1.1", catalog),
        ("GET /api/workspace/drafts/source HTTP/1.1", source),
        ("GET /api/workspace/drafts/target HTTP/1.1", target),
        ("POST /api/workspace/drafts/target/apply HTTP/1.1", res),
    ]);
    let v = okay(&cli(&[
        "workspace",
        "--url",
        &url,
        "copy-theme",
        "--from-pack",
        "Source",
        "--from-round",
        "Round",
        "--theme",
        "A",
        "--theme",
        "id:source-b",
        "--to-pack",
        "Target",
        "--to-round",
        "Target round",
    ]));
    assert_eq!(v["operationCount"], 2);
    assert_eq!(v["dryRun"], true);
    assert!(v.get("current").is_none() && v.get("media").is_none());
    let bodies = thread.join().unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["revision"], 7);
    assert_eq!(bodies[0]["dryRun"], true);
    assert_eq!(bodies[0]["operations"], v["plan"]["operations"]);
    assert_eq!(bodies[0]["operations"][1]["sourceRevision"], 4);
    assert_eq!(bodies[0]["operations"][1]["themeId"], "source-b");
}

#[test]
fn convenience_refuses_focus_change_before_submit_and_catalog_revision_race() {
    let (catalog, source, target) = convenience_fixture();
    let context = json!({"session":"editor-1","draftId":"target","roundId":"target-r","themeId":null,"questionId":null});
    let mut moved = context.clone();
    moved["roundId"] = json!(null);
    let (url, thread) = mock_sequence(vec![
        (
            "GET /api/workspace/context?session=editor%2D1 HTTP/1.1",
            context,
        ),
        ("GET /api/workspace HTTP/1.1", catalog.clone()),
        ("GET /api/workspace/drafts/source HTTP/1.1", source.clone()),
        ("GET /api/workspace/drafts/target HTTP/1.1", target),
        (
            "GET /api/workspace/context?session=editor%2D1 HTTP/1.1",
            moved,
        ),
    ]);
    fail(
        &cli(&[
            "workspace",
            "--url",
            &url,
            "copy-theme",
            "--from-pack",
            "Source",
            "--theme",
            "A",
            "--session",
            "editor-1",
            "--execute",
        ]),
        "focus_changed",
    );
    assert!(thread.join().unwrap().is_empty());
    let mut changed = source;
    changed["revision"] = json!(5);
    let (url, thread) = mock_sequence(vec![
        ("GET /api/workspace HTTP/1.1", catalog),
        ("GET /api/workspace/drafts/source HTTP/1.1", changed),
    ]);
    fail(
        &cli(&[
            "workspace",
            "--url",
            &url,
            "copy-theme",
            "--from-pack",
            "Source",
            "--theme",
            "A",
            "--to-pack",
            "Target",
            "--to-round",
            "Target round",
            "--execute",
        ]),
        "revision_conflict",
    );
    assert!(thread.join().unwrap().is_empty());
}

#[test]
fn apply_bounded_stdin_plan_retains_default_dry_run() {
    let m = mock(200, result(4, true), "");
    let mut child = Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .args([
            "workspace",
            "--url",
            &m.url,
            "apply",
            "--plan",
            "-",
            "--json",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(plan().to_string().as_bytes())
        .unwrap();
    okay(&child.wait_with_output().unwrap());
    let req = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["dryRun"], true);
    assert_eq!(body["operations"], plan()["operations"]);
}

#[test]
fn profile_storage_is_explicit_and_never_reuses_remote_permission() {
    let tmp = tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_siq-pack"))
            .args(args)
            .arg("--json")
            .env("SIQ_WORKSPACE_PROFILE_DIR", tmp.path())
            .env_remove("SIQ_WORKSPACE_PROFILE")
            .output()
            .unwrap()
    };
    fail(
        &run(&["workspace", "profile", "show", "--stored"]),
        "invalid_workspace_plan",
    );
    fail(
        &run(&["workspace", "--profile", "../escape", "profile", "set"]),
        "invalid_workspace_plan",
    );
    let stored = okay(&run(&[
        "ws",
        "--profile",
        "remote",
        "--url",
        "https://example.invalid",
        "--allow-remote",
        "p",
        "set",
    ]));
    assert_eq!(stored["context"]["origin"], "https://example.invalid");
    assert!(stored["context"]["pack"].is_null());
    let file = tmp.path().join("remote.json");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("allow_remote"));
    assert_eq!(
        okay(&run(&[
            "ws",
            "--profile",
            "remote",
            "p",
            "show",
            "--stored"
        ]))["context"]["origin"],
        "https://example.invalid"
    );
    fail(
        &run(&["ws", "--profile", "remote", "p", "show"]),
        "invalid_workspace_url",
    );
    std::fs::write(&file, b"{\"malformed\":true}").unwrap();
    fail(
        &run(&["ws", "--profile", "remote", "p", "show", "--stored"]),
        "invalid_profile",
    );
    #[cfg(unix)]
    {
        let outside = tmp.path().join("unrelated");
        std::fs::write(&outside, b"unrelated").unwrap();
        std::os::unix::fs::symlink(&outside, tmp.path().join("link.json")).unwrap();
        fail(
            &run(&["ws", "--profile", "link", "p", "set"]),
            "invalid_profile",
        );
        assert_eq!(std::fs::read(&outside).unwrap(), b"unrelated");
    }
}

#[test]
fn choice_question_edit_sends_ordered_replacement_and_correct_label() {
    for execute in [false, true] {
        let mut res = detail(if execute { 5 } else { 4 });
        res["dryRun"] = json!(!execute);
        res["changes"] = json!([{"operationIndex":0,"op":"setQuestion"}]);
        let m = mock(200, res, "");
        let mut args = vec![
            "ws",
            "--url",
            &m.url,
            "q",
            "edit",
            "draft-1",
            "--revision",
            "4",
            "--question-id",
            "question-α",
            "--option",
            "A=one=two",
            "--option",
            "Б=Второй\nтекст",
            "--option",
            "C=Third",
            "--correct-option",
            "Б",
            "--clear-alternatives",
        ];
        if execute {
            args.push("--execute");
        }
        let v = okay(&cli(&args));
        let req = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["dryRun"], !execute);
        assert_eq!(
            body["operations"],
            json!([{"op":"setQuestion","questionId":"question-α","fields":{"options":[{"label":"A","text":"one=two"},{"label":"Б","text":"Второй\nтекст"},{"label":"C","text":"Third"}],"correctOption":"Б","alternatives":[]}}])
        );
        assert_eq!(v["plan"]["operations"], body["operations"]);
    }
    let mut res = detail(4);
    res["dryRun"] = json!(true);
    res["changes"] = json!([{"operationIndex":0,"op":"setQuestion"}]);
    let m = mock(200, res, "");
    okay(&cli(&[
        "ws",
        "--url",
        &m.url,
        "q",
        "edit",
        "draft-1",
        "--revision",
        "4",
        "--question-id",
        "question-α",
        "--correct-option",
        "C",
    ]));
    let req = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(
        body["operations"][0]["fields"],
        json!({"correctOption":"C"})
    );
}

#[test]
fn choice_edit_bad_inputs_fail_before_connection() {
    for options in [
        vec!["--option", "A=One", "--option", "B=Two"],
        vec!["--option", "A=One", "--correct-option", "A"],
        vec![
            "--option",
            "A=One",
            "--option",
            "A=Two",
            "--correct-option",
            "A",
        ],
        vec![
            "--option",
            "A=One",
            "--option",
            "B= one ",
            "--correct-option",
            "B",
        ],
        vec![
            "--option",
            "A=",
            "--option",
            "B=Two",
            "--correct-option",
            "B",
        ],
        vec![
            "--option",
            "A:One",
            "--option",
            "B=Two",
            "--correct-option",
            "B",
        ],
        vec![
            "--option",
            "A=One",
            "--option",
            "B=Two",
            "--correct-option",
            "Z",
        ],
        vec![
            "--option",
            "A=One",
            "--option",
            "B=Two",
            "--correct-option",
            "B",
            "--answer",
            "Bad",
        ],
        vec![
            "--option",
            "A=One",
            "--option",
            "B=Two",
            "--correct-option",
            "B",
            "--wrong",
            "Bad",
        ],
    ] {
        let mut args = vec![
            "ws",
            "--url",
            "http://127.0.0.1:1",
            "q",
            "edit",
            "draft-1",
            "--revision",
            "4",
            "--question-id",
            "question-α",
        ];
        args.extend(options);
        fail(&cli(&args), "invalid_workspace_plan");
    }
}

#[test]
fn new_theme_and_choice_question_resolve_exact_parent_and_pin_revision() {
    let (catalog, _, mut snap) = convenience_fixture();
    snap["current"]["rounds"][0]["type"] = json!("standard");
    let mut created = snap.clone();
    created["dryRun"] = json!(true);
    created["changes"] = json!([{"operationIndex":0,"op":"createTheme","themeId":"new-theme"}]);
    let (url, thread) = mock_sequence(vec![
        ("GET /api/workspace HTTP/1.1", catalog.clone()),
        ("GET /api/workspace/drafts/target HTTP/1.1", snap.clone()),
        ("POST /api/workspace/drafts/target/apply HTTP/1.1", created),
    ]);
    let v = okay(&cli(&[
        "ws",
        "--url",
        &url,
        "t",
        "create",
        "Target",
        "--round",
        "Target round",
        "--name",
        "New topic",
        "--revision",
        "7",
    ]));
    assert_eq!(v["themeId"], "new-theme");
    assert_eq!(v["dryRun"], true);
    assert_eq!(
        thread.join().unwrap(),
        vec![
            json!({"revision":7,"dryRun":true,"operations":[{"op":"createTheme","roundId":"target-r","name":"New topic"}]})
        ]
    );
    snap["current"]["rounds"][0]["themes"] =
        json!([{"id":"new-theme","name":"New topic","questions":[]}]);

    for execute in [false, true] {
        let mut created = snap.clone();
        created["revision"] = json!(if execute { 8 } else { 7 });
        created["dryRun"] = json!(!execute);
        created["changes"] = json!([{"operationIndex":0,"op":"createQuestion","questionId":"created-q","stepId":"created-step"}]);
        let (url, thread) = mock_sequence(vec![
            ("GET /api/workspace HTTP/1.1", catalog.clone()),
            ("GET /api/workspace/drafts/target HTTP/1.1", snap.clone()),
            ("POST /api/workspace/drafts/target/apply HTTP/1.1", created),
        ]);
        let mut args = vec![
            "ws",
            "--url",
            &url,
            "q",
            "create",
            "Target",
            "--round",
            "Target round",
            "--theme",
            "New topic",
            "--revision",
            "7",
            "--price",
            "200",
            "--text",
            "Prompt?",
            "--option",
            "A=One",
            "--option",
            "B=Two",
            "--correct-option",
            "B",
            "--comment",
            "Host private",
        ];
        if execute {
            args.push("--execute");
        }
        let v = okay(&cli(&args));
        assert_eq!(v["questionId"], "created-q");
        assert_eq!(v["dryRun"], !execute);
        let bodies = thread.join().unwrap();
        assert_eq!(
            bodies,
            vec![
                json!({"revision":7,"dryRun":!execute,"operations":[{"op":"createQuestion","themeId":"new-theme","price":200,"text":"Prompt?","options":[{"label":"A","text":"One"},{"label":"B","text":"Two"}],"correctOption":"B","comment":"Host private"}]})
            ]
        );
        assert_eq!(v["plan"]["operations"], bodies[0]["operations"]);
    }
}

#[test]
fn creation_stale_revision_and_missing_price_fail_without_apply() {
    let (catalog, _, mut snap) = convenience_fixture();
    snap["current"]["rounds"][0]["type"] = json!("standard");
    snap["current"]["rounds"][0]["themes"] =
        json!([{"id":"new-theme","name":"New topic","questions":[]}]);
    let (url, thread) = mock_sequence(vec![("GET /api/workspace HTTP/1.1", catalog.clone())]);
    fail(
        &cli(&[
            "ws",
            "--url",
            &url,
            "theme",
            "create",
            "Target",
            "--revision",
            "6",
            "--round",
            "Target round",
            "--name",
            "Other",
            "--execute",
        ]),
        "revision_conflict",
    );
    assert!(thread.join().unwrap().is_empty());
    let (url, thread) = mock_sequence(vec![
        ("GET /api/workspace HTTP/1.1", catalog),
        ("GET /api/workspace/drafts/target HTTP/1.1", snap),
    ]);
    fail(
        &cli(&[
            "ws",
            "--url",
            &url,
            "q",
            "create",
            "Target",
            "--revision",
            "7",
            "--round",
            "Target round",
            "--theme",
            "New topic",
            "--text",
            "Prompt?",
            "--answer",
            "Plain",
            "--execute",
        ]),
        "invalid_workspace_plan",
    );
    assert!(thread.join().unwrap().is_empty());
}

#[test]
fn generic_choice_plan_rejects_missing_correct_label_and_supports_create_operations() {
    let td = tempdir().unwrap();
    let path = td.path().join("plan.json");
    let operations = json!([
        {"op":"createTheme","roundId":"round-1","name":"New topic"},
        {"op":"createQuestion","themeId":"theme-1","price":100,"text":"Prompt?","answer":"Plain answer"},
        {"op":"setQuestion","questionId":"question-α","fields":{"options":[{"label":"A","text":"One"},{"label":"B","text":"Two"}],"correctOption":"A"}},
    ]);
    let raw = json!({"schema_version":1,"draft_id":"draft-1","revision":4,"operations":operations});
    std::fs::write(&path, raw.to_string()).unwrap();
    let mut res = detail(4);
    res["dryRun"] = json!(true);
    res["changes"] = json!([{"operationIndex":0,"op":"createTheme"},{"operationIndex":1,"op":"createQuestion"},{"operationIndex":2,"op":"setQuestion"}]);
    let m = mock(200, res, "");
    okay(&cli(&[
        "ws",
        "--url",
        &m.url,
        "apply",
        "--plan",
        path.to_str().unwrap(),
    ]));
    let req = verify(m, "/api/workspace/drafts/draft-1/apply", "POST");
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["operations"], raw["operations"]);
    let mut bad = raw.clone();
    bad["operations"][2]["fields"]
        .as_object_mut()
        .unwrap()
        .remove("correctOption");
    std::fs::write(&path, bad.to_string()).unwrap();
    fail(
        &cli(&[
            "ws",
            "--url",
            "http://127.0.0.1:1",
            "apply",
            "--plan",
            path.to_str().unwrap(),
        ]),
        "invalid_workspace_plan",
    );
}
