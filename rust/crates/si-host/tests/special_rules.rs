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

fn auction_host() -> Host {
    let xml = r#"<package name="Auctions" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds><round name="Round"><themes><theme name="Rules"><questions>
    <question price="500"><params><param name="question" type="content"><item>Warmup</item></param></params><right><answer>A</answer></right></question>
    <question price="400"><params><param name="question" type="content"><item>Warmup</item></param></params><right><answer>B</answer></right></question>
    <question price="800"><params><param name="question" type="content"><item>Warmup</item></param></params><right><answer>C</answer></right></question>
    <question price="100" type="stake"><params><param name="question" type="content"><item>Auction prompt</item></param></params><right><answer>Auction answer</answer></right></question>
    <question price="200" type="stakeAll"><params><param name="question" type="content"><item>Hidden prompt</item></param></params><right><answer>Hidden answer</answer></right></question>
    </questions></theme></themes></round></rounds></package>"#;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    Host::with_players(
        siq::load(file).unwrap(),
        vec!["Alice".into(), "Bob".into(), "Cara".into()],
    )
    .unwrap()
}

fn seed(host: &mut Host) {
    for i in 0..3 {
        choose(host, i);
        host.apply(Command::Judge(i, Verdict::Correct)).unwrap();
        host.apply(Command::Table).unwrap();
    }
    host.apply(Command::SetChooser(0)).unwrap();
}

#[test]
fn auction_follows_ascending_eligible_order_raise_and_all_in_forcing() {
    let mut host = auction_host();
    seed(&mut host);
    choose(&mut host, 3);
    assert_eq!(host.screen(), Screen::SpecialSetup);
    assert!(host.expected_answer().is_none());
    assert!(host.apply(Command::Next).is_err());
    assert!(host.apply(Command::SpecialPass).is_err());
    let session = host.special_session().unwrap();
    let input = session.stake_input().unwrap();
    assert_eq!(
        (input.player, input.minimum, input.maximum, input.value),
        (0, 100, 500, 100)
    );
    host.apply(Command::SpecialAdjust(100)).unwrap();
    host.apply(Command::SpecialAdjust(100)).unwrap();
    host.apply(Command::SpecialConfirm).unwrap();
    let input = host.special_session().unwrap().stake_input().unwrap();
    assert_eq!((input.player, input.minimum, input.maximum), (1, 400, 400));
    host.apply(Command::SpecialConfirm).unwrap();
    let input = host.special_session().unwrap().stake_input().unwrap();
    assert_eq!((input.player, input.minimum, input.maximum), (2, 800, 800));
    host.apply(Command::SpecialConfirm).unwrap();
    assert!(host.special_session().unwrap().stake_input().is_none());
    assert_eq!(host.special_session().unwrap().auction_winner(), Some(2));
    host.apply(Command::Next).unwrap();
    assert!(host.can_judge(2) && !host.can_judge(0));
    assert_eq!(host.chooser(), 2);
    assert_eq!(host.price(), Some(800));
    host.apply(Command::Judge(2, Verdict::Correct)).unwrap();
    assert_eq!(host.score(2), Some(1600));
    assert_eq!(host.screen(), Screen::Reveal);
}

#[test]
fn auction_passes_leave_last_bidder_and_unopposed_chooser_gets_nominal() {
    let mut host = auction_host();
    seed(&mut host);
    choose(&mut host, 3);
    host.apply(Command::SpecialConfirm).unwrap();
    host.apply(Command::SpecialPass).unwrap();
    host.apply(Command::SpecialPass).unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(host.price(), Some(100));
    assert!(host.can_judge(0) && !host.can_judge(1));
    host.apply(Command::Judge(0, Verdict::Incorrect)).unwrap();
    assert_eq!(host.score(0), Some(400));

    let mut zero = auction_host();
    choose(&mut zero, 3);
    assert!(zero.special_session().unwrap().stake_input().is_none());
    zero.apply(Command::Next).unwrap();
    zero.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(zero.score(0), Some(100));
}

#[test]
fn hidden_individual_wagers_are_private_and_apply_to_each_verdict_only() {
    let mut host = auction_host();
    seed(&mut host);
    choose(&mut host, 4);
    let s = host.special_session().unwrap();
    assert_eq!(s.stake_input().unwrap().player, 0);
    host.apply(Command::SpecialAdjust(200)).unwrap();
    let public = format!("{:?}", host.audience());
    assert!(
        !public.contains("200") && !public.contains("Alice") && !public.contains("Hidden prompt")
    );
    assert!(host.apply(Command::Next).is_err());
    host.apply(Command::SpecialConfirm).unwrap();
    host.apply(Command::SpecialMaximum).unwrap();
    host.apply(Command::SpecialConfirm).unwrap();
    host.apply(Command::SpecialPass).unwrap(); // Cara's zero wager
    assert_eq!(host.special_session().unwrap().private_wager(0), Some(200));
    assert_eq!(host.special_session().unwrap().private_wager(1), Some(400));
    assert_eq!(host.special_session().unwrap().private_wager(2), Some(0));
    host.apply(Command::Next).unwrap();
    assert!(!host.question_uses_buzzer());
    host.apply(Command::Judge(0, Verdict::Incorrect)).unwrap();
    assert_eq!(host.score(0), Some(300));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    assert_eq!(host.score(1), Some(800));
    assert_eq!(host.screen(), Screen::Question);
    assert_eq!(host.chooser(), 0);
    host.apply(Command::Judge(2, Verdict::Correct)).unwrap();
    assert_eq!(host.score(2), Some(800));
    assert_eq!(host.screen(), Screen::Reveal);
}

fn secret_host(players: Vec<String>) -> Result<Host, String> {
    let xml = r#"<package name="Secrets" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds><round name="Round"><themes><theme name="Rules"><questions>
    <question price="100" type="secret"><params><param name="question" type="content"><item>Secret prompt</item></param><param name="selectionMode">exceptCurrent</param><param name="price" type="numberSet"><numberSet minimum="125" maximum="225" step="25"/></param><param name="theme">Hidden theme</param></params><right><answer>Secret answer</answer></right></question>
    <question price="500" type="secretPublicPrice"><params><param name="question" type="content"><item>Public price prompt</item></param><param name="selectionMode">any</param><param name="price" type="numberSet"><numberSet/></param></params><right><answer>Public answer</answer></right></question>
    <question price="700"><params><param name="question" type="content"><item>Third question</item></param></params><right><answer>Third answer</answer></right></question>
    <question price="400"><params><param name="question" type="content"><item>Fourth question</item></param></params><right><answer>Fourth answer</answer></right></question>
    </questions></theme></themes></round></rounds></package>"#;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut file = zip.finish().unwrap();
    file.set_position(0);
    Host::with_players(siq::load(file).unwrap(), players)
}

#[test]
fn secret_recipient_precedes_private_theme_price_and_score() {
    let mut h = secret_host(vec!["Alice".into(), "Bob".into(), "Cara".into()]).unwrap();
    choose(&mut h, 0);
    let s = h.special_session().unwrap();
    assert_eq!(s.eligible_recipients(), &[1, 2]);
    assert!(
        matches!(h.audience(), AudienceContent::SpecialSetup{text,..} if text=="Chooser selects recipient")
    );
    assert!(h.apply(Command::SpecialChoose(0)).is_err());
    assert!(h.apply(Command::Next).is_err());
    assert!(h.expected_answer().is_none());
    h.apply(Command::SpecialChoose(2)).unwrap();
    assert!(
        matches!(h.audience(), AudienceContent::SpecialSetup{text,..} if text.contains("Hidden theme") && text.contains("125 to 225") && text.contains("Cara"))
    );
    assert_eq!(h.special_session().unwrap().stake_input().unwrap().step, 25);
    h.apply(Command::SpecialAdjust(25)).unwrap();
    assert_eq!(
        h.special_session().unwrap().stake_input().unwrap().value,
        150
    );
    h.apply(Command::SpecialConfirm).unwrap();
    h.apply(Command::Next).unwrap();
    assert!(matches!(
        h.audience(),
        AudienceContent::Question {
            theme: "Hidden theme",
            price: 150,
            ..
        }
    ));
    assert!(h.expected_answer().is_some() && h.answer().is_none());
    assert!(!h.can_judge(0) && !h.can_judge(1) && h.can_judge(2));
    h.apply(Command::Judge(2, Verdict::Incorrect)).unwrap();
    assert_eq!(h.score(2), Some(-150));
    assert_eq!(h.screen(), Screen::Reveal);
}

#[test]
fn public_round_price_announced_before_recipient_and_only_min_max_are_available() {
    let mut h = secret_host(vec!["Alice".into(), "Bob".into()]).unwrap();
    choose(&mut h, 1);
    assert!(
        matches!(h.audience(),AudienceContent::SpecialSetup{text,..} if text.contains("100 to 700 points") && text.contains("Choose recipient"))
    );
    h.apply(Command::SpecialChoose(0)).unwrap();
    h.apply(Command::SpecialMaximum).unwrap();
    h.apply(Command::SpecialConfirm).unwrap();
    h.apply(Command::Next).unwrap();
    assert_eq!(h.price(), Some(700));
    h.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(h.score(0), Some(700));
    h.apply(Command::Table).unwrap();
    choose(&mut h, 0);
    assert!(
        h.special_session()
            .unwrap()
            .eligible_recipients()
            .is_empty()
    );
    assert_eq!(
        h.special_session().unwrap().stake_input().unwrap().player,
        1
    );
    assert!(secret_host(vec!["Alice".into()]).is_err());
}

#[test]
fn special_sequential_batches_gate_each_verdict_and_reveal() {
    let xml = r#"<package name="Sequence of special content" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"><rounds><round name="Round"><themes><theme name="Rules"><questions><question price="300" type="forAll"><params><param name="question" type="content"><item>First clue</item><item>Second clue</item></param><param name="answer" type="content"><item>First answer explanation</item><item>Final explanation</item></param></params><right><answer>Canonical answer</answer></right></question></questions></theme></themes></round></rounds></package>"#;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    let mut archive = zip.finish().unwrap();
    archive.set_position(0);
    let mut host = Host::with_players(
        siq::load(archive).unwrap(),
        vec!["Alice".into(), "Bob".into()],
    )
    .unwrap();
    choose(&mut host, 0);
    assert_eq!(host.screen(), Screen::SpecialSetup);
    assert!(host.expected_answer().is_none());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("First clue"));
    assert!(!host.answering() && !host.can_judge(0));
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("Second clue"));
    assert!(host.answering() && host.can_judge(0));
    assert!(!host.question_uses_buzzer());
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    assert!(host.answer().is_none() && !host.can_judge(0) && host.can_judge(1));
    host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
    assert_eq!((host.score(0), host.score(1)), (Some(300), Some(-300)));
    assert_eq!(host.screen(), Screen::Reveal);
    assert!(matches!(
        host.audience(),
        AudienceContent::Answer {
            text: "First answer explanation",
            ..
        }
    ));
    assert!(host.apply(Command::Table).is_err());
    host.apply(Command::Next).unwrap();
    assert!(matches!(
        host.audience(),
        AudienceContent::Answer {
            text: "Final explanation",
            ..
        }
    ));
    host.apply(Command::Table).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
}

#[test]
fn round_price_sentinel_ignores_played_cells_and_has_last_cell_fallback() {
    let mut h = secret_host(vec!["Alice".into(), "Bob".into()]).unwrap();
    choose(&mut h, 2);
    h.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    h.apply(Command::Table).unwrap();
    choose(&mut h, 0);
    h.apply(Command::SpecialConfirm).unwrap();
    h.apply(Command::Next).unwrap();
    h.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    h.apply(Command::Table).unwrap();
    choose(&mut h, 3);
    h.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    h.apply(Command::Table).unwrap();
    choose(&mut h, 1);
    assert!(
        matches!(h.audience(),AudienceContent::SpecialSetup{text,..} if text.contains("500 points") && text.contains("Choose recipient"))
    );
    h.apply(Command::SpecialChoose(0)).unwrap();
    assert!(h.special_session().unwrap().stake_input().is_none());
    h.apply(Command::Next).unwrap();
    assert_eq!(h.price(), Some(500));
}

#[test]
fn round_price_sentinel_uses_remaining_positive_min_after_first_cell_was_removed() {
    let mut h = secret_host(vec!["Alice".into(), "Bob".into()]).unwrap();
    choose(&mut h, 0);
    h.apply(Command::SpecialConfirm).unwrap();
    h.apply(Command::Next).unwrap();
    h.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    h.apply(Command::Table).unwrap();
    choose(&mut h, 1);
    assert!(
        matches!(h.audience(),AudienceContent::SpecialSetup{text,..} if text.contains("400 to 700 points"))
    );
    h.apply(Command::SpecialChoose(0)).unwrap();
    let input = h.special_session().unwrap().stake_input().unwrap();
    assert_eq!((input.minimum, input.maximum, input.step), (400, 700, 300));
}
