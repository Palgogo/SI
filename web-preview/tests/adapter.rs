use serde_json::Value;
use si_wasm::WebHost;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};
const DEMO: &str = include_str!("../../rust/fixtures/host-text/content.xml");
const MINIMAL: &str = include_str!("../../rust/fixtures/minimal-text/content.xml");
const FINAL: &str = include_str!("../../rust/fixtures/final-round/content.xml");
fn pack(xml: &str, media: Option<&str>) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    if let Some(path) = media {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"fixture").unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn host(xml: &str) -> WebHost {
    WebHost::new(&pack(xml, None), r#"["Alice","Bob"]"#).unwrap()
}
fn snapshot(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}
fn audience(h: &WebHost) -> Value {
    snapshot(&h.audience_snapshot())
}
fn private(h: &WebHost) -> Value {
    snapshot(&h.host_snapshot())
}
#[test]
fn full_manual_game_runs_shared_engine_and_scores_once() {
    let mut h = host(DEMO);
    assert_eq!(audience(&h)["screen"], "table");
    assert!(private(&h).get("expectedAnswer").is_none());
    let before = h.audience_snapshot();
    assert!(h.choose(0, 0, 9, 0).is_err());
    assert_eq!(h.revision(), 0);
    assert_eq!(h.audience_snapshot(), before);
    h.choose(0, 0, 0, 1).unwrap();
    assert_eq!(private(&h)["expectedAnswer"], "56");
    assert_eq!(audience(&h)["text"], "What is 7 times 8?");
    assert!(!h.audience_snapshot().contains("56"));
    assert!(!h.audience_snapshot().contains("rightAnswers"));
    let live = h.audience_snapshot();
    assert!(h.next(0).is_err());
    assert!(h.judge(1, 99, true).is_err());
    assert_eq!(live, h.audience_snapshot());
    h.judge(1, 0, true).unwrap();
    assert_eq!(audience(&h)["screen"], "reveal");
    assert_eq!(audience(&h)["text"], "56");
    assert_eq!(audience(&h)["players"][0]["score"], "200");
    assert!(h.judge(1, 0, true).is_err());
    assert!(h.judge(2, 0, true).is_err());
    h.table(2).unwrap();
    assert_eq!(audience(&h)["themes"][0]["cells"][1]["available"], false);
    assert!(h.choose(3, 0, 0, 1).is_err());
    h.choose(3, 0, 1, 0).unwrap();
    h.judge(4, 1, false).unwrap();
    assert_eq!(audience(&h)["players"][1]["score"], "-100");
    h.next(5).unwrap();
    assert_eq!(audience(&h)["text"], "What is 2 plus 2?");
    h.next(6).unwrap();
    assert_eq!(audience(&h)["players"][0]["score"], "200");
    h.next(7).unwrap();
    assert_eq!(audience(&h)["round"], "Round 2");
    assert_eq!(private(&h)["expectedAnswer"], "Dziękuję");
    assert!(!h.audience_snapshot().contains("Dziękuję"));
    h.judge(8, 0, true).unwrap();
    assert_eq!(audience(&h)["players"][0]["score"], "500");
    h.next(9).unwrap();
    assert_eq!(audience(&h)["screen"], "finished");
    assert!(audience(&h).get("text").is_none());
    assert!(private(&h).get("expectedAnswer").is_none());
    assert!(h.next(10).is_err());
}
#[test]
fn explicit_text_answer_differs_from_private_grading_answer() {
    let xml=MINIMAL.replace("</params>","<param name=\"answer\" type=\"content\"><item>Explanation: two plus two.</item></param></params>");
    let mut h = host(&xml);
    h.next(0).unwrap();
    assert_eq!(private(&h)["expectedAnswer"], "4");
    assert!(!h.audience_snapshot().contains("Explanation"));
    h.next(1).unwrap();
    assert_eq!(audience(&h)["text"], "Explanation: two plus two.");
}
#[test]
fn invalid_packs_and_players_fail_fast() {
    let names = r#"["Alice","Bob"]"#;
    assert!(WebHost::new(&[], names).is_err());
    assert!(WebHost::new(&vec![0; si_wasm::max_upload_bytes() as usize + 1], names).is_err());
    assert!(WebHost::new(b"broken ZIP", names).is_err());
    assert!(WebHost::new(&pack(DEMO, None), "[]").is_err());
    assert!(
        WebHost::new(&pack(FINAL, None), names)
            .err()
            .unwrap()
            .contains("final")
    );
    let special = DEMO.replace("price=\"100\"", "price=\"100\" type=\"stake\"");
    assert!(
        WebHost::new(&pack(&special, None), names)
            .err()
            .unwrap()
            .contains("special")
    );
    let multi = DEMO.replace("</item></param>", "</item><item>Next item</item></param>");
    assert!(
        WebHost::new(&pack(&multi, None), names)
            .err()
            .unwrap()
            .contains("multi-item")
    );
    assert!(
        WebHost::new(&pack(DEMO, Some("Images/unused.png")), names)
            .err()
            .unwrap()
            .contains("text-only")
    );
    let html = DEMO.replace("<item>", "<item type=\"html\">");
    assert!(
        WebHost::new(&pack(&html, None), names)
            .err()
            .unwrap()
            .contains("screen text")
    );
}
#[cfg(feature = "trace-test")]
#[test]
fn same_native_trace_contract_matches_checked_csharp_goldens() {
    let text = si_wasm::fixture_traces(&pack(MINIMAL, None), "minimal-text.siq").unwrap();
    let value = snapshot(&text);
    assert_eq!(
        value["model"].as_str().unwrap(),
        include_str!("../../rust/fixtures/reference/minimal-text.model.jsonl")
    );
    assert_eq!(
        value["classic"].as_str().unwrap(),
        include_str!("../../rust/fixtures/reference/minimal-text.Classic.jsonl")
    );
    let final_trace = si_wasm::fixture_traces(&pack(FINAL, None), "final-round.siq").unwrap();
    let value = snapshot(&final_trace);
    assert_eq!(
        value["classic"].as_str().unwrap(),
        include_str!("../../rust/fixtures/reference/final-round.Classic.jsonl")
    );
}
