use image::{DynamicImage, ImageOutputFormat, Rgba, RgbaImage};
use si_engine::{QuestionId, Verdict};
use si_host::{AudienceContent, Command, Host, OptionState, Screen, ScreenVisual};
use std::io::{Cursor, Write};
use std::time::Duration;
use zip::{ZipWriter, write::SimpleFileOptions};

const SELECT: &str = r#"<param name="answerType">select</param>
<param name="answerOptions" type="group">
  <param name="A" type="content"><item>Alpha</item></param>
  <param name="B" type="content"><item>Beta</item></param>
</param>"#;
const POINT: &str = r#"<param name="answerType">point</param>
<param name="answerDeviation">0.05</param><param name="answerDuration">15</param>"#;

fn question(price: i32, kind: &str, content: &str, extras: &str, right: &str) -> String {
    format!(
        r#"<question price="{price}" type="{kind}"><params><param name="question" type="content">{content}</param>{extras}</params><right><answer>{right}</answer></right></question>"#
    )
}

fn package(rounds: &str, picture: bool) -> Result<Host, String> {
    let source = format!(
        r#"<package name="Typed answers" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds>{rounds}</rounds></package>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(source.as_bytes()).unwrap();
    if picture {
        zip.start_file("Images/map.png", SimpleFileOptions::default())
            .unwrap();
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(120, 80, Rgba([30, 40, 100, 255])))
            .write_to(&mut bytes, ImageOutputFormat::Png)
            .unwrap();
        zip.write_all(bytes.get_ref()).unwrap();
    }
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    let parsed = siq::load(&mut file)?;
    let assets = siq::read_image_assets(file, &parsed)?;
    Host::with_image_assets(parsed, vec!["Alice".into(), "Bob".into()], assets)
}

fn round(questions: &str, final_round: bool) -> String {
    format!(
        r#"<round name="Round"{}><themes><theme name="Theme"><questions>{questions}</questions></theme></themes></round>"#,
        if final_round { r#" type="final""# } else { "" }
    )
}

fn id(question: usize) -> QuestionId {
    QuestionId {
        round: 0,
        theme: 0,
        question,
    }
}

fn states(host: &Host) -> Vec<OptionState> {
    host.answer_options()
        .unwrap()
        .iter()
        .map(|card| card.state)
        .collect()
}

#[test]
fn raw_select_cards_appear_only_at_asking_and_keep_the_canonical_letter_private() {
    let q = question(
        100,
        "simple",
        "<item>First clue</item><item>Choose the option</item>",
        SELECT,
        "A",
    );
    let mut host = package(&round(&q, false), false).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    assert_eq!(host.expected_answer(), Some("A"));
    assert_eq!(host.answer(), None);
    assert_eq!(host.prompt(), Some("First clue"));
    assert!(host.answer_options().is_none());
    assert!(host.apply(Command::SelectOption(0)).is_err());

    host.apply(Command::Next).unwrap();
    assert!(host.answering());
    assert_eq!(host.prompt(), Some("Choose the option"));
    let cards = host.answer_options().unwrap();
    assert_eq!(cards[0].label, "A");
    assert_eq!(cards[0].content, ScreenVisual::Text("Alpha"));
    assert_eq!(cards[1].content, ScreenVisual::Text("Beta"));
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    assert!(host.can_select_option());

    host.apply(Command::SelectOption(1)).unwrap();
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Active]);
    host.apply(Command::SelectOption(1)).unwrap();
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    host.apply(Command::SelectOption(1)).unwrap();
    host.apply(Command::Judge(0, Verdict::Incorrect)).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(states(&host), [OptionState::Correct, OptionState::Wrong]);
    assert_eq!(host.score(0), Some(-100));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert!(host.apply(Command::SelectOption(0)).is_err());
    assert_eq!(
        host.audience(),
        AudienceContent::Answer {
            theme: "Theme",
            price: 100,
            text: "Choose the option"
        }
    );
    host.apply(Command::Table).unwrap();
    assert!(host.answer_options().is_none());
}

#[test]
fn all_players_can_be_judged_independently_without_revealing_the_correct_option_early() {
    let q = question(200, "forAll", "<item>Which one?</item>", SELECT, "A");
    let mut host = package(&round(&q, false), false).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    host.apply(Command::Next).unwrap();
    assert!(host.answering());
    host.apply(Command::SelectOption(1)).unwrap();
    host.apply(Command::Judge(0, Verdict::Incorrect)).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Wrong]);
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert!(host.apply(Command::SelectOption(1)).is_err());
    host.apply(Command::SelectOption(0)).unwrap();
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(states(&host), [OptionState::Correct, OptionState::Wrong]);
    assert_eq!(host.score(0), Some(-200));
    assert_eq!(host.score(1), Some(200));
}

#[test]
fn final_select_answers_stay_private_until_atomic_reveal() {
    let normal = question(100, "simple", "<item>Warmup</item>", "", "Warm");
    // Authored final type/price are retained in the source; final play
    // deliberately uses hidden individual wagers, not the authored noRisk.
    let final_q = question(999, "noRisk", "<item>Final</item>", SELECT, "B");
    let mut host = package(&(round(&normal, false) + &round(&final_q, true)), false).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    host.apply(Command::Table).unwrap();
    assert_eq!(host.screen(), Screen::FinalWagers);
    host.apply(Command::FinalWager(0, 40)).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    assert!(!host.can_select_option());
    assert!(host.apply(Command::SelectOption(1)).is_err());
    host.apply(Command::FinalJudge(0, Verdict::Correct))
        .unwrap();
    assert_eq!(host.score(0), Some(100));
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.score(0), Some(140));
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Correct]);
}

#[test]
fn point_target_is_marked_on_the_original_image_only_after_the_manual_verdict() {
    let q = question(
        100,
        "simple",
        r#"<item type="image" isRef="true" waitForFinish="false" duration="00:00:05">map.png</item><item>Find the point.</item>"#,
        POINT,
        "0.5,0.5,1.5",
    );
    let mut host = package(&round(&q, false), true).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    assert!(host.is_point_question());
    assert_eq!(
        host.authored_answer_duration(),
        Some(Duration::from_secs(15))
    );
    assert_eq!(
        host.authored_content_duration(),
        Some(Duration::from_secs(5))
    );
    assert!(host.point_reveal_image().is_none());
    let original = host.current_image().unwrap().clone();
    let private = host.moderator_point_target().unwrap().clone();
    assert_ne!(private, original);
    assert_eq!(host.current_image(), Some(&original));
    assert!(host.point_reveal_image().is_none());
    assert_eq!(host.answer(), None);
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    let reveal = host.point_reveal_image().unwrap();
    assert_ne!(reveal, &original);
    assert_eq!(reveal, &private);
    assert_eq!(host.current_image(), Some(&original));
    assert_eq!(host.point_reveal_image(), Some(reveal));
    assert!(matches!(
        host.audience(),
        AudienceContent::CaptionImage { revealed: true, .. }
    ));
    host.apply(Command::Table).unwrap();
    assert!(host.point_reveal_image().is_none());
}

#[test]
fn separate_showman_replic_preserves_previous_static_picture_and_no_media_replays() {
    let q = question(
        100,
        "simple",
        r#"<item type="image" isRef="true" duration="00:00:05">map.png</item><item placement="replic">Read this aloud.</item>"#,
        "",
        "Done",
    );
    let mut host = package(&round(&q, false), true).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    assert_eq!(
        host.authored_content_duration(),
        Some(Duration::from_secs(5))
    );
    assert!(!host.answering());
    assert!(host.replic_text().is_none());
    let original = host.current_image().unwrap().clone();
    host.apply(Command::Next).unwrap();
    assert!(host.answering());
    assert_eq!(host.replic_text(), Some("Read this aloud."));
    assert_eq!(host.replic_overlay(), Some("Read this aloud."));
    assert_eq!(host.current_image(), Some(&original));
    assert_eq!(host.media_ref(), None);
    assert_eq!(host.authored_content_duration(), None);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.replic_text(), None);
}

#[test]
fn malformed_typed_answers_never_silently_change_to_ordinary_text() {
    let wrong = question(100, "simple", "<item>Choose</item>", SELECT, "absent");
    assert!(package(&round(&wrong, false), false).is_err());
    let missing_map = question(100, "simple", "<item>No map</item>", POINT, "0.5,0.5");
    assert!(package(&round(&missing_map, false), false).is_err());
    let bad_coordinate = question(
        100,
        "simple",
        r#"<item type="image" isRef="true">map.png</item>"#,
        POINT,
        "NaN,0.5",
    );
    assert!(package(&round(&bad_coordinate, false), true).is_err());
    let unsupported = question(
        100,
        "simple",
        "<item>Unknown</item>",
        r#"<param name="answerType">client</param>"#,
        "A",
    );
    assert!(package(&round(&unsupported, false), false).is_err());
}

#[test]
fn ordinary_hidden_stake_select_does_not_broadcast_private_answer_choices() {
    let q1 = question(100, "simple", "<item>First</item>", "", "Good");
    let q2 = question(100, "simple", "<item>Second</item>", "", "Good");
    let q3 = question(300, "stakeAll", "<item>Private options</item>", SELECT, "B");
    let mut host = package(&round(&(q1 + &q2 + &q3), false), false).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    host.apply(Command::Table).unwrap();
    host.apply(Command::Choose(id(1))).unwrap();
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    host.apply(Command::Table).unwrap();
    host.apply(Command::Choose(id(2))).unwrap();
    host.apply(Command::SpecialAdjust(40)).unwrap();
    host.apply(Command::SpecialConfirm).unwrap();
    host.apply(Command::SpecialAdjust(20)).unwrap();
    host.apply(Command::SpecialConfirm).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    assert!(!host.can_select_option());
    assert!(host.apply(Command::SelectOption(1)).is_err());
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Normal]);
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
    assert_eq!(host.score(0), Some(140));
    assert_eq!(host.score(1), Some(80));
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Correct]);
}

#[test]
fn image_option_is_available_only_when_options_are_visible() {
    let select = SELECT.replace(
        "<item>Beta</item>",
        r#"<item type="image" isRef="true">map.png</item>"#,
    );
    let q = question(
        100,
        "simple",
        "<item>First clue</item><item>Choose image or text</item>",
        &select,
        "B",
    );
    let mut host = package(&round(&q, false), true).unwrap();
    host.apply(Command::Choose(id(0))).unwrap();
    assert!(host.answer_options().is_none());
    host.apply(Command::Next).unwrap();
    let options = host.answer_options().unwrap();
    assert_eq!(options[1].content, ScreenVisual::Image("map.png"));
    assert!(host.image_handle("map.png").is_some());
    host.release_images();
    assert_eq!(host.decoded_images(), 1);
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(states(&host), [OptionState::Normal, OptionState::Correct]);
    host.apply(Command::Table).unwrap();
    host.release_images();
    assert_eq!(host.decoded_images(), 0);
}
