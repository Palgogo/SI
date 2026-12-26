use si_engine::{QuestionId, Verdict};
use si_host::{Command, Host, Screen};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn fixture() -> siq::Package {
    let xml = include_str!("../../../fixtures/host-text/content.xml");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    siq::load(file).unwrap()
}
fn id(round: usize, theme: usize, question: usize) -> QuestionId {
    QuestionId {
        round,
        theme,
        question,
    }
}
#[test]
fn starts_at_table_with_all_three_first_round_cells_and_no_answer() {
    let host = Host::new(fixture()).unwrap();
    assert_eq!(host.screen(), Screen::Table);
    assert_eq!(host.available(), [id(0, 0, 0), id(0, 0, 1), id(0, 1, 0)]);
    assert_eq!(host.answer(), None);
    assert_eq!(host.expected_answer(), None);
}
#[test]
fn manual_cell_selection_is_immediate_and_reveal_is_one_click() {
    let mut host = Host::new(fixture()).unwrap();
    host.apply(Command::Choose(id(0, 0, 1))).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(host.prompt(), Some("What is 7 times 8?"));
    assert_eq!(host.expected_answer(), Some("56"));
    assert_eq!(host.answer(), None);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.answer(), Some("56"));
    assert_eq!(host.expected_answer(), Some("56"));
    host.apply(Command::Table).unwrap();
    assert_eq!(host.expected_answer(), None);
    host.apply(Command::Choose(id(0, 1, 0))).unwrap();
    assert_eq!(host.expected_answer(), Some("Mercury"));
    assert_eq!(host.answer(), None);
}
#[test]
fn one_next_after_reveal_opens_another_question_without_reusing_cell() {
    let mut host = Host::new(fixture()).unwrap();
    for _ in 0..50 {
        assert_eq!(host.screen(), Screen::Table);
        host.apply(Command::Next).unwrap();
        let original = host.current_id().unwrap();
        host.apply(Command::Next).unwrap();
        host.apply(Command::Next).unwrap();
        assert_eq!(host.screen(), Screen::Question);
        assert_ne!(host.current_id(), Some(original));
        host = Host::new(fixture()).unwrap();
    }
}
#[test]
fn one_verdict_awards_points_and_reveals_answer_no_double_scoring() {
    let mut host = Host::new(fixture()).unwrap();
    host.apply(Command::Choose(id(0, 0, 1))).unwrap();
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.score(0), Some(200));
    assert_eq!(host.screen(), Screen::Reveal);
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert_eq!(host.score(0), Some(200));
}
#[test]
fn negative_score_persists_into_next_round() {
    let mut host = Host::new(fixture()).unwrap();
    for cell in [id(0, 0, 0), id(0, 0, 1), id(0, 1, 0)] {
        host.apply(Command::Choose(cell)).unwrap();
        host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
        host.apply(Command::Table).unwrap();
    }
    assert_eq!(host.screen(), Screen::Table);
    assert_eq!(host.available(), [id(1, 0, 0)]);
    assert_eq!(host.score(1), Some(-400));
}
#[test]
fn invalid_or_stale_input_cannot_consume_questions() {
    let mut host = Host::new(fixture()).unwrap();
    assert!(host.apply(Command::Choose(id(1, 0, 0))).is_err());
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Choose(id(0, 0, 0))).unwrap();
    assert!(host.apply(Command::Choose(id(0, 0, 1))).is_err());
    assert!(host.apply(Command::Judge(99, Verdict::Correct)).is_err());
    assert_eq!(host.screen(), Screen::Question);
    host.apply(Command::Next).unwrap();
    host.apply(Command::Table).unwrap();
    assert!(host.apply(Command::Choose(id(0, 0, 0))).is_err());
    assert_eq!(host.available().len(), 2);
}
#[test]
fn rapid_progress_consumes_each_question_once_then_finishes() {
    let mut host = Host::new(fixture()).unwrap();
    let mut visited = std::collections::BTreeSet::new();
    for _ in 0..4 {
        host.apply(Command::Next).unwrap();
        assert_eq!(host.screen(), Screen::Question);
        assert!(visited.insert(host.current_id().unwrap()));
        host.apply(Command::Next).unwrap();
        assert_eq!(host.screen(), Screen::Reveal);
        host.apply(Command::Table).unwrap();
    }
    assert_eq!(host.screen(), Screen::Finished);
    assert!(host.apply(Command::Next).is_err());
    assert_eq!(visited.len(), 4);
}

#[test]
fn next_crosses_round_boundary_and_final_reveal_finishes_without_extra_clicks() {
    let mut host = Host::new(fixture()).unwrap();
    host.apply(Command::Next).unwrap();
    for _ in 0..3 {
        assert_eq!(host.current_id().unwrap().round, 0);
        host.apply(Command::Next).unwrap();
        host.apply(Command::Next).unwrap();
        assert_eq!(host.screen(), Screen::Question);
    }
    assert_eq!(host.current_id(), Some(id(1, 0, 0)));
    assert_eq!(host.round().name, "Round 2");
    assert_eq!(host.prompt(), Some("Как по-польски «спасибо»?"));
    assert_eq!(host.expected_answer(), Some("Dziękuję"));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.answer(), Some("Dziękuję"));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert_eq!(host.prompt(), None);
    assert_eq!(host.answer(), None);
    assert_eq!(host.expected_answer(), None);
}

#[test]
fn revealing_without_a_verdict_does_not_change_scores() {
    let mut host = Host::new(fixture()).unwrap();
    host.apply(Command::Choose(id(0, 0, 0))).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(host.score(0), Some(0));
    assert_eq!(host.score(1), Some(0));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.score(0), Some(0));
}

#[test]
fn presenter_rejects_unsupported_media_pack() {
    let package = siq::load(Cursor::new(include_bytes!(
        "../../../../test/Common/SIPackages.Tests/test.siq"
    )))
    .unwrap();
    assert!(Host::new(package).is_err());
}

#[test]
fn long_prompt_is_not_truncated_by_presenter() {
    let mut package = fixture();
    let long = "Длинный вопрос, zawierający znaki. ".repeat(100);
    package.rounds[0].themes[0].questions[0].parameters[0]
        .content
        .as_mut()
        .unwrap()[0]
        .value = long.clone();
    let mut host = Host::new(package).unwrap();
    host.apply(Command::Choose(id(0, 0, 0))).unwrap();
    assert_eq!(host.prompt(), Some(long.as_str()));
}

#[test]
fn audience_never_contains_unrevealed_answer_or_host_controls() {
    use si_host::AudienceContent;
    let mut host = Host::new(fixture()).unwrap();
    assert!(matches!(host.audience(), AudienceContent::Table { .. }));
    host.apply(Command::Choose(id(0, 0, 1))).unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::Question {
            theme: "Math",
            price: 200,
            text: "What is 7 times 8?"
        }
    );
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::Answer {
            theme: "Math",
            price: 200,
            text: "56"
        }
    );
    host.apply(Command::Table).unwrap();
    let AudienceContent::Table { available, .. } = host.audience() else {
        panic!("table expected");
    };
    assert!(!available.contains(&id(0, 0, 1)));
}
#[test]
fn named_ten_players_can_score_and_are_visible_to_the_audience() {
    let names = [
        "Аня",
        "Борис",
        "Вера",
        "Глеб",
        "Даша",
        "Егор",
        "Женя",
        "Зоя",
        "Игорь",
        "Катя",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut host = Host::with_players(fixture(), names.clone()).unwrap();
    assert_eq!(host.players(), names);
    assert_eq!(host.score(9), Some(0));
    host.apply(Command::Choose(id(0, 0, 1))).unwrap();
    host.apply(Command::Judge(9, Verdict::Correct)).unwrap();
    assert_eq!(host.score(9), Some(200));
    assert_eq!(host.score(0), Some(0));
    assert_eq!(host.score(10), None);
}
#[test]
fn rejects_empty_or_excessive_player_names() {
    for names in [vec![], vec![" ".into()], vec!["X".into(); 11]] {
        assert!(Host::with_players(fixture(), names).is_err());
    }
}
#[test]
fn audience_after_game_has_no_stale_question_or_answer() {
    use si_host::AudienceContent;
    let mut host = Host::new(fixture()).unwrap();
    for _ in 0..4 {
        host.apply(Command::Next).unwrap();
        host.apply(Command::Next).unwrap();
        host.apply(Command::Table).unwrap();
    }
    assert_eq!(host.audience(), AudienceContent::Finished);
}
