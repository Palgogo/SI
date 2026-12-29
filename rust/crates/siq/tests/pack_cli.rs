#![cfg(feature = "pack-cli")]
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use siq::load;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
const NS: &str = "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd";
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}
fn okay(args: &[&str]) -> Value {
    let o = cli(args);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stderr.is_empty());
    serde_json::from_slice(&o.stdout).unwrap()
}
fn fail(args: &[&str], code: &str) {
    let o = cli(args);
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    let e: Value = serde_json::from_slice(&o.stderr).unwrap();
    assert_eq!(e["error"]["code"], code, "{e}");
}
fn name(p: &Path) -> &str {
    p.to_str().unwrap()
}
fn sha(p: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(p).unwrap()))
}
fn t(name: &str, question: &str, media: &str) -> String {
    format!(
        r#"<theme name="{name}"><info><comments>theme metadata</comments></info><questions><question price="100"><params><param name="question" type="content"><item>{question}</item>{media}</param><param name="answerDuration">15</param></params><right><answer>Secret answer</answer></right><wrong><answer>Wrong answer</answer></wrong></question></questions></theme>"#
    )
}
fn r(name: &str, kind: &str, themes: &str) -> String {
    format!(r#"<round name="{name}" type="{kind}"><themes>{themes}</themes></round>"#)
}
fn build(path: &Path, title: &str, author: &str, rounds: &str, files: &[(&str, &[u8])]) {
    let xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="{NS}" name="{title}" version="5" language="ru-RU"><info><authors><author>{author}</author></authors><comments>source description</comments></info><rounds>{rounds}</rounds></package>"#
    );
    let mut z = ZipWriter::new(fs::File::create(path).unwrap());
    let opt = SimpleFileOptions::default();
    z.start_file("content.xml", opt).unwrap();
    z.write_all(&[0xEF, 0xBB, 0xBF]).unwrap(); // Real SIQ archives commonly carry a UTF-8 BOM.
    z.write_all(xml.as_bytes()).unwrap();
    for (n, b) in files {
        z.start_file(*n, opt).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap();
}
fn media(path: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut z = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut out = std::collections::BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        if !f.name().starts_with('[') && f.name() != "content.xml" {
            let n = f.name().to_owned();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            out.insert(n, b);
        }
    }
    out
}
fn make_sources(a: &Path, b: &Path, collision: bool) {
    let chosen = t(
        "A chosen",
        "Question A",
        r#"<item type="image" isRef="true">shared.png</item><item type="audio" isRef="true">a% track.wav</item>"#,
    );
    let excluded = t(
        "A excluded",
        "Do not include",
        r#"<item type="image" isRef="true">unselected.png</item>"#,
    );
    let two = t("A second", "Second A", "");
    let final_theme = t("Final", "Final question", "");
    build(
        a,
        "Alpha",
        "Alice",
        &(r("First", "standart", &(chosen + &excluded))
            + &r("Second", "standart", &two)
            + &r("Final round", "final", &final_theme)),
        &[
            ("Images/shared.png", b"shared bytes"),
            ("Images/unselected.png", b"omit me"),
            ("Audio/a%25%20track.wav", b"neutral audio marker"),
        ],
    );
    let btheme = t(
        "B chosen",
        "Question B",
        r#"<item type="image" isRef="true">shared.png</item><item type="video" isRef="true">b.mp4</item>"#,
    );
    build(
        b,
        "Beta",
        "Bob",
        &r("Mixed", "standart", &btheme),
        &[
            (
                "Images/shared.png",
                if collision {
                    b"conflicting"
                } else {
                    b"shared bytes"
                },
            ),
            ("Video/b.mp4", b"neutral video marker"),
        ],
    );
}
fn plan(a: &Path, b: &Path) -> Value {
    json!({"schema_version":1,"name":"Mixed & tested","description":"An agent-authored <description>","authors":["Organizer"],"tags":["party"],"sources":{
        "a":{"path":a.file_name().unwrap().to_str().unwrap(),"sha256":sha(a)},"b":{"path":b.file_name().unwrap().to_str().unwrap(),"sha256":sha(b)}
    },"rounds":[{"name":"Mixed","take":[{"source":"b","round":1,"themes":[1]},{"source":"a","round":1,"themes":[1]}]},
                 {"take":[{"source":"a","round":2}]},{"take":[{"source":"a","round":3}]}]})
}
#[test]
fn discovery_help_schema_and_private_defaults() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    make_sources(&a, &b, false);
    fs::write(d.path().join("bad.siq"), b"not a zip").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_siq-pack"))
        .arg("--help")
        .output()
        .unwrap();
    let h = String::from_utf8_lossy(&o.stdout);
    assert!(h.contains("compose") && h.contains("agent-help"));
    let schema = okay(&["schema"]);
    assert_eq!(schema["properties"]["schema_version"]["const"], 1);
    let guide = okay(&["agent-help"]);
    assert!(guide["guide"].as_str().unwrap().contains("--dry-run"));
    let inspected = okay(&["inspect", name(&a)]);
    assert_eq!(inspected["question_count"], 4);
    assert_eq!(inspected["sha256"], sha(&a));
    let text = inspected.to_string();
    assert!(!text.contains("Secret answer") && !text.contains("Question A"));
    let q = okay(&["inspect", name(&a), "--questions"]);
    assert!(q.to_string().contains("Question A"));
    assert!(!q.to_string().contains("Secret answer"));
    assert!(
        okay(&["inspect", name(&a), "--answers"])
            .to_string()
            .contains("Secret answer")
    );
    let cat = okay(&["catalog", name(d.path()), "--query", "alpha"]);
    assert_eq!(cat["packs"].as_array().unwrap().len(), 1);
    assert_eq!(cat["errors"].as_array().unwrap().len(), 1);
    assert_eq!(cat["packs"][0]["package"]["name"], "Alpha");
}
#[test]
fn compose_raw_theme_order_media_and_atomic_deterministic_output() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    make_sources(&a, &b, false);
    let p = d.path().join("plan.json");
    let output = d.path().join("result.siq");
    let output2 = d.path().join("result2.siq");
    let value = plan(&a, &b);
    fs::write(&p, value.to_string()).unwrap();
    let original = (sha(&a), sha(&b));
    let preview = okay(&["plan", name(&p)]);
    assert_eq!(preview["question_count"], 4);
    assert_eq!(preview["omitted_editor_sidecars"], json!([]));
    assert_eq!(preview["dry_run"], true);
    assert_eq!(preview["media_count"], 3);
    assert!(!output.exists());
    assert_eq!(okay(&["compose", "--plan", name(&p), "--dry-run"]), preview);
    let result = okay(&["compose", "--plan", name(&p), "--output", name(&output)]);
    assert_eq!(result["validated"], true);
    assert_eq!(result["dry_run"], false);
    let result2 = okay(&["compose", "--plan", name(&p), "--output", name(&output2)]);
    assert_eq!(result["sha256"], result2["sha256"]);
    let pack = load(fs::File::open(&output).unwrap()).unwrap();
    assert_eq!(pack.name, "Mixed & tested");
    assert_eq!(pack.info.comments, "An agent-authored <description>");
    assert_eq!(pack.info.authors, vec!["Alice", "Bob", "Organizer"]);
    assert_eq!(pack.rounds[0].themes[0].name, "B chosen");
    assert_eq!(pack.rounds[0].themes[1].name, "A chosen");
    assert_eq!(pack.rounds[2].kind, "final");
    assert!(pack.missing_media().is_empty());
    assert_eq!(
        pack.rounds[0].themes[1].questions[0].parameters[1].simple,
        "15"
    );
    assert_eq!(pack.rounds[0].themes[1].info.comments, "theme metadata");
    let m = media(&output);
    assert_eq!(m.len(), 3);
    assert_eq!(m["Images/shared.png"], b"shared bytes");
    assert_eq!(m["Audio/a%25%20track.wav"], b"neutral audio marker");
    assert!(!m.keys().any(|key| key.contains("unselected")));
    assert_eq!(
        okay(&["validate", name(&output)])["media_crc_and_sha256_verified"],
        3
    );
    let output_hash = sha(&output);
    fail(
        &["compose", "--plan", name(&p), "--output", name(&output)],
        "output_exists",
    );
    assert_eq!(sha(&output), output_hash);
    assert_eq!((sha(&a), sha(&b)), original);
}
#[test]
fn collisions_stale_sources_invalid_plan_and_final_order_fail_closed() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    make_sources(&a, &b, true);
    let p = d.path().join("plan.json");
    let output = d.path().join("result.siq");
    let write = |v: &Value| fs::write(&p, v.to_string()).unwrap();
    let value = plan(&a, &b);
    write(&value);
    fail(
        &["compose", "--plan", name(&p), "--output", name(&output)],
        "media_collision",
    );
    assert!(!output.exists());
    make_sources(&a, &b, false);
    write(&value);
    fail(&["plan", name(&p)], "source_changed");
    let original = plan(&a, &b);
    let mut v = original.clone();
    v["rounds"][0]["take"][1]["themes"] = json!([0]);
    write(&v);
    fail(&["plan", name(&p)], "invalid_plan");
    let mut v = original.clone();
    v["rounds"][0]["take"][1]["themes"] = json!([1, 1]);
    write(&v);
    fail(&["plan", name(&p)], "invalid_plan");
    let mut v = original.clone();
    v["rounds"].as_array_mut().unwrap().swap(0, 2);
    write(&v);
    fail(&["plan", name(&p)], "invalid_plan");
    let mut v = original.clone();
    v["bad_field"] = json!(true);
    write(&v);
    fail(&["plan", name(&p)], "invalid_plan");
    assert!(!output.exists());
}

#[test]
fn external_media_and_conflicting_round_metadata_are_not_silently_discarded() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    let external = t(
        "External",
        "Neutral text",
        r#"<item type="image">https://example.invalid/fixture.png</item>"#,
    );
    build(
        &a,
        "External",
        "Author",
        &r("External", "standart", &external),
        &[],
    );
    let p = d.path().join("plan.json");
    let mut v = json!({"schema_version":1,"name":"New","sources":{"a":{"path":"a.siq","sha256":sha(&a)}},"rounds":[{"take":[{"source":"a","round":1}]}]});
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "invalid_plan");
    let text = t("Normal", "Neutral text", "");
    build(&a, "Alpha", "Author", &r("First", "standart", &text), &[]);
    let other = format!(
        r#"<round name="Other" type="standart"><info><comments>Distinct round metadata</comments></info><themes>{text}</themes></round>"#
    );
    build(&b, "Beta", "Author", &other, &[]);
    v["sources"]["a"]["sha256"] = json!(sha(&a));
    v["sources"]["b"] = json!({"path":"b.siq","sha256":sha(&b)});
    v["rounds"][0]["take"] = json!([{"source":"a","round":1},{"source":"b","round":1}]);
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "invalid_plan");
    v["rounds"] = json!([{"take":[{"source":"a","round":1}]},{"take":[{"source":"b","round":1}]}]);
    fs::write(&p, v.to_string()).unwrap();
    let valid = okay(&["plan", name(&p)]);
    assert_eq!(valid["round_count"], 2);
    let s = v.to_string();
    let duplicate = s.replace(
        "\"sources\":{",
        &format!(r#""sources":{{"a":{},"#, v["sources"]["a"]),
    );
    // serde must not silently take the last value for duplicate source aliases.
    fs::write(&p, duplicate).unwrap();
    fail(&["plan", name(&p)], "invalid_plan");
}

#[test]
fn editor_standard_round_and_official_optional_info_roundtrip() {
    let d = tempdir().unwrap();
    let source = d.path().join("editor.siq");
    let other = d.path().join("other.siq");
    let output = d.path().join("result.siq");
    let plan_path = d.path().join("plan.json");
    let notes = |scope: &str| {
        format!(
            "<info><showmanComments>{scope} private</showmanComments><extension>{scope} extension</extension></info>"
        )
    };
    let xml = format!(
        r#"<package xmlns="{NS}" name="Editor" version="5">{}<rounds><round name="Round" type="standard">{}<themes><theme name="Theme">{}<questions><question price="100">{}<params><param name="question" type="content"><item>Neutral question</item></param></params><right><answer>Neutral answer</answer></right></question></questions></theme></themes></round></rounds></package>"#,
        notes("pack"),
        notes("round"),
        notes("theme"),
        notes("question")
    );
    let write = |path: &Path, xml: &str| {
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap();
    };
    write(&source, &xml);
    write(&other, &xml.replace("pack private", "different note"));
    let source_hash = sha(&source);
    let valid = okay(&["validate", name(&source)]);
    assert_eq!(valid["host_playback_verified"], false);
    let public = okay(&["inspect", name(&source), "--questions"]);
    assert!(!public.to_string().contains("private"));
    assert!(!public.to_string().contains("extension"));
    assert_eq!(public["rounds"][0]["kind"], "standart");
    let private = okay(&["inspect", name(&source), "--answers"]);
    assert_eq!(private["package"]["showmanComments"], "pack private");
    assert_eq!(private["rounds"][0]["info"]["extension"], "round extension");
    assert_eq!(
        private["rounds"][0]["themes"][0]["info"]["showmanComments"],
        "theme private"
    );
    assert_eq!(
        private["rounds"][0]["themes"][0]["questions"][0]["info"]["showmanComments"],
        "question private"
    );
    let plan = json!({"schema_version":1,"name":"Composed","description":"Planned description","sources":{"a":{"path":"editor.siq","sha256":source_hash}},"rounds":[{"take":[{"source":"a","round":1,"themes":[1]}]}]});
    fs::write(&plan_path, plan.to_string()).unwrap();
    okay(&[
        "compose",
        "--plan",
        name(&plan_path),
        "--output",
        name(&output),
    ]);
    let result = load(fs::File::open(&output).unwrap()).unwrap();
    assert_eq!(
        result.info.showman_comments.as_deref(),
        Some("pack private")
    );
    assert_eq!(result.info.extension.as_deref(), Some("pack extension"));
    let r = &result.rounds[0];
    assert_eq!(r.kind, "standart");
    assert_eq!(r.info.showman_comments.as_deref(), Some("round private"));
    let t = &r.themes[0];
    assert_eq!(t.info.extension.as_deref(), Some("theme extension"));
    assert_eq!(
        t.questions[0].info.showman_comments.as_deref(),
        Some("question private")
    );
    assert_eq!(sha(&source), source_hash);
    let mut conflicting = plan;
    conflicting["sources"]["b"] = json!({"path":"other.siq","sha256":sha(&other)});
    conflicting["rounds"]
        .as_array_mut()
        .unwrap()
        .push(json!({"take":[{"source":"b","round":1}]}));
    fs::write(&plan_path, conflicting.to_string()).unwrap();
    let error = cli(&["plan", name(&plan_path)]);
    assert!(!error.status.success());
    assert!(
        String::from_utf8_lossy(&error.stderr).contains("showmanComments or extension conflicts")
    );
}

#[test]
fn editor_positional_sidecars_are_reported_but_not_copied() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    let output = d.path().join("composed.siq");
    let p = d.path().join("plan.json");
    build(
        &a,
        "Editor A",
        "Alice",
        &r(
            "First",
            "standard",
            &(t("One", "Question", "") + &t("Two", "Other", "")),
        ),
        &[
            (
                "SIGameMaker.json",
                br#"{"version":1,"rounds":[{"type":"interlude"}]}"#,
            ),
            (
                "SIStudio-captions.json",
                br#"{"version":1,"captions":[{"round":0,"theme":0}]}"#,
            ),
            (
                "Images/SIGameMaker.json",
                b"unreferenced member, not the editor-root sidecar",
            ),
        ],
    );
    build(
        &b,
        "Editor B",
        "Bob",
        &r("Second", "standart", &t("Third", "Question", "")),
        &[(
            "SIStudio-captions.json",
            b"not parsed, only presence reported",
        )],
    );
    let original = (sha(&a), sha(&b));
    let value = json!({"schema_version":1,"name":"Combined","description":"Neutral","sources":{
        "a":{"path":"a.siq","sha256":original.0},"b":{"path":"b.siq","sha256":original.1}},
        "rounds":[{"take":[{"source":"b","round":1},{"source":"a","round":1,"themes":[2]}]}]});
    fs::write(&p, value.to_string()).unwrap();
    let preview = okay(&["plan", name(&p)]);
    assert_eq!(preview, okay(&["compose", "--plan", name(&p), "--dry-run"]));
    assert!(!output.exists());
    let expected = json!([
        {"source":"a","member":"SIGameMaker.json","purpose":"pricing_and_interludes","reason":"positional_editor_metadata_not_remapped"},
        {"source":"a","member":"SIStudio-captions.json","purpose":"caption_layout","reason":"positional_editor_metadata_not_remapped"},
        {"source":"b","member":"SIStudio-captions.json","purpose":"caption_layout","reason":"positional_editor_metadata_not_remapped"}
    ]);
    assert_eq!(preview["omitted_editor_sidecars"], expected);
    assert!(preview["warnings"].as_array().unwrap().iter().any(|w| {
        w.as_str()
            .unwrap()
            .contains("Editor-only positional sidecars are omitted")
    }));
    let final_result = okay(&["compose", "--plan", name(&p), "--output", name(&output)]);
    assert_eq!(final_result["omitted_editor_sidecars"], expected);
    assert_eq!(final_result["warnings"], preview["warnings"]);
    assert_eq!(final_result["validated"], true);
    assert!(!media(&output).keys().any(|n| n.ends_with(".json")));
    assert_eq!((sha(&a), sha(&b)), original);
}

#[test]
fn editor_metadata_preserve_remaps_rounds_themes_and_caption_indices() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let out = d.path().join("output.siq");
    let p = d.path().join("plan.json");
    let theme = |name: &str, price: i32, cap: &str| {
        format!(
            r#"<theme name="{name}"><questions><question price="{price}"><params><param name="question" type="content"><item type="image" isRef="True" waitForFinish="False" duration="00:00:04">a.png</item><item type="text" duration="00:00:04">{cap}</item></param></params><right><answer>Neutral</answer></right></question></questions></theme>"#
        )
    };
    build(&a,"Neutral","QA",&(r("First","standard",&(theme("First",140,"first caption")+&theme("Second",175,"second caption")))+&r("Break","standard",&theme("Break",175,"break caption"))),&[
        ("SIGameMaker.json",br#"{"version":1,"pricing":{"basePrice":140,"priceStep":35,"questions":3,"multiplyPrices":false},"rounds":[{"name":"First","type":"standard","priceMultiplier":null},{"name":"Break","type":"interlude","questionPrice":175,"priceMultiplier":null}]}"#),
        ("SIStudio-captions.json",br#"{"version":1,"captions":[[{"index":0,"text":"first caption"}],[{"index":0,"text":"second caption"}],[{"index":0,"text":"break caption"}]]}"#),
        ("Images/a.png",b"neutral fixture"),
    ]);
    let original = sha(&a);
    let mut v = json!({"schema_version":1,"name":"Neutral composition","sources":{"a":{"path":"a.siq","sha256":original}},"editor_metadata":{"mode":"preserve"},"rounds":[{"name":"Renamed break","take":[{"source":"a","round":2}]},{"take":[{"source":"a","round":1,"themes":[2,1]}]}]});
    fs::write(&p, v.to_string()).unwrap();
    let dry = okay(&["plan", name(&p)]);
    assert_eq!(dry["omitted_editor_sidecars"], json!([]));
    assert_eq!(dry["editor_metadata"]["caption_count"], 3);
    let real = okay(&["compose", "--plan", name(&p), "--output", name(&out)]);
    assert_eq!(real["editor_metadata"], dry["editor_metadata"]);
    assert_eq!(sha(&a), original);
    let files = media(&out);
    let pricing: Value = serde_json::from_slice(&files["SIGameMaker.json"]).unwrap();
    assert_eq!(pricing["rounds"][0]["name"], "Renamed break");
    assert_eq!(pricing["rounds"][0]["type"], "interlude");
    assert_eq!(pricing["rounds"][0]["questionPrice"], 175);
    assert_eq!(pricing["rounds"][1]["priceMultiplier"], 1);
    let caps: Value = serde_json::from_slice(&files["SIStudio-captions.json"]).unwrap();
    assert_eq!(
        caps["captions"],
        json!([[{"index":0,"text":"break caption"}],[{"index":0,"text":"second caption"}],[{"index":0,"text":"first caption"}]])
    );
    assert_eq!(files["Images/a.png"], b"neutral fixture");
    // Interlude cannot merge with a normal round, and duplicate selections remain rejected.
    v["rounds"] = json!([{"take":[{"source":"a","round":1},{"source":"a","round":2}]}]);
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "editor_metadata_conflict");
    v["rounds"] = json!([{"take":[{"source":"a","round":1,"themes":[1,1]}]}]);
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "invalid_plan");
}

#[test]
fn editor_metadata_preserve_requires_explicit_defaults_and_rejects_stale_sidecars() {
    let d = tempdir().unwrap();
    let a = d.path().join("a.siq");
    let b = d.path().join("b.siq");
    let p = d.path().join("plan.json");
    let out = d.path().join("output.siq");
    build(&a,"A","QA",&r("First","standard",&t("A","Question","")),&[("SIGameMaker.json",br#"{"version":1,"pricing":{"basePrice":50,"priceStep":25,"questions":4,"multiplyPrices":true},"rounds":[{"name":"First","type":"standard","priceMultiplier":2}]}"#)]);
    build(
        &b,
        "B",
        "QA",
        &r("Second", "standard", &t("B", "Question", "")),
        &[],
    );
    let mut v = json!({"schema_version":1,"name":"Conflict","sources":{"a":{"path":"a.siq","sha256":sha(&a)},"b":{"path":"b.siq","sha256":sha(&b)}},"editor_metadata":{"mode":"preserve"},"rounds":[{"take":[{"source":"a","round":1}]},{"take":[{"source":"b","round":1}]}]});
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "editor_metadata_conflict");
    v["editor_metadata"]["pricing_source"] = json!("a");
    fs::write(&p, v.to_string()).unwrap();
    okay(&["compose", "--plan", name(&p), "--output", name(&out)]);
    let files = media(&out);
    let pricing: Value = serde_json::from_slice(&files["SIGameMaker.json"]).unwrap();
    assert_eq!(pricing["pricing"]["basePrice"], 50);
    assert_eq!(pricing["rounds"][1]["pricing"]["basePrice"], 100);
    assert_eq!(pricing["rounds"][1]["priceMultiplier"], 1);
    build(
        &b,
        "B",
        "QA",
        &r("Second", "standard", &t("B", "Question", "")),
        &[(
            "SIStudio-captions.json",
            br#"{"version":1,"captions":[[{"index":0,"text":"stale"}]]}"#,
        )],
    );
    v["sources"]["b"]["sha256"] = json!(sha(&b));
    fs::write(&p, v.to_string()).unwrap();
    fail(&["plan", name(&p)], "editor_metadata_conflict");
}

#[test]
fn v4_no_question_secret_has_a_structured_unsupported_code() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("legacy.siq");
    let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(include_bytes!(
        "../../../fixtures/legacy-v4-no-question.xml"
    ))
    .unwrap();
    zip.finish().unwrap();
    let original = sha(&path);
    fail(
        &["inspect", name(&path)],
        "unsupported_legacy_secret_no_question",
    );
    fail(
        &["validate", name(&path)],
        "unsupported_legacy_secret_no_question",
    );
    assert_eq!(sha(&path), original);
}
