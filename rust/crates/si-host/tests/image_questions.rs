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
    assert_eq!(host.answer(), None);
}

#[test]
fn missing_corrupt_and_oversized_images_are_rejected() {
    assert!(host(fixture(XML, &[])).is_err());
    assert!(host(fixture(XML, &[("Images/blue tile.png", b"not an image")])).is_err());
    let oversized = png(4097, 1);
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
