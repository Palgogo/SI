use image::{DynamicImage, ImageOutputFormat, Rgba, RgbaImage};
use si_engine::{QuestionId, Verdict};
use si_host::{AudienceContent, Command, Host, Screen};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const XML: &str = r#"<package name="Image test" version="5" id="a6f00000-0000-4000-8000-000000000003" language="en-US" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd">
<rounds><round name="Round"><themes><theme name="Colours"><questions>
<question price="100"><params><param name="question" type="content"><item type="image" isRef="true">blue tile.png</item></param></params><right><answer>Blue</answer></right></question>
<question price="200"><params><param name="question" type="content"><item>What is 2 + 2?</item></param></params><right><answer>4</answer></right></question>
</questions></theme></themes></round></rounds></package>"#;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(
        width,
        height,
        Rgba([0, 40, 200, 255]),
    ))
    .write_to(&mut bytes, ImageOutputFormat::Png)
    .unwrap();
    bytes.into_inner()
}

fn fixture(xml: &str, entries: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    for (name, data) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    let mut cursor = zip.finish().unwrap();
    cursor.set_position(0);
    cursor
}

fn host(mut file: Cursor<Vec<u8>>) -> Result<Host, String> {
    let package = siq::load(&mut file)?;
    let assets = siq::read_image_assets(file, &package)?;
    Host::with_image_assets(package, vec!["Player".into()], assets)
}

#[test]
fn actual_embedded_image_is_hidden_until_question_and_replaced_on_reveal() {
    let bytes = png(12, 8);
    let mut host = host(fixture(XML, &[("Images/blue%20tile.png", &bytes)])).unwrap();
    assert_eq!(host.screen(), Screen::Table);
    assert!(host.current_image().is_none());
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::ImageQuestion {
            theme: "Colours",
            price: 100,
            reference: "blue tile.png",
        }
    );
    assert!(host.current_image().is_some());
    assert_eq!(host.prompt(), None);
    assert_eq!(host.expected_answer(), Some("Blue"));
    assert_eq!(host.answer(), None);
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(
        host.audience(),
        AudienceContent::Answer {
            theme: "Colours",
            price: 100,
            text: "Blue"
        }
    );
    assert_eq!(host.score(0), Some(100));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("What is 2 + 2?"));
    assert!(host.current_image().is_none());
    assert_eq!(host.expected_answer(), Some("4"));
    assert_eq!(host.answer(), None);
}

#[test]
fn missing_corrupt_and_oversized_images_are_rejected() {
    assert!(host(fixture(XML, &[])).is_err());
    assert!(host(fixture(XML, &[("Images/blue tile.png", b"not an image")])).is_err());
    let oversized = png(16385, 1);
    assert!(host(fixture(XML, &[("Images/blue tile.png", &oversized)])).is_err());
    let bytes = png(8, 8);
    let external = XML.replace(
        r#"isRef="true">blue tile.png"#,
        r#"isRef="false">https://example.invalid/blue.png"#,
    );
    assert!(host(fixture(&external, &[("Images/blue tile.png", &bytes)])).is_err());
    assert!(
        host(fixture(
            XML,
            &[
                ("Images/blue tile.png", &bytes),
                ("Images/blue%20tile.png", &bytes)
            ]
        ))
        .is_err()
    );
}

#[test]
fn repository_image_reference_loads_actual_archive_bytes() {
    // Reuse a real shipped SIQ image asset only; the original game's complex
    // question structure remains outside the scope of this playable slice.
    let mut archive = zip::ZipArchive::new(Cursor::new(include_bytes!(
        "../../../../test/SIGame/SIGame.Tests/SIGameTest2.siq"
    )))
    .unwrap();
    let mut asset = Vec::new();
    use std::io::Read;
    archive
        .by_name("Images/sample-boat-400x300.png")
        .unwrap()
        .read_to_end(&mut asset)
        .unwrap();
    assert_eq!(
        image::guess_format(&asset).unwrap(),
        image::ImageFormat::Png
    );
    let mut host = host(fixture(XML, &[("Images/blue tile.png", &asset)])).unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert!(host.current_image().is_some());
}

fn with_explicit_answer(xml: &str, item: &str) -> String {
    xml.replacen(
        "</params>",
        &format!(r#"<param name="answer" type="content">{item}</param></params>"#),
        1,
    )
}

fn jpeg() -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        15,
        20,
        image::Rgb([200, 80, 20]),
    ))
    .write_to(&mut bytes, ImageOutputFormat::Jpeg(90))
    .unwrap();
    bytes.into_inner()
}

#[test]
fn png_question_jpeg_answer_uses_the_right_handle_only_after_reveal() {
    let xml = with_explicit_answer(
        XML,
        r#"<item type="image" isRef="True">orange photo.jpeg</item>"#,
    );
    let png = png(12, 8);
    let jpg = jpeg();
    let mut host = host(fixture(
        &xml,
        &[
            ("Images/blue%20tile.png", &png),
            ("Images/orange%20photo.jpeg", &jpg),
        ],
    ))
    .unwrap();
    let id = QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    };
    assert!(host.current_image().is_none());
    host.apply(Command::Choose(id)).unwrap();
    let question = host.current_image().unwrap().clone();
    assert_eq!(host.image_ref(), Some("blue tile.png"));
    assert_eq!(host.expected_answer(), Some("Blue"));
    assert_eq!(host.answer(), None);
    assert_eq!(
        host.audience(),
        AudienceContent::ImageQuestion {
            theme: "Colours",
            price: 100,
            reference: "blue tile.png"
        }
    );
    host.apply(Command::Next).unwrap();
    assert_eq!(host.image_ref(), Some("orange photo.jpeg"));
    assert_ne!(&question, host.current_image().unwrap());
    assert_eq!(
        host.audience(),
        AudienceContent::ImageAnswer {
            theme: "Colours",
            price: 100,
            reference: "orange photo.jpeg"
        }
    );
    assert_eq!(host.answer(), Some("Blue"));
    assert!(host.apply(Command::Choose(id)).is_err());
    host.apply(Command::Next).unwrap();
    assert!(host.current_image().is_none());
    assert_eq!(host.answer(), None);
    assert_eq!(host.prompt(), Some("What is 2 + 2?"));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.answer(), Some("4"));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Finished);
    assert!(host.current_image().is_none());
}

#[test]
fn jpeg_question_png_answer_and_reordered_params_are_supported() {
    let question = r#"<param name="question" type="content"><item type="image" isRef="true">orange photo.jpeg</item></param>"#;
    let answer = r#"<param name="answer" type="content"><item type="image" isRef="true">blue tile.png</item></param>"#;
    let xml = XML.replacen(r#"<param name="question" type="content"><item type="image" isRef="true">blue tile.png</item></param>"#, &format!("{answer}{question}"), 1);
    let png = png(4, 9);
    let jpg = jpeg();
    let mut host = host(fixture(
        &xml,
        &[
            ("Images/blue tile.png", &png),
            ("Images/orange photo.jpeg", &jpg),
        ],
    ))
    .unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert_eq!(host.image_ref(), Some("orange photo.jpeg"));
    host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
    assert_eq!(host.image_ref(), Some("blue tile.png"));
    assert_eq!(host.score(0), Some(100));
}

#[test]
fn explicit_answer_image_rejected_if_missing_corrupt_unsafe_or_unsupported() {
    let answer = r#"<item type="image" isRef="true">answer.png</item>"#;
    let xml = with_explicit_answer(XML, answer);
    let question = png(2, 2);
    assert!(host(fixture(&xml, &[("Images/blue tile.png", &question)])).is_err());
    assert!(
        host(fixture(
            &xml,
            &[
                ("Images/blue tile.png", &question),
                ("Images/answer.png", b"truncated")
            ]
        ))
        .is_err()
    );
    let oversized = png(16385, 1);
    assert!(
        host(fixture(
            &xml,
            &[
                ("Images/blue tile.png", &question),
                ("Images/answer.png", &oversized)
            ]
        ))
        .is_err()
    );
    for bad in [
        r#"<item type="image" isRef="true">../answer.png</item>"#,
        r#"<item type="image" isRef="false">https://example.invalid/answer.png</item>"#,
        r#"<item type="html" isRef="true">answer.html</item>"#,
        r#"<item type="image" isRef="true" waitForFinish="false">answer.png</item><item type="image" isRef="true" waitForFinish="false">blue tile.png</item><item type="image" isRef="true" waitForFinish="false">answer.png</item><item type="image" isRef="true" waitForFinish="false">blue tile.png</item><item type="image" isRef="true">answer.png</item>"#,
        "",
    ] {
        let xml = with_explicit_answer(XML, bad);
        assert!(
            host(fixture(
                &xml,
                &[
                    ("Images/blue tile.png", &question),
                    ("Images/answer.png", &question)
                ]
            ))
            .is_err(),
            "{bad}"
        );
    }
    let duplicate = with_explicit_answer(&xml, answer);
    assert!(
        host(fixture(
            &duplicate,
            &[
                ("Images/blue tile.png", &question),
                ("Images/answer.png", &question)
            ]
        ))
        .is_err()
    );
}

#[test]
fn explicit_text_answer_differs_from_judgment_and_remains_hidden() {
    let xml = with_explicit_answer(XML, "<item>Detailed explanation</item>");
    let image = png(3, 5);
    let mut host = host(fixture(&xml, &[("Images/blue tile.png", &image)])).unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert_eq!(host.prompt(), None);
    assert_eq!(host.expected_answer(), Some("Blue"));
    assert_eq!(host.answer(), None);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.prompt(), Some("Detailed explanation"));
    assert_eq!(host.answer(), Some("Blue"));
    assert!(host.current_image().is_none());
    assert_eq!(
        host.audience(),
        AudienceContent::Answer {
            theme: "Colours",
            price: 100,
            text: "Detailed explanation"
        }
    );
}

#[test]
fn audio_video_answer_references_have_exact_phase_and_stop_on_next() {
    // These are reference-only fixtures; actual decoding is owned by the
    // real native-media helper's separately generated GStreamer matrix.
    for (qkind, qcollection, qname) in [
        ("audio", "Audio", "question.wav"),
        ("video", "Video", "question.mp4"),
    ] {
        for (akind, acollection, aname) in [
            ("audio", "Audio", "answer.wav"),
            ("video", "Video", "answer.mp4"),
        ] {
            let item = format!(r#"<item type="{qkind}" isRef="true">{qname}</item>"#);
            let xml = XML.replacen(
                r#"<item type="image" isRef="true">blue tile.png</item>"#,
                &item,
                1,
            );
            let answer = format!(r#"<item type="{akind}" isRef="true">{aname}</item>"#);
            let xml = with_explicit_answer(&xml, &answer);
            let qpath = format!("{qcollection}/{qname}");
            let apath = format!("{acollection}/{aname}");
            let mut host = host(fixture(
                &xml,
                &[(&qpath, b"reference only"), (&apath, b"reference only")],
            ))
            .unwrap();
            assert_eq!(host.media_ref(), None);
            host.apply(Command::Choose(QuestionId {
                round: 0,
                theme: 0,
                question: 0,
            }))
            .unwrap();
            assert_eq!(host.media_ref(), Some((qkind, qname)));
            assert_eq!(host.expected_answer(), Some("Blue"));
            assert_eq!(host.answer(), None);
            assert_eq!(
                host.audience(),
                AudienceContent::MediaQuestion {
                    theme: "Colours",
                    price: 100,
                    kind: qkind
                }
            );
            host.apply(Command::Next).unwrap();
            assert_eq!(host.media_ref(), Some((akind, aname)));
            assert_eq!(
                host.audience(),
                AudienceContent::MediaAnswer {
                    theme: "Colours",
                    price: 100,
                    kind: akind
                }
            );
            host.apply(Command::Next).unwrap();
            assert_eq!(host.media_ref(), None);
            assert_eq!(host.prompt(), Some("What is 2 + 2?"));
        }
    }
}

#[test]
fn video_question_to_image_answer_stops_clip_and_implicit_answer_stops_clip() {
    let xml = XML.replacen(
        r#"<item type="image" isRef="true">blue tile.png</item>"#,
        r#"<item type="video" isRef="true">question.mp4</item>"#,
        1,
    );
    let image = png(7, 6);
    let explicit =
        with_explicit_answer(&xml, r#"<item type="image" isRef="true">answer.png</item>"#);
    for xml in [&explicit, &xml] {
        let mut host = host(fixture(
            xml,
            &[
                ("Video/question.mp4", b"reference only"),
                ("Images/answer.png", &image),
            ],
        ))
        .unwrap();
        host.apply(Command::Choose(QuestionId {
            round: 0,
            theme: 0,
            question: 0,
        }))
        .unwrap();
        assert_eq!(host.media_ref(), Some(("video", "question.mp4")));
        assert!(host.current_image().is_none());
        host.apply(Command::Next).unwrap();
        assert_eq!(host.media_ref(), None);
        assert_eq!(host.current_image().is_some(), xml == &explicit);
    }
}

#[test]
fn image_question_to_video_answer_does_not_expose_video_before_reveal() {
    let xml = with_explicit_answer(XML, r#"<item type="video" isRef="true">answer.mp4</item>"#);
    let image = png(9, 5);
    assert!(host(fixture(&xml, &[("Images/blue tile.png", &image)])).is_err());
    let mut host = host(fixture(
        &xml,
        &[
            ("Images/blue tile.png", &image),
            ("Video/answer.mp4", b"reference only"),
        ],
    ))
    .unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert_eq!(host.media_ref(), None);
    assert!(host.current_image().is_some());
    host.apply(Command::Next).unwrap();
    assert_eq!(host.media_ref(), Some(("video", "answer.mp4")));
    assert!(host.current_image().is_none());
}

fn encoded(width: u32, height: u32, format: ImageOutputFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(
        width,
        height,
        Rgba([0, 40, 200, 255]),
    ))
    .write_to(&mut bytes, format)
    .unwrap();
    bytes.into_inner()
}

#[test]
fn gif_and_large_pictures_are_shown_and_released_after_the_question() {
    for bytes in [encoded(12, 8, ImageOutputFormat::Gif), png(5000, 10)] {
        let mut host = host(fixture(XML, &[("Images/blue%20tile.png", &bytes)])).unwrap();
        assert_eq!(
            host.decoded_images(),
            0,
            "nothing decoded before the question"
        );
        host.apply(Command::Choose(QuestionId {
            round: 0,
            theme: 0,
            question: 0,
        }))
        .unwrap();
        host.release_images();
        assert!(host.current_image().is_some());
        assert_eq!(host.decoded_images(), 1);
        while host.current_image().is_some() {
            host.apply(Command::Next).unwrap();
        }
        host.release_images();
        assert_eq!(host.decoded_images(), 0, "pixels are released off screen");
    }
}

#[test]
fn embedded_html_question_is_an_inert_non_scoring_placeholder() {
    let source = XML.replace(
        r#"<item type="image" isRef="true">blue tile.png</item>"#,
        r#"<item type="html" isRef="true">active.html</item>"#,
    );
    // The test HTML is intentionally not interpreted. No web view or network
    // is involved; the host emits a status, not the source or its filename.
    let html = b"<script>throw new Error('must never execute')</script>";
    let mut host = host(fixture(&source, &[("Html/active.html", html)])).unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    assert!(host.current_html_placeholder());
    assert!(host.question_contains_html());
    assert!(!host.can_judge(0));
    assert!(!host.question_uses_buzzer());
    assert_eq!(
        host.audience(),
        AudienceContent::UnsupportedHtml {
            theme: "Colours",
            price: 100,
            revealed: false,
        },
    );
    assert!(host.apply(Command::Judge(0, Verdict::Correct)).is_err());
    assert_eq!(host.score(0), Some(0));
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
    host.apply(Command::Table).unwrap();
    assert_eq!(host.score(0), Some(0));
    assert_eq!(host.available().len(), 1);
    assert!(self::host(fixture(&source, &[])).is_err());
}

#[test]
fn four_images_and_caption_share_one_question_batch_in_authored_order() {
    let source = XML.replace(
        r#"<item type="image" isRef="true">blue tile.png</item>"#,
        r#"<item type="image" isRef="true" waitForFinish="false">blue tile.png</item>
           <item type="image" isRef="true" waitForFinish="false">picture two.png</item>
           <item type="image" isRef="true" waitForFinish="false">picture three.png</item>
           <item type="image" isRef="true" waitForFinish="false">picture four.png</item>
           <item>Compare the four pictures.</item>"#,
    );
    let bytes = png(12, 8);
    let mut host = host(fixture(
        &source,
        &[
            ("Images/blue tile.png", &bytes),
            ("Images/picture two.png", &bytes),
            ("Images/picture three.png", &bytes),
            ("Images/picture four.png", &bytes),
        ],
    ))
    .unwrap();
    host.apply(Command::Choose(QuestionId {
        round: 0,
        theme: 0,
        question: 0,
    }))
    .unwrap();
    use si_host::ScreenVisual;
    assert_eq!(
        host.current_image_group(),
        Some(vec![
            ScreenVisual::Image("blue tile.png"),
            ScreenVisual::Image("picture two.png"),
            ScreenVisual::Image("picture three.png"),
            ScreenVisual::Image("picture four.png"),
            ScreenVisual::Text("Compare the four pictures."),
        ])
    );
    assert!(host.answering());
    assert_eq!(host.batch_position(), Some((1, 1)));
    assert_eq!(host.answer(), None);
    host.apply(Command::Next).unwrap();
    assert_eq!(host.screen(), Screen::Reveal);
}
