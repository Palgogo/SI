use si_engine::{QuestionId, Verdict};
use si_host::{AudienceContent, Command, Host, Screen};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn fixture() -> siq::Package {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(include_bytes!("../../../fixtures/final-round/content.xml"))
        .unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    siq::load(file).unwrap()
}
fn to_final(scored: bool) -> Host {
    let mut host = Host::with_players(
        fixture(),
        vec!["Alice".into(), "Bob".into(), "Carol".into(), "Dave".into()],
    )
    .unwrap();
    for (question, verdict) in [
        (0, Verdict::Correct),
        (1, Verdict::Correct),
        (2, Verdict::Incorrect),
    ] {
        host.apply(Command::Choose(QuestionId {
            round: 0,
            theme: 0,
            question,
        }))
        .unwrap();
        host.apply(if scored {
            Command::Judge(question, verdict)
        } else {
            Command::Next
        })
        .unwrap();
        host.apply(Command::Table).unwrap();
    }
    assert_eq!(host.screen(), Screen::FinalThemes);
    assert!(matches!(
        host.audience(),
        AudienceContent::FinalThemes { .. }
    ));
    host
}
fn to_wagers(scored: bool) -> Host {
    let mut host = to_final(scored);
    host.apply(Command::DeleteFinalTheme(0)).unwrap();
    assert!(host.apply(Command::DeleteFinalTheme(0)).is_err());
    host.apply(Command::DeleteFinalTheme(1)).unwrap();
    assert_eq!(host.screen(), Screen::FinalWagers);
    assert_eq!(
        host.audience(),
        AudienceContent::FinalWagers { theme: "Astronomy" }
    );
    assert!(host.prompt().is_none());
    assert!(host.expected_answer().is_none());
    assert!(host.media_ref().is_none());
    host
}
#[test]
fn wagers_verdicts_hidden_until_one_atomic_reveal() {
    let mut host = to_wagers(true);
    assert_eq!(host.final_player(0).unwrap().maximum, 100);
    assert_eq!(host.final_player(1).unwrap().maximum, 200);
    assert!(host.final_player(2).is_none());
    assert!(host.final_player(3).is_none());
    assert!(host.apply(Command::FinalWager(0, -1)).is_err());
    assert!(host.apply(Command::FinalWager(0, 101)).is_err());
    assert!(host.apply(Command::FinalWager(2, 0)).is_err());
    assert!(
        host.apply(Command::FinalJudge(0, Verdict::Correct))
            .is_err()
    );
    host.apply(Command::FinalWager(0, 100)).unwrap();
    host.apply(Command::FinalWager(1, 125)).unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::FinalWagers { theme: "Astronomy" }
    );
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert!(!host.uses_buttons());
    assert_eq!(host.expected_answer(), Some("Saturn"));
    assert_eq!(host.answer(), None);
    assert_eq!(
        host.audience(),
        AudienceContent::Question {
            theme: "Astronomy",
            price: 0,
            text: "Which planet is famous for its rings?"
        }
    );
    assert!(host.apply(Command::FinalWager(0, 0)).is_err());
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert!(host.apply(Command::Next).is_err());
    host.apply(Command::FinalJudge(0, Verdict::Incorrect))
        .unwrap();
    host.apply(Command::FinalJudge(0, Verdict::Correct))
        .unwrap();
    assert!(
        host.apply(Command::FinalJudge(2, Verdict::Correct))
            .is_err()
    );
    assert!(host.apply(Command::Next).is_err());
    host.apply(Command::FinalJudge(1, Verdict::Incorrect))
        .unwrap();
    assert!(host.final_ready());
    assert_eq!(host.score(0), Some(100));
    assert_eq!(host.score(1), Some(200));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.answer(), Some("Saturn"));
    assert_eq!(host.score(0), Some(200));
    assert_eq!(host.score(1), Some(75));
    assert_eq!(host.score(2), Some(-300));
    assert_eq!(host.score(3), Some(0));
    assert!(
        host.apply(Command::FinalJudge(0, Verdict::Correct))
            .is_err()
    );
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert_eq!(host.audience(), AudienceContent::Finished);
    assert!(host.expected_answer().is_none());
    assert_eq!(host.score(1), Some(75));
}
#[test]
fn all_nonpositive_scores_allow_unscored_final_like_offline_reference() {
    let mut host = to_wagers(false);
    for index in 0..4 {
        assert!(host.final_player(index).is_none());
    }
    host.apply(Command::Next).unwrap();
    assert!(host.final_ready());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.answer(), Some("Saturn"));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    for index in 0..4 {
        assert_eq!(host.score(index), Some(0));
    }
}
#[test]
fn random_elimination_removes_exactly_one_theme_without_opening_question() {
    let mut host = to_final(false);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::FinalThemes);
    assert_eq!(host.available().len(), 2);
    assert!(host.prompt().is_none());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::FinalWagers);
    assert!(host.expected_answer().is_none());
}

#[test]
fn one_theme_final_keeps_photo_answer_private_until_reveal() {
    let source = include_str!("../../../fixtures/final-round/content.xml");
    let first = source.find("<theme name=\"History\">").unwrap();
    let last = source.find("<theme name=\"Astronomy\">").unwrap();
    let xml = format!("{}{}", &source[..first], &source[last..]).replace(
        "Which planet is famous for its rings?</item></param></params>",
        "Which planet is famous for its rings?</item></param><param name=\"answer\" type=\"content\"><item type=\"image\" isRef=\"true\">saturn.jpg</item></param></params>",
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.start_file("Images/saturn.jpg", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(include_bytes!("../../../fixtures/photo-quiz/saturn.jpg"))
        .unwrap();
    let mut archive = zip.finish().unwrap();
    archive.set_position(0);
    let package = siq::load(&mut archive).unwrap();
    let assets = siq::read_image_assets(&mut archive, &package).unwrap();
    let mut host = Host::with_image_assets(package, vec!["Solo".into()], assets).unwrap();
    for _ in 0..3 {
        host.apply(Command::Next).unwrap();
        host.apply(Command::Next).unwrap();
        host.apply(Command::Table).unwrap();
    }
    assert_eq!(host.screen(), Screen::FinalWagers);
    assert!(host.current_image().is_none());
    assert_eq!(
        host.audience(),
        AudienceContent::FinalWagers { theme: "Astronomy" }
    );
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert!(host.current_image().is_none());
    assert_eq!(host.expected_answer(), Some("Saturn"));
    host.apply(Command::Next).unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::ImageAnswer {
            theme: "Astronomy",
            price: 0,
            reference: "saturn.jpg"
        }
    );
    assert!(host.current_image().is_some());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert!(host.current_image().is_none());
    assert!(host.final_player(0).is_none());
}

#[test]
fn special_round_scores_flow_into_multi_batch_final_and_reveal_atomically() {
    let xml = r#"<package name="Integrated game" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds>
    <round name="Round"><themes><theme name="Rules"><questions><question price="100" type="noRisk"><params><param name="question" type="content"><item>Warmup</item></param></params><right><answer>Warmup answer</answer></right></question></questions></theme></themes></round>
    <round name="Final" type="final"><themes><theme name="Final theme"><questions><question price="0"><params><param name="question" type="content"><item>Final clue one</item><item>Final clue two</item></param><param name="answer" type="content"><item>Answer part one</item><item>Answer part two</item></param></params><right><answer>Canonical final</answer></right></question></questions></theme></themes></round>
    </rounds></package>"#;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    let mut host =
        Host::with_players(siq::load(file).unwrap(), vec!["Alice".into(), "Bob".into()]).unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert_eq!(host.screen(), Screen::SpecialSetup);
    host.apply(Command::Next).unwrap();
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.score(0), Some(200));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::FinalWagers);
    assert!(host.special_session().is_none());
    assert!(host.prompt().is_none() && host.expected_answer().is_none());
    host.apply(Command::FinalWager(0, 125)).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(host.prompt(), Some("Final clue one"));
    assert!(!host.answering() && !host.uses_buttons());
    assert!(
        host.apply(Command::FinalJudge(0, Verdict::Correct))
            .is_err()
    );
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("Final clue two"));
    assert!(host.answering());
    assert!(!host.can_judge(0) && !host.uses_buttons());
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::FinalJudge(0, Verdict::Correct))
        .unwrap();
    assert_eq!(host.score(0), Some(200));
    assert!(host.answer().is_none());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.score(0), Some(325));
    assert!(matches!(
        host.audience(),
        AudienceContent::Answer {
            text: "Answer part one",
            ..
        }
    ));
    assert!(host.apply(Command::Table).is_err());
    host.apply(Command::Next).unwrap();
    assert!(matches!(
        host.audience(),
        AudienceContent::Answer {
            text: "Answer part two",
            ..
        }
    ));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert_eq!(host.score(0), Some(325));
}
