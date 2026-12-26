use si_engine::{QuestionId, Verdict};
use si_host::{AudienceContent, Command, Host, Screen};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn host(completion: &str) -> Host {
    let xml = format!(
        r#"<package name="Special" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds><round name="Round"><themes><theme name="Rules"><questions>
    <question price="100"><params><param name="question" type="content"><item>Simple prompt</item></param></params><right><answer>Simple answer</answer></right></question>
    <question price="200" type="noRisk"><params><param name="question" type="content"><item>Private noRisk prompt</item></param></params><right><answer>NoRisk answer</answer></right></question>
    <question price="300" type="forAll"><params><param name="question" type="content"><item>ForAll prompt</item></param>{completion}</params><right><answer>ForAll answer</answer></right></question>
    </questions></theme></themes></round></rounds></package>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    Host::with_players(siq::load(file).unwrap(), vec!["Alice".into(), "Bob".into()]).unwrap()
}

fn choose(host: &mut Host, question: usize) {
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question,
    }))
    .unwrap();
}

#[test]
fn no_risk_uses_chooser_and_double_price_with_zero_penalty() {
    let mut host = host("");
    choose(&mut host, 0);
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    assert_eq!(host.chooser(), 1);
    host.apply(Command::Table).unwrap();
    choose(&mut host, 1);
    assert_eq!(host.screen(), Screen::SpecialSetup);
    assert!(matches!(
        host.audience(),
        AudienceContent::SpecialSetup {
            title: "No risk",
            ..
        }
    ));
    assert!(host.expected_answer().is_none());
    assert!(host.prompt().is_none());
    assert!(!host.question_uses_buzzer());
    assert!(host.apply(Command::Judge(1, Verdict::Correct)).is_err());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(host.price(), Some(400));
    assert!(matches!(
        host.audience(),
        AudienceContent::Question { price: 400, .. }
    ));
    assert_eq!(host.expected_answer(), Some("NoRisk answer"));
    assert!(host.answer().is_none());
    assert!(!host.question_uses_buzzer());
    assert!(!host.can_judge(0));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
    assert_eq!(host.score(1), Some(100));
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.answer(), Some("NoRisk answer"));
    host.apply(Command::Table).unwrap();
    assert!(host.special_session().is_none());
}

#[test]
fn no_risk_correct_doubles_face_value() {
    let mut host = host("");
    host.apply(Command::SetChooser(1)).unwrap();
    choose(&mut host, 1);
    host.apply(Command::Next).unwrap();
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    assert_eq!(host.score(1), Some(400));
    assert_eq!(host.score(0), Some(0));
}

#[test]
fn all_players_get_independent_verdict_and_reveal_only_after_all() {
    let mut host = host("");
    choose(&mut host, 2);
    host.apply(Command::Next).unwrap();
    assert!(host.can_judge(0) && host.can_judge(1));
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(host.score(0), Some(300));
    assert!(!host.can_judge(0));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert!(host.answer().is_none());
    host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
    assert_eq!(host.score(1), Some(-300));
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.answer(), Some("ForAll answer"));
}

#[test]
fn all_players_first_correct_and_explicit_pass_are_deterministic() {
    let mut host = host(r#"<param name="completionMode">firstCorrect</param>"#);
    choose(&mut host, 2);
    host.apply(Command::Next).unwrap();
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.score(0), Some(0));
    assert_eq!(host.score(1), Some(300));
    host.apply(Command::Table).unwrap();
    choose(&mut host, 1);
    host.apply(Command::Next).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.score(1), Some(300));
}
