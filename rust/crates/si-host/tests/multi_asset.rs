//! Real original simultaneous image/background-audio packs. Generate with
//! fixtures/media/generate_multi_asset.py and set SI_MULTI_ASSET_FIXTURES.
use si_engine::{QuestionId, Verdict};
use si_host::{AudienceContent, Command, Host, Screen, ScreenVisual};
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    std::env::var_os("SI_MULTI_ASSET_FIXTURES")
        .map(PathBuf::from)
        .expect("generate multi-asset fixtures and set SI_MULTI_ASSET_FIXTURES")
}

fn load(path: &Path) -> Result<(siq::Package, HashMap<String, Vec<u8>>), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let package = siq::load(&file)?;
    let assets = siq::read_image_assets(file, &package)?;
    Ok((package, assets))
}

fn choose(host: &mut Host, question: usize) {
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question,
    }))
    .unwrap();
}

fn assert_group(host: &Host, items: &[siq::ContentItem], revealed: bool, theme: &str, price: i32) {
    let expected: Vec<_> = items
        .iter()
        .filter_map(|item| match item.kind.as_str() {
            "text" => Some(ScreenVisual::Text(item.value.as_str())),
            "image" => Some(ScreenVisual::Image(item.value.as_str())),
            _ => None,
        })
        .collect();
    let audio = items
        .iter()
        .find(|item| item.kind == "audio")
        .map(|item| ("audio", item.value.as_str()));
    assert_eq!(host.current_image_group(), Some(expected.clone()));
    assert_eq!(host.media_ref(), audio);
    for item in &expected {
        if let ScreenVisual::Image(reference) = item {
            assert!(host.image_handle(reference).is_some(), "{reference}");
        }
    }
    assert_eq!(
        host.audience(),
        AudienceContent::ImageGroup {
            theme,
            price,
            items: expected,
            background_audio: audio.is_some(),
            revealed
        }
    );
}

#[test]
#[ignore = "requires generated original multi-asset corpus"]
fn all_ordered_image_groups_and_background_audio_are_phase_gated() {
    let path = root().join("multi-asset-matrix.siq");
    let (package, assets) = load(&path).unwrap();
    let (reference, _) = load(&path).unwrap();
    let mut host =
        Host::with_image_assets(package, vec!["Alice".into(), "Bob".into()], assets).unwrap();
    for (q, question) in reference.rounds[0].themes[0].questions.iter().enumerate() {
        assert_eq!(host.screen(), Screen::Table);
        assert!(host.current_image_group().is_none());
        assert_eq!(host.media_ref(), None);
        choose(&mut host, q);
        assert!(host.answering());
        assert_eq!(host.expected_answer(), Some(question.right[0].as_str()));
        assert_eq!(host.answer(), None);
        assert_group(
            &host,
            question.content("question").unwrap(),
            false,
            "Formats 1",
            question.price,
        );
        host.apply(Command::Next).unwrap();
        assert_eq!(host.screen(), Screen::Reveal);
        assert_group(
            &host,
            question.content("answer").unwrap(),
            true,
            "Formats 1",
            question.price,
        );
        assert!(host.can_return_to_table());
        host.apply(Command::Table).unwrap();
        assert!(host.current_image_group().is_none());
        assert_eq!(host.media_ref(), None);
    }
    assert_eq!(host.screen(), Screen::Finished);
}

#[test]
#[ignore = "requires generated original multi-asset corpus"]
fn unsupported_simultaneous_shapes_reject_question_and_explicit_answer() {
    for name in [
        "multi-asset-two-videos.siq",
        "multi-asset-image-video.siq",
        "multi-asset-two-audios.siq",
        "multi-asset-three-images.siq",
        "multi-asset-unsupported-answer.siq",
    ] {
        let (package, assets) = load(&root().join(name)).unwrap();
        let Err(error) = Host::with_image_assets(package, vec!["Alice".into()], assets) else {
            panic!("must reject {name}");
        };
        assert!(
            error.contains("at most two images, one caption, and one background audio"),
            "{name}: {error}"
        );
    }
}

fn append_text(question: &mut siq::Question, parameter: &str, value: &str) {
    question
        .parameters
        .iter_mut()
        .find(|p| p.name == parameter)
        .unwrap()
        .content
        .as_mut()
        .unwrap()
        .push(siq::ContentItem {
            kind: "text".into(),
            value: value.into(),
            is_ref: false,
            placement: "screen".into(),
            duration: 0,
            wait_for_finish: true,
        });
}

#[test]
#[ignore = "requires generated original multi-asset corpus"]
fn mixed_groups_coexist_with_sequential_for_all_and_final_settlement() {
    let (mut package, assets) = load(&root().join("multi-asset-matrix.siq")).unwrap();
    let questions = &mut package.rounds[0].themes[0].questions;
    let mut final_q = questions.pop().unwrap();
    final_q.price = 0;
    append_text(&mut final_q, "question", "Last final prompt");
    append_text(&mut final_q, "answer", "Last final answer explanation");
    questions[1].type_name = "forAll".into();
    append_text(&mut questions[1], "question", "Final for-all clue");
    package.rounds.push(siq::Round {
        name: "Final".into(),
        kind: "final".into(),
        info: siq::Info::default(),
        themes: vec![siq::Theme {
            name: "Final images".into(),
            info: siq::Info::default(),
            questions: vec![final_q],
        }],
    });
    let mut host =
        Host::with_image_assets(package, vec!["Alice".into(), "Bob".into()], assets).unwrap();
    choose(&mut host, 0);
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    host.apply(Command::Table).unwrap();
    choose(&mut host, 1);
    assert_eq!(host.screen(), Screen::SpecialSetup);
    assert!(host.current_image_group().is_none());
    assert_eq!(host.media_ref(), None);
    host.apply(Command::Next).unwrap();
    assert!(host.current_image_group().is_some());
    assert_eq!(host.media_ref(), Some(("audio", "question tone.wav")));
    assert!(!host.answering());
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    host.apply(Command::Next).unwrap();
    assert!(host.answering());
    assert_eq!(host.prompt(), Some("Final for-all clue"));
    assert_eq!(host.media_ref(), None);
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.screen(), Screen::Question);
    host.apply(Command::Judge(1, Verdict::Incorrect)).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.media_ref(), Some(("audio", "answer tone.ogg")));
    assert_eq!(host.score(0), Some(300));
    assert_eq!(host.score(1), Some(-200));
    host.apply(Command::Table).unwrap();
    choose(&mut host, 2);
    host.apply(Command::Judge(1, Verdict::Correct)).unwrap();
    host.apply(Command::Table).unwrap();
    assert_eq!(host.screen(), Screen::FinalWagers);
    assert!(host.current_image_group().is_none());
    assert_eq!(host.media_ref(), None);
    host.apply(Command::FinalWager(0, 100)).unwrap();
    host.apply(Command::FinalWager(1, 50)).unwrap();
    host.apply(Command::Next).unwrap();
    assert!(host.current_image_group().is_some());
    assert_eq!(host.media_ref(), Some(("audio", "question tone.wav")));
    assert!(!host.answering());
    assert!(
        host.apply(Command::FinalJudge(0, Verdict::Correct))
            .is_err()
    );
    host.apply(Command::Next).unwrap();
    assert!(host.answering());
    assert_eq!(host.prompt(), Some("Last final prompt"));
    assert_eq!(host.media_ref(), None);
    host.apply(Command::FinalJudge(0, Verdict::Correct))
        .unwrap();
    host.apply(Command::FinalJudge(1, Verdict::Incorrect))
        .unwrap();
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    assert_eq!(host.media_ref(), Some(("audio", "answer tone.ogg")));
    assert!(host.current_image_group().is_some());
    assert_eq!(host.score(0), Some(400));
    assert_eq!(host.score(1), Some(50));
    assert!(!host.can_return_to_table());
    assert!(host.apply(Command::Table).is_err());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("Last final answer explanation"));
    assert_eq!(host.media_ref(), None);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert_eq!(host.score(0), Some(400));
    assert_eq!(host.score(1), Some(50));
}
