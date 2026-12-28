use serde_json::Value;
use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict, classic_trace};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn load(xml: &str) -> Result<siq::Package, String> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    siq::load(file)
}

fn single(kind: &str, text: &str, right: &str, extras: &str) -> String {
    format!(
        r#"<package name="Special" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds><round name="Round"><themes><theme name="Theme"><questions><question price="100" type="{kind}"><params><param name="question" type="content"><item>{text}</item></param>{extras}</params><right><answer>{right}</answer></right></question></questions></theme></themes></round></rounds></package>"#
    )
}

fn events(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn question_events(trace: &[Value], kind: &str, right: &str) -> Vec<Value> {
    let i = trace
        .windows(2)
        .position(|w| {
            w[0]["e"] == "OnQuestionType"
                && w[0]["typeName"] == kind
                && w[1]["rightAnswers"][0] == right
        })
        .expect("reference question");
    let end = trace[i..]
        .iter()
        .position(|event| event["e"] == "OnQuestionEnd")
        .unwrap()
        + i;
    trace[i..=end].to_vec()
}

#[test]
fn no_risk_and_all_players_special_callbacks_match_independent_csharp_trace() {
    let golden = events(include_str!(
        "../../../../test/Common/SIEngine.Trace.Tests/Golden/synthetic-features.Classic.jsonl"
    ));
    for (kind, text, right, extras) in [
        ("noRisk", "No risk", "norisk", ""),
        (
            "secret",
            "Secret, fixed price",
            "secret",
            r#"<param name="selectionMode">exceptCurrent</param><param name="price" type="numberSet"><numberSet minimum="100" maximum="100" step="0"/></param><param name="theme">Hidden theme</param>"#,
        ),
        (
            "secret",
            "Secret, price range",
            "range",
            r#"<param name="selectionMode">any</param><param name="price" type="numberSet"><numberSet minimum="100" maximum="500" step="100"/></param><param name="theme"></param>"#,
        ),
        (
            "secretPublicPrice",
            "Secret, public price",
            "public",
            r#"<param name="selectionMode">exceptCurrent</param><param name="price" type="numberSet"><numberSet minimum="0" maximum="0" step="0"/></param>"#,
        ),
        ("stake", "Auction", "stake", ""),
        ("stakeAll", "Stake for all", "stakeall", ""),
        ("forAll", "For all", "forall", ""),
        (
            "forAll",
            "Who is faster",
            "fastest",
            r#"<param name="completionMode">firstCorrect</param>"#,
        ),
    ] {
        let xml = single(kind, text, right, extras);
        let trace = events(&classic_trace(load(&xml).unwrap(), "special.siq").unwrap());
        assert_eq!(
            question_events(&trace, kind, right),
            question_events(&golden, kind, right)
        );
    }
}

fn to_answer(engine: &mut Engine) {
    for _ in 0..5 {
        engine.advance().unwrap();
    }
    engine
        .select(QuestionId {
            round: 0,
            theme: 0,
            question: 0,
        })
        .unwrap();
    for _ in 0..3 {
        engine.advance().unwrap();
    }
    assert_eq!(engine.stage(), Stage::AwaitAnswer);
}

#[test]
fn special_score_rejects_classic_scoring_and_duplicate_verdicts() {
    let mut game = Engine::new(load(&single("forAll", "Question", "Answer", "")).unwrap()).unwrap();
    let mut scores = ScoreBoard::new(2);
    to_answer(&mut game);
    assert!(scores.judge(&game, 0, Verdict::Correct).is_err());
    assert_eq!(
        scores.judge_special(&game, 0, Verdict::Correct, 100, 100),
        Ok(100)
    );
    assert!(
        scores
            .judge_special(&game, 0, Verdict::Incorrect, 100, 100)
            .is_err()
    );
    assert_eq!(
        scores.judge_special(&game, 1, Verdict::Incorrect, 100, 100),
        Ok(-100)
    );
    game.advance().unwrap();
    assert!(
        scores
            .judge_special(&game, 1, Verdict::Correct, 100, 100)
            .is_err()
    );
}

#[test]
fn malformed_special_or_unsupported_parameter_stays_explicitly_rejected() {
    assert!(load(&single("unknown", "Q", "A", "")).is_err());
    for extras in [
        r#"<param name="completionMode">unknown</param>"#,
        r#"<param name="completionMode">firstCorrect</param><param name="completionMode">firstCorrect</param>"#,
    ] {
        assert!(
            load(&single("forAll", "Q", "A", extras))
                .and_then(Engine::new)
                .is_err()
        );
    }
    // Authored answerDuration is a supported moderator countdown parameter.
    let hint = r#"<param name="answerDuration">30</param>"#;
    assert!(Engine::new(load(&single("forAll", "Q", "A", hint)).unwrap()).is_ok());
    let huge = single("noRisk", "Q", "A", "").replace("price=\"100\"", "price=\"2147483647\"");
    assert!(Engine::new(load(&huge).unwrap()).is_err());
}

#[test]
fn missing_secret_price_retains_nominal_range_without_inventing_a_source_parameter() {
    let xml = single("secret", "Clue", "Answer", "");
    let package = load(&xml).unwrap();
    let q = &package.rounds[0].themes[0].questions[0];
    assert!(!q.parameters.iter().any(|p| p.name == "price"));
    let rule = si_engine::special::Rule::from_question(q).unwrap();
    let events = rule.prelude(q);
    assert!(!events.iter().any(|e| e["e"] == "OnAnnouncePrice"));
    assert!(
        events
            .iter()
            .any(|e| e["e"] == "OnSetPrice" && e["range"].is_null())
    );
    assert!(Engine::new(package).is_ok());
}
