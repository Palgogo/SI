use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict, classic_trace};
use si_trace::compare_traces;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const TEXT: &str = include_str!("../../../fixtures/minimal-text/content.xml");
const TYPES: &str = include_str!("../../../fixtures/minimal-text/[Content_Types].xml");
const EXPECTED: &str = include_str!("../../../fixtures/reference/minimal-text.Classic.jsonl");

fn load_text(xml: &str) -> siq::Package {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [("content.xml", xml), ("[Content_Types].xml", TYPES)] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    siq::load(file).unwrap()
}

fn to_table(engine: &mut Engine) {
    for _ in 0..5 {
        engine.advance().unwrap();
    }
    assert_eq!(engine.stage(), Stage::AwaitChoice);
}

fn to_asking(engine: &mut Engine) {
    for _ in 0..3 {
        engine.advance().unwrap();
    }
    assert_eq!(engine.stage(), Stage::AwaitAnswer);
}

#[test]
fn actual_game_matches_independent_csharp_classic_trace() {
    let actual = classic_trace(load_text(TEXT), "minimal-text.siq").unwrap();
    assert_eq!(si_trace::validate_trace(&actual), Ok(21));
    compare_traces(EXPECTED, &actual).unwrap();
}

#[test]
fn trace_is_generated_from_package_not_replayed_from_golden() {
    let changed = TEXT
        .replace(
            "Сколько будет 2 &amp; 2, если их сложить?",
            "Сколько будет 3 + 3?",
        )
        .replace("<answer>4</answer>", "<answer>6</answer>");
    let trace = classic_trace(load_text(&changed), "changed.siq").unwrap();
    assert!(trace.contains("Сколько будет 3 + 3?"));
    assert!(trace.contains("\"rightAnswers\":[\"6\"]"));
    assert!(trace.contains("\"value\":\"6\""));
    assert!(compare_traces(EXPECTED, &trace).is_err());
    assert_eq!(
        trace,
        classic_trace(load_text(&changed), "changed.siq").unwrap()
    );
}

#[test]
fn cannot_select_before_table_or_reselect_or_skip_when_waiting() {
    let id = QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    };
    let invalid = QuestionId {
        question: 999,
        ..id
    };
    let mut game = Engine::new(load_text(TEXT)).unwrap();
    assert!(game.select(id).is_err());
    to_table(&mut game);
    assert_eq!(game.available(), [id]);
    assert!(game.advance().is_err());
    assert!(game.select(invalid).is_err());
    assert_eq!(game.stage(), Stage::AwaitChoice);
    assert_eq!(game.available(), [id]);
    game.select(id).unwrap();
    assert!(game.select(id).is_err());
    assert!(game.available().is_empty());
    to_asking(&mut game);
    for _ in 0..4 {
        game.advance().unwrap();
    }
    assert_eq!(game.stage(), Stage::Finished);
    assert!(game.advance().is_err());
}

#[test]
fn score_is_awarded_once_during_answer_and_correctly_subtracted() {
    let id = QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    };
    let mut game = Engine::new(load_text(TEXT)).unwrap();
    let mut scores = ScoreBoard::new(2);
    assert!(scores.judge(&game, 0, Verdict::Correct).is_err());
    to_table(&mut game);
    game.select(id).unwrap();
    to_asking(&mut game);
    assert!(scores.judge(&game, 9, Verdict::Correct).is_err());
    assert_eq!(scores.judge(&game, 0, Verdict::Correct), Ok(100));
    assert!(scores.judge(&game, 0, Verdict::Correct).is_err());
    assert!(scores.judge(&game, 1, Verdict::Incorrect).is_err());
    assert_eq!(scores.score(0), Some(100));
    assert_eq!(scores.score(1), Some(0));

    let mut other_game = Engine::new(load_text(TEXT)).unwrap();
    let mut other_scores = ScoreBoard::new(2);
    to_table(&mut other_game);
    other_game.select(id).unwrap();
    to_asking(&mut other_game);
    assert_eq!(
        other_scores.judge(&other_game, 1, Verdict::Incorrect),
        Ok(-100)
    );
    other_game.advance().unwrap();
    assert!(
        other_scores
            .judge(&other_game, 0, Verdict::Correct)
            .is_err()
    );
}

#[test]
fn manual_choice_plays_second_question_first_without_losing_first() {
    let xml = TEXT.replace("</questions>", r#"<question price="200"><params><param name="question" type="content"><item>Второй вопрос?</item></param></params><right><answer>Да</answer></right></question></questions>"#);
    let mut game = Engine::new(load_text(&xml)).unwrap();
    let first = QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    };
    let second = QuestionId {
        question: 1,
        ..first
    };
    to_table(&mut game);
    assert_eq!(game.available(), [first, second]);
    game.select(second).unwrap();
    assert_eq!(game.available(), [first]);
    let mut events = Vec::new();
    for _ in 0..5 {
        events.extend(game.advance().unwrap());
    }
    assert!(
        events
            .iter()
            .any(|e| e["e"] == "OnQuestionContent" && e["content"][0]["value"] == "Второй вопрос?")
    );
    game.advance().unwrap(); // table offers only first question
    assert_eq!(game.stage(), Stage::AwaitChoice);
    assert!(game.select(second).is_err());
    game.select(first).unwrap();
    assert!(game.available().is_empty());
}

#[test]
fn refuses_non_text_or_non_classic_gameplay_instead_of_faking_success() {
    let media = TEXT
        .replace("<item>", "<item type=\"image\" isRef=\"True\">")
        .replace("Сколько будет 2 &amp; 2, если их сложить?", "test.png");
    assert!(Engine::new(load_text(&media)).is_err());
    let table = TEXT.replace("<round name=", "<round type=\"table\" name=");
    assert!(Engine::new(load_text(&table)).is_err());
}

#[test]
fn round_identity_keeps_scores_and_does_not_repeat_cells() {
    let second_round = r#"<round name="Раунд 2"><themes><theme name="Другая тема"><questions><question price="200"><params><param name="question" type="content"><item>Второй раунд?</item></param></params><right><answer>Да</answer></right></question></questions></theme></themes></round>"#;
    let xml = TEXT.replace("</rounds>", &format!("{second_round}</rounds>"));
    let mut game = Engine::new(load_text(&xml)).unwrap();
    let mut scores = ScoreBoard::new(1);
    to_table(&mut game);
    let first = QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    };
    game.select(first).unwrap();
    to_asking(&mut game);
    assert_eq!(scores.judge(&game, 0, Verdict::Correct), Ok(100));
    // Reveal, close question, end first round, announce next round/themes/table.
    for _ in 0..6 {
        game.advance().unwrap();
    }
    let second = QuestionId { round: 1, ..first };
    assert_eq!(game.stage(), Stage::AwaitChoice);
    assert_eq!(game.available(), [second]);
    assert!(game.select(first).is_err());
    game.select(second).unwrap();
    to_asking(&mut game);
    assert_eq!(scores.judge(&game, 0, Verdict::Correct), Ok(300));
    for _ in 0..4 {
        game.advance().unwrap();
    }
    assert_eq!(game.stage(), Stage::Finished);
    assert_eq!(scores.score(0), Some(300));
}

#[test]
fn explicit_video_answer_has_reference_contract_and_is_not_emitted_before_reveal() {
    let xml = TEXT.replace("</params>", r#"<param name="answer" type="content"><item type="video" isRef="true">answer.mp4</item></param></params>"#);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.start_file("Video/answer.mp4", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"reference-only fixture").unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    let mut game = Engine::new(siq::load(file).unwrap()).unwrap();
    to_table(&mut game);
    game.select(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    })
    .unwrap();
    for _ in 0..3 {
        for event in game.advance().unwrap() {
            assert!(!event.to_string().contains("answer.mp4"));
        }
    }
    let events = game.advance().unwrap();
    let expected = [
        r#"{"e":"OnAnswerStart"}"#,
        r#"{"e":"OnRightAnswer","ret":false}"#,
        r#"{"e":"OnContentStart","content":[{"type":"video","value":"answer.mp4","isRef":true,"placement":"screen","duration":0,"waitForFinish":true}]}"#,
        r#"{"e":"OnQuestionContent","content":[{"type":"video","value":"answer.mp4","isRef":true,"placement":"screen","duration":0,"waitForFinish":true}],"isLast":true}"#,
    ];
    assert_eq!(
        events
            .iter()
            .map(|event| event.to_string())
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn simultaneous_caption_batch_matches_csharp_event_batch_and_order() {
    let xml = TEXT.replace("</params>", r#"<param name="answer" type="content"><item waitForFinish="false">Answer caption</item><item type="video" isRef="true">answer.mp4</item></param></params>"#);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.start_file("Video/answer.mp4", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"reference-only fixture; actual AV separately tested")
        .unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    let mut game = Engine::new(siq::load(file).unwrap()).unwrap();
    to_table(&mut game);
    game.select(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    })
    .unwrap();
    for _ in 0..3 {
        for event in game.advance().unwrap() {
            assert!(!event.to_string().contains("Answer caption"));
            assert!(!event.to_string().contains("answer.mp4"));
        }
    }
    let events = game.advance().unwrap();
    assert_eq!(events.len(), 4);
    assert_eq!(events[1]["e"], "OnRightAnswer");
    assert_eq!(events[2]["e"], "OnContentStart");
    assert_eq!(events[3]["e"], "OnQuestionContent");
    assert_eq!(events[2]["content"], events[3]["content"]);
    assert_eq!(events[3]["content"].as_array().unwrap().len(), 2);
    assert_eq!(events[3]["content"][0]["value"], "Answer caption");
    assert_eq!(events[3]["content"][0]["waitForFinish"], false);
    assert_eq!(events[3]["content"][1]["value"], "answer.mp4");
    assert_eq!(events[3]["content"][1]["waitForFinish"], true);
    assert_eq!(events[3]["isLast"], true);
}
