//! Integration against the independently generated real ZIP/media corpus.
//! Run with SI_MEDIA_FIXTURES=<generated directory> and --ignored.
use si_engine::QuestionId;
use si_host::{AudienceContent, Command, Host, Screen};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

fn fixture_dir() -> PathBuf {
    std::env::var_os("SI_MEDIA_FIXTURES")
        .map(PathBuf::from)
        .expect("generate real SIQ fixtures and set SI_MEDIA_FIXTURES before running this test")
}

fn load(path: &Path) -> Result<(Host, siq::Package), String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let package = siq::load(&mut file)?;
    let assets = siq::read_image_assets(file, &package)?;
    let host = Host::with_image_assets(package, vec!["Player".into()], assets)?;
    let package = siq::load(File::open(path).map_err(|e| e.to_string())?)?;
    Ok((host, package))
}

#[test]
#[ignore = "requires generated real-media fixture corpus"]
fn all_real_media_matrix_questions_and_answers_are_gated_by_phase() {
    let (mut host, package) = load(&fixture_dir().join("media-matrix.siq")).unwrap();
    let mut count = 0;
    for (r, round) in package.rounds.iter().enumerate() {
        for (t, theme) in round.themes.iter().enumerate() {
            for (q, question) in theme.questions.iter().enumerate() {
                count += 1;
                let id = QuestionId {
                    round: r,
                    theme: t,
                    question: q,
                };
                assert_eq!(host.screen(), Screen::Table);
                assert!(host.current_image().is_none());
                assert_eq!(host.media_ref(), None);
                host.apply(Command::Choose(id)).unwrap();
                assert_eq!(host.screen(), Screen::Question);
                assert_eq!(
                    host.expected_answer(),
                    question.right.first().map(String::as_str)
                );
                assert_eq!(host.answer(), None);
                let item = &question.content("question").unwrap()[0];
                match item.kind.as_str() {
                    "text" => assert_eq!(host.prompt(), Some(item.value.as_str())),
                    "image" => {
                        assert_eq!(host.image_ref(), Some(item.value.as_str()));
                        assert!(host.current_image().is_some());
                        assert!(matches!(
                            host.audience(),
                            AudienceContent::ImageQuestion { .. }
                        ));
                    }
                    "audio" | "video" => {
                        assert_eq!(
                            host.media_ref(),
                            Some((item.kind.as_str(), item.value.as_str()))
                        );
                        assert!(matches!(
                            host.audience(),
                            AudienceContent::MediaQuestion { .. }
                        ));
                    }
                    other => panic!("unexpected fixture content: {other}"),
                }
                host.apply(Command::Next).unwrap();
                assert_eq!(host.screen(), Screen::Reveal);
                assert_eq!(host.answer(), question.right.first().map(String::as_str));
                match question.content("answer").and_then(|items| items.first()) {
                    Some(item) if item.kind == "image" => {
                        assert_eq!(host.image_ref(), Some(item.value.as_str()));
                        assert!(host.current_image().is_some());
                        assert!(matches!(
                            host.audience(),
                            AudienceContent::ImageAnswer { .. }
                        ));
                        assert_eq!(host.media_ref(), None);
                    }
                    Some(item) if matches!(item.kind.as_str(), "audio" | "video") => {
                        assert_eq!(
                            host.media_ref(),
                            Some((item.kind.as_str(), item.value.as_str()))
                        );
                        assert!(matches!(
                            host.audience(),
                            AudienceContent::MediaAnswer { .. }
                        ));
                        assert!(host.current_image().is_none());
                    }
                    Some(item) => {
                        assert!(
                            matches!(host.audience(), AudienceContent::Answer { text, .. } if text == item.value)
                        );
                        assert_eq!(host.media_ref(), None);
                    }
                    None => {
                        assert!(matches!(host.audience(), AudienceContent::Answer { .. }));
                        assert_eq!(host.media_ref(), None);
                    }
                }
                host.apply(Command::Table).unwrap();
                assert_eq!(host.expected_answer(), None);
                assert_ne!(host.current_id(), Some(id));
                assert_eq!(host.media_ref(), None);
            }
        }
    }
    assert_eq!(
        count, 15,
        "exercise every real question/answer format combination"
    );
    assert_eq!(host.screen(), Screen::Finished);
}

#[test]
#[ignore = "requires generated real-media fixture corpus"]
fn real_bad_zip_media_entries_are_rejected_at_correct_layer() {
    let directory = fixture_dir();
    for filename in [
        "missing-image.siq",
        "missing-audio.siq",
        "missing-video.siq",
        "corrupt-image.siq",
        "corrupt-answer-image.siq",
        "wrong-collection.siq",
        "duplicate-decoded.siq",
    ] {
        assert!(load(&directory.join(filename)).is_err(), "{filename}");
    }
    // A media model validates presence but decodes AV only when selected.
    // The native helper's real decoder tests separately prove that these fail.
    for filename in ["corrupt-answer-audio.siq", "corrupt-answer-video.siq"] {
        let (mut host, _) = load(&directory.join(filename)).unwrap();
        host.apply(Command::Next).unwrap();
        assert_eq!(
            host.media_ref(),
            None,
            "{filename}: never preload/play answers"
        );
        host.apply(Command::Next).unwrap();
        assert!(
            host.media_ref().is_some(),
            "{filename}: pass the selected reference to the decoder"
        );
        host.apply(Command::Next).unwrap();
        assert_eq!(host.media_ref(), None, "{filename}: leave playback phase");
    }
}

#[test]
#[ignore = "requires generated real-media fixture corpus"]
fn simultaneous_caption_and_media_are_both_preserved_in_all_real_batches() {
    let (mut host, package) = load(&fixture_dir().join("caption-matrix.siq")).unwrap();
    let mut count = 0;
    for (r, round) in package.rounds.iter().enumerate() {
        for (t, theme) in round.themes.iter().enumerate() {
            for (q, question) in theme.questions.iter().enumerate() {
                count += 1;
                let id = QuestionId {
                    round: r,
                    theme: t,
                    question: q,
                };
                host.apply(Command::Choose(id)).unwrap();
                assert_eq!(host.screen(), Screen::Question);
                assert_eq!(
                    host.expected_answer(),
                    question.right.first().map(String::as_str)
                );
                assert_eq!(host.answer(), None);
                let answer_items = question.content("answer").unwrap();
                let answer_caption = answer_items
                    .iter()
                    .find(|item| item.kind == "text")
                    .unwrap()
                    .value
                    .as_str();
                assert_ne!(host.prompt(), Some(answer_caption));
                for revealed in [false, true] {
                    let parameter = if revealed { "answer" } else { "question" };
                    let items = question.content(parameter).unwrap();
                    if items.len() == 1 {
                        assert_eq!(host.prompt(), Some(items[0].value.as_str()));
                    } else {
                        let (idx, caption) = items
                            .iter()
                            .enumerate()
                            .find(|(_, item)| item.kind == "text")
                            .unwrap();
                        let asset = items.iter().find(|item| item.is_ref).unwrap();
                        assert_eq!(host.prompt(), Some(caption.value.as_str()));
                        assert_eq!(host.caption(), Some((caption.value.as_str(), idx == 0)));
                        match asset.kind.as_str() {
                            "image" => {
                                assert_eq!(host.image_ref(), Some(asset.value.as_str()));
                                assert!(host.current_image().is_some());
                                assert_eq!(host.media_ref(), None);
                                assert_eq!(
                                    host.audience(),
                                    AudienceContent::CaptionImage {
                                        theme: theme.name.as_str(),
                                        price: question.price,
                                        caption: caption.value.as_str(),
                                        reference: asset.value.as_str(),
                                        caption_first: idx == 0,
                                        revealed
                                    }
                                );
                            }
                            "audio" | "video" => {
                                assert!(host.current_image().is_none());
                                assert_eq!(
                                    host.media_ref(),
                                    Some((asset.kind.as_str(), asset.value.as_str()))
                                );
                                assert_eq!(
                                    host.audience(),
                                    AudienceContent::CaptionMedia {
                                        theme: theme.name.as_str(),
                                        price: question.price,
                                        caption: caption.value.as_str(),
                                        kind: asset.kind.as_str(),
                                        caption_first: idx == 0,
                                        revealed
                                    }
                                );
                            }
                            other => panic!("unexpected fixture content: {other}"),
                        }
                    }
                    if !revealed {
                        host.apply(Command::Next).unwrap();
                        assert_eq!(host.screen(), Screen::Reveal);
                    }
                }
                host.apply(Command::Table).unwrap();
                assert_eq!(host.expected_answer(), None);
                assert!(host.caption().is_none());
                assert!(host.current_image().is_none());
                assert_eq!(host.media_ref(), None);
            }
        }
    }
    assert_eq!(count, 6);
    assert_eq!(host.screen(), Screen::Finished);
}

#[test]
#[ignore = "requires generated real-media fixture corpus"]
fn sequential_or_multi_asset_caption_packs_fail_explicitly() {
    let root = fixture_dir();
    for (filename, expected) in [
        (
            "caption-sequential-unsupported.siq",
            "sequential or unfinished",
        ),
        (
            "caption-two-media-unsupported.siq",
            "one text caption and one embedded media item",
        ),
        (
            "caption-three-items-unsupported.siq",
            "one simultaneous caption/media batch",
        ),
    ] {
        let Err(error) = load(&root.join(filename)) else {
            panic!("{filename} must be rejected")
        };
        assert!(error.contains(expected), "{filename}: {error}");
    }
}
