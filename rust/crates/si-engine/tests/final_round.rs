use si_engine::{Engine, QuestionId, ScoreBoard, Stage, Verdict, classic_trace};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const XML: &str = include_str!("../../../fixtures/final-round/content.xml");

fn fixture(xml: &str) -> siq::Package {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    siq::load_for_legacy_host(file).unwrap()
}

fn settle(engine: &mut Engine, target: Stage) {
    for _ in 0..20 {
        if engine.stage() == target {
            return;
        }
        engine.advance().unwrap();
    }
    panic!("never reached {target:?}");
}

fn enter_final(engine: &mut Engine, scores: &mut ScoreBoard) {
    for (index, verdict) in [
        (0, Verdict::Correct),
        (1, Verdict::Correct),
        (2, Verdict::Incorrect),
    ] {
        settle(engine, Stage::AwaitChoice);
        engine
            .select(QuestionId {
                round: 0,
                theme: 0,
                question: index,
            })
            .unwrap();
        settle(engine, Stage::AwaitAnswer);
        scores.judge(engine, index, verdict).unwrap();
        engine.advance().unwrap();
        engine.advance().unwrap();
    }
    settle(engine, Stage::AwaitThemeDelete);
}

#[test]
fn final_eliminates_only_live_themes_and_selects_first_question() {
    let mut engine = Engine::new(fixture(XML)).unwrap();
    let mut scores = ScoreBoard::new(4);
    enter_final(&mut engine, &mut scores);
    assert!(engine.is_final_round());
    assert_eq!(engine.available().len(), 3);
    assert!(engine.advance().is_err());
    assert!(engine.select(engine.available()[0]).is_err());
    assert!(engine.delete_theme(3).is_err());
    assert_eq!(engine.available().len(), 3);
    engine.delete_theme(0).unwrap();
    assert!(engine.delete_theme(1).is_err());
    settle(&mut engine, Stage::AwaitThemeDelete);
    assert!(engine.delete_theme(0).is_err());
    engine.delete_theme(1).unwrap();
    assert_eq!(engine.stage(), Stage::FinalThemeSelected);
    assert!(engine.delete_theme(2).is_err());
    assert_eq!(engine.advance().unwrap()[0]["e"], "OnThemeSelected");
    assert_eq!(
        engine.current_id(),
        Some(QuestionId {
            round: 1,
            theme: 2,
            question: 0
        })
    );
    assert!(engine.available().is_empty());
    settle(&mut engine, Stage::AwaitAnswer);
    assert_eq!(engine.current_question().unwrap().right, ["Saturn"]);
    assert!(scores.judge(&engine, 0, Verdict::Correct).is_err());
    assert!(
        scores
            .settle_final(
                &engine,
                &[(0, 100, Verdict::Correct), (1, 201, Verdict::Incorrect)]
            )
            .is_err()
    );
    assert!(
        scores
            .settle_final(&engine, &[(0, 100, Verdict::Correct)])
            .is_err()
    );
    assert!(
        scores
            .settle_final(
                &engine,
                &[
                    (0, 100, Verdict::Correct),
                    (0, 100, Verdict::Correct),
                    (1, 125, Verdict::Incorrect)
                ]
            )
            .is_err()
    );
    assert!(
        scores
            .settle_final(
                &engine,
                &[
                    (0, 100, Verdict::Correct),
                    (1, 125, Verdict::Incorrect),
                    (2, 0, Verdict::Correct)
                ]
            )
            .is_err()
    );
    assert_eq!(scores.score(0), Some(100));
    assert_eq!(scores.score(1), Some(200));
    scores
        .settle_final(
            &engine,
            &[(0, 100, Verdict::Correct), (1, 125, Verdict::Incorrect)],
        )
        .unwrap();
    assert_eq!(scores.score(0), Some(200));
    assert_eq!(scores.score(1), Some(75));
    assert_eq!(scores.score(2), Some(-300));
    assert_eq!(scores.score(3), Some(0));
    assert!(scores.settle_final(&engine, &[]).is_err());
    settle(&mut engine, Stage::Finished);
    assert!(engine.current_id().is_none());
    assert!(engine.advance().is_err());
}

#[test]
fn final_reference_events_and_end_do_not_play_removed_or_second_question() {
    let trace = classic_trace(fixture(XML), "final-round.siq").unwrap();
    si_trace::compare_traces(
        include_str!("../../../fixtures/reference/final-round.Classic.jsonl"),
        &trace,
    )
    .unwrap();
    let events: Vec<serde_json::Value> = trace
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let final_start = events
        .iter()
        .position(|event| event["e"] == "ShouldPlayRoundWithRemovableThemes")
        .unwrap();
    let names: Vec<_> = events[final_start..]
        .iter()
        .map(|event| event["e"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "ShouldPlayRoundWithRemovableThemes",
            "OnRound",
            "OnThemeList",
            "AskForThemeDelete",
            "driver.deleteTheme",
            "OnThemeDeleted",
            "AskForThemeDelete",
            "driver.deleteTheme",
            "OnThemeDeleted",
            "OnThemeSelected",
            "OnQuestionType",
            "OnQuestionStart",
            "OnSetAnswerer",
            "OnContentStart",
            "OnQuestionContent",
            "OnAskAnswer",
            "OnAnswerStart",
            "OnSimpleRightAnswerStart",
            "OnContentStart",
            "OnQuestionContent",
            "OnQuestionEnd",
            "OnRoundEnd",
            "OnPackageEnd",
            "driver.end"
        ]
    );
    assert!(!trace.contains("Never play this second final question"));
    assert!(!trace.contains("Which civilization built the Colosseum"));
    assert!(trace.contains("Which planet is famous for its rings?"));
}

#[test]
fn any_final_type_plays_as_classic_final_and_unnamed_themes_are_filtered() {
    // Real packs put secret or simple questions in the final; like the
    // offline SImulator they are played as the classic final.
    let other_type = XML.replace("price=\"999\"", "price=\"999\" type=\"simple\"");
    assert!(Engine::new(fixture(&other_type)).is_ok());
    let xml = XML.replace("name=\"Nature\"", "name=\"\"");
    let mut engine = Engine::new(fixture(&xml)).unwrap();
    let mut scores = ScoreBoard::new(4);
    enter_final(&mut engine, &mut scores);
    assert_eq!(
        engine
            .available()
            .iter()
            .map(|id| id.theme)
            .collect::<Vec<_>>(),
        vec![0, 2]
    );
    assert!(engine.delete_theme(1).is_err());
    let event = engine.delete_theme(2).unwrap();
    assert_eq!(event["themeIndex"], 1); // filtered callback index
    settle(&mut engine, Stage::AwaitAnswer);
    assert_eq!(engine.current_id().unwrap().theme, 0);
    let all_unnamed = xml
        .replace("name=\"History\"", "name=\"\"")
        .replace("name=\"Astronomy\"", "name=\"\"");
    assert!(Engine::new(fixture(&all_unnamed)).is_err());
}

#[test]
fn exact_one_point_qualifies_and_zero_wager_tie_is_preserved() {
    let xml = XML
        .replace("price=\"100\"", "price=\"1\"")
        .replace("price=\"200\"", "price=\"1\"");
    let mut engine = Engine::new(fixture(&xml)).unwrap();
    let mut scores = ScoreBoard::new(4);
    enter_final(&mut engine, &mut scores);
    engine.delete_theme(0).unwrap();
    settle(&mut engine, Stage::AwaitThemeDelete);
    engine.delete_theme(1).unwrap();
    settle(&mut engine, Stage::AwaitAnswer);
    assert_eq!(scores.score(0), Some(1));
    assert_eq!(scores.score(1), Some(1));
    scores
        .settle_final(
            &engine,
            &[(0, 0, Verdict::Correct), (1, 0, Verdict::Incorrect)],
        )
        .unwrap();
    assert_eq!(scores.score(0), Some(1));
    assert_eq!(scores.score(1), Some(1));
}
