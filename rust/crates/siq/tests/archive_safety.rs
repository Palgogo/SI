//! Deterministic hostile-archive tests. All payloads are generated here; no
//! third-party packs/media or filesystem extraction are involved.
use siq::{load, read_image_assets};
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const CONTENT: &str = include_str!("../../../fixtures/minimal-text/content.xml");
const END: &[u8] = b"PK\x05\x06";
const CENTRAL: &[u8] = b"PK\x01\x02";

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn base() -> Vec<u8> {
    archive(&[("content.xml", CONTENT.as_bytes())])
}

fn last_sig(bytes: &[u8], sig: &[u8]) -> usize {
    bytes
        .windows(sig.len())
        .rposition(|window| window == sig)
        .unwrap()
}

fn reject(bytes: Vec<u8>, reason: &str) {
    let error = load(Cursor::new(bytes)).unwrap_err();
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
}

fn change_equal_length_names(bytes: &mut [u8], old: &[u8], new: &[u8]) {
    assert_eq!(old.len(), new.len());
    let positions: Vec<_> = bytes
        .windows(old.len())
        .enumerate()
        .filter_map(|(i, value)| (value == old).then_some(i))
        .collect();
    // Exactly one local and one central directory name in our fixture.
    assert_eq!(positions.len(), 2);
    for at in positions {
        bytes[at..at + new.len()].copy_from_slice(new);
    }
}

#[test]
fn raw_duplicate_names_cannot_disappear_in_the_zip_index() {
    let mut bytes = archive(&[
        ("content.xml", CONTENT.as_bytes()),
        ("content.bad", CONTENT.as_bytes()),
    ]);
    change_equal_length_names(&mut bytes, b"content.bad", b"content.xml");
    reject(bytes, "duplicate ZIP path");
}

#[test]
fn validates_directory_counts_before_indexing_and_rejects_ambiguous_envelopes() {
    let mut forged = base();
    let at = last_sig(&forged, END);
    forged[at + 8..at + 10].copy_from_slice(&4097u16.to_le_bytes());
    forged[at + 10..at + 12].copy_from_slice(&4097u16.to_le_bytes());
    reject(forged, "too many entries");

    let mut extra = archive(&[("content.xml", CONTENT.as_bytes()), ("other", b"x")]);
    let at = last_sig(&extra, END);
    extra[at + 8..at + 10].copy_from_slice(&1u16.to_le_bytes());
    extra[at + 10..at + 12].copy_from_slice(&1u16.to_le_bytes());
    reject(extra, "entry count mismatch");

    let mut invalid_size = base();
    let at = last_sig(&invalid_size, END);
    invalid_size[at + 12..at + 16].copy_from_slice(&(17u32 * 1024 * 1024).to_le_bytes());
    reject(invalid_size, "oversized SIQ ZIP central directory");

    let mut multidisk = base();
    let at = last_sig(&multidisk, END);
    multidisk[at + 4..at + 6].copy_from_slice(&1u16.to_le_bytes());
    reject(multidisk, "multi-disk");

    let mut prefixed = b"prefix".to_vec();
    prefixed.extend_from_slice(&base());
    reject(prefixed, "prefixed/self-extracting");

    let mut trailing = base();
    trailing.extend_from_slice(b"junk");
    reject(trailing, "missing complete");

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.set_comment("ordinary archive comment");
    writer
        .start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(CONTENT.as_bytes()).unwrap();
    assert!(load(writer.finish().unwrap()).is_ok());

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.set_raw_comment(Box::from(b"ambiguous PK\x05\x06 inside comment".as_slice()));
    writer
        .start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(CONTENT.as_bytes()).unwrap();
    reject(writer.finish().unwrap().into_inner(), "ambiguous");
}

// Standard single-disk ZIP64 envelope over our tiny generated archive. Entry
// count/offset come from the original directory, unlike the malicious cases.
fn zip64() -> Vec<u8> {
    let mut bytes = base();
    let end_at = last_sig(&bytes, END);
    let footer = bytes.split_off(end_at);
    let count = u16::from_le_bytes(footer[10..12].try_into().unwrap()) as u64;
    let length = u32::from_le_bytes(footer[12..16].try_into().unwrap()) as u64;
    let offset = u32::from_le_bytes(footer[16..20].try_into().unwrap()) as u64;
    bytes.extend_from_slice(b"PK\x06\x06");
    bytes.extend_from_slice(&44u64.to_le_bytes());
    bytes.extend_from_slice(&45u16.to_le_bytes());
    bytes.extend_from_slice(&45u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&offset.to_le_bytes());
    bytes.extend_from_slice(b"PK\x06\x07");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&(end_at as u64).to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    let mut footer = footer;
    footer[8..12].fill(0xff);
    footer[12..20].fill(0xff);
    bytes.extend_from_slice(&footer);
    bytes
}

#[test]
fn accepts_bounded_zip64_but_checks_its_counts_and_offsets() {
    let bytes = zip64();
    let model = load(Cursor::new(&bytes)).unwrap().model_trace();
    assert_eq!(model, load(Cursor::new(base())).unwrap().model_trace());
    let at = last_sig(&bytes, b"PK\x06\x06");
    let mut oversized = bytes.clone();
    oversized[at + 24..at + 32].copy_from_slice(&4097u64.to_le_bytes());
    oversized[at + 32..at + 40].copy_from_slice(&4097u64.to_le_bytes());
    reject(oversized, "too many entries");
    let mut wrong_locator = bytes;
    let at = last_sig(&wrong_locator, b"PK\x06\x07");
    wrong_locator[at + 8..at + 16].copy_from_slice(&u64::MAX.to_le_bytes());
    reject(wrong_locator, "record offset");
}

#[test]
fn rejects_path_collision_symlink_file_parent_and_control_characters() {
    for path in [
        "Images/%2e%2e/bad",
        "Images/a/%2E/bad",
        "Images/%2Fbad",
        "Images/a%5Cb",
        "Images/a%3Ab",
        "Images/a%00b",
        "Images/a%0Ab",
        "Images/%FFbad",
        "Images/a%2F%2Fbad",
        "Images/trailing%2F",
    ] {
        assert!(
            load(Cursor::new(archive(&[
                ("content.xml", CONTENT.as_bytes()),
                (path, b"x")
            ])))
            .is_err(),
            "accepted {path}"
        );
    }
    reject(
        archive(&[
            ("content.xml", CONTENT.as_bytes()),
            ("Images/a%20b", b"1"),
            ("Images/a b", b"2"),
        ]),
        "duplicate ZIP path",
    );
    reject(
        archive(&[
            ("content.xml", CONTENT.as_bytes()),
            ("Images/a", b"x"),
            ("Images/a/b", b"y"),
        ]),
        "shadows directory",
    );

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(CONTENT.as_bytes()).unwrap();
    writer
        .add_directory("Images/a/", SimpleFileOptions::default())
        .unwrap();
    writer
        .start_file("Images/a", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"file and directory alias").unwrap();
    reject(writer.finish().unwrap().into_inner(), "duplicate ZIP path");

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(CONTENT.as_bytes()).unwrap();
    writer
        .add_symlink(
            "Images/link.png",
            "../../outside.png",
            SimpleFileOptions::default(),
        )
        .unwrap();
    reject(
        writer.finish().unwrap().into_inner(),
        "non-regular ZIP entry",
    );
}

fn image_xml(reference: &str) -> String {
    CONTENT
        .replace("<item>", "<item type=\"image\" isRef=\"True\">")
        .replace("Сколько будет 2 &amp; 2, если их сложить?", reference)
}

#[test]
fn unicode_directory_literals_and_one_pass_percent_decoding_are_preserved() {
    let reference = "Фото/a%20b-🦀.png";
    let xml = image_xml(reference);
    let bytes = archive(&[
        ("content.xml", xml.as_bytes()),
        (
            "Images/%D0%A4%D0%BE%D1%82%D0%BE/a%2520b-🦀.png",
            b"original bytes",
        ),
        ("Images/actual space.png", b"different bytes"),
    ]);
    let package = load(Cursor::new(&bytes)).unwrap();
    assert!(package.missing_media().is_empty());
    assert_eq!(
        package.image_refs().into_iter().collect::<Vec<_>>(),
        [reference]
    );
    assert_eq!(
        read_image_assets(Cursor::new(&bytes), &package).unwrap()[reference],
        b"original bytes"
    );
    let mut invalid_utf8 = archive(&[("content.xml", CONTENT.as_bytes()), ("Images/é.png", b"x")]);
    change_equal_length_names(&mut invalid_utf8, "é.png".as_bytes(), b"\xff\xff.png");
    reject(invalid_utf8, "invalid UTF-8");
}

#[test]
fn bounds_payloads_and_rejects_forged_uncompressed_sizes() {
    let xml = image_xml("picture.png");
    let good = archive(&[
        ("content.xml", xml.as_bytes()),
        ("Images/picture.png", b"payload"),
    ]);
    let package = load(Cursor::new(&good)).unwrap();
    let mut dishonest = good.clone();
    let at = last_sig(&dishonest, CENTRAL);
    dishonest[at + 24..at + 28].copy_from_slice(&1u32.to_le_bytes());
    assert!(read_image_assets(Cursor::new(dishonest), &package).is_err());
    let mut dishonest_xml = base();
    let at = last_sig(&dishonest_xml, CENTRAL);
    dishonest_xml[at + 24..at + 28].copy_from_slice(&1u32.to_le_bytes());
    assert!(load(Cursor::new(dishonest_xml)).is_err());

    let too_large = vec![0; 12 * 1024 * 1024 + 1];
    let bytes = archive(&[
        ("content.xml", xml.as_bytes()),
        ("Images/picture.png", &too_large),
    ]);
    let error = read_image_assets(Cursor::new(bytes), &package).unwrap_err();
    assert!(error.contains("image byte budget"), "{error}");
    let empty = archive(&[("content.xml", xml.as_bytes()), ("Images/picture.png", b"")]);
    assert!(
        read_image_assets(Cursor::new(empty), &package)
            .unwrap_err()
            .contains("empty internal image")
    );
}

#[test]
fn bounds_xml_nodes_and_declares_version_and_schema() {
    let huge = CONTENT.replace(
        "<rounds>",
        &format!("<tags>{}</tags><rounds>", "<tag/>".repeat(200_001)),
    );
    assert!(huge.len() < 2 * 1024 * 1024);
    reject(archive(&[("content.xml", huge.as_bytes())]), "nodes limit");
    let v5_dot_zero = CONTENT.replace("version=\"5\"", "version=\"5.0\"");
    assert_eq!(
        load(Cursor::new(archive(&[(
            "content.xml",
            v5_dot_zero.as_bytes()
        )])))
        .unwrap()
        .version,
        5
    );
    let v4 = CONTENT.replace("version=\"5\"", "version=\"4\"");
    reject(
        archive(&[("content.xml", v4.as_bytes())]),
        "unsupported package version",
    );
    let schema = CONTENT.replace("siq_5.xsd", "siq_4.xsd");
    reject(
        archive(&[("content.xml", schema.as_bytes())]),
        "v5 SIQ package root",
    );
}

#[test]
fn bounded_deterministic_mutation_corpus_never_panics() {
    let original = base();
    for end in (0..original.len()).step_by(7) {
        assert!(
            load(Cursor::new(&original[..end])).is_err(),
            "truncated at {end}"
        );
    }
    let mut state = 0x7d93_d5e1u32;
    for _ in 0..1024 {
        let mut bytes = original.clone();
        // Fixed xorshift seed; mutate one to four bytes in a small real ZIP.
        for _ in 0..=state % 4 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let at = state as usize % bytes.len();
            bytes[at] ^= (state >> 24) as u8 | 1;
        }
        if let Ok(package) = load(Cursor::new(bytes)) {
            assert!(si_trace::validate_trace(&package.model_trace()).is_ok());
        }
    }
}

#[test]
fn unique_image_assets_share_the_pack_budget_while_repeated_refs_are_deduplicated() {
    let payload = vec![0; 12 * 1024 * 1024];
    let names: Vec<_> = (0..6).map(|i| format!("Images/picture{i}.png")).collect();
    let question_template = r#"<question price="100"><params><param name="question" type="content"><item type="image" isRef="True">pictureNUM.png</item></param></params><right><answer>image</answer></right></question>"#;
    let questions: String = (0..6)
        .map(|i| question_template.replace("NUM", &i.to_string()))
        .collect();
    let xml = CONTENT.replace("<questions>", &format!("<questions>{questions}"));
    let mut entries = vec![("content.xml", xml.as_bytes())];
    for name in &names {
        entries.push((name.as_str(), payload.as_slice()));
    }
    let bytes = archive(&entries);
    let package = load(Cursor::new(&bytes)).unwrap();
    assert_eq!(package.image_refs().len(), 6);
    let error = read_image_assets(Cursor::new(bytes), &package).unwrap_err();
    assert!(error.contains("image byte budget"), "{error}");
    let repeated = question_template.replace("NUM", "0").repeat(12);
    let xml = CONTENT.replace("<questions>", &format!("<questions>{repeated}"));
    let bytes = archive(&[
        ("content.xml", xml.as_bytes()),
        ("Images/picture0.png", b"single payload"),
    ]);
    let package = load(Cursor::new(&bytes)).unwrap();
    assert_eq!(package.image_refs().len(), 1);
    assert_eq!(
        read_image_assets(Cursor::new(bytes), &package)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn accepts_zero_attribute_dos_directory_markers_from_real_pack_layouts() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("content.xml", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(CONTENT.as_bytes()).unwrap();
    writer
        .add_directory("Audio/", SimpleFileOptions::default())
        .unwrap();
    writer
        .add_directory("Images/", SimpleFileOptions::default())
        .unwrap();
    let mut bytes = writer.finish().unwrap().into_inner();
    let headers: Vec<_> = bytes
        .windows(CENTRAL.len())
        .enumerate()
        .filter_map(|(i, value)| (value == CENTRAL).then_some(i))
        .collect();
    for at in headers.into_iter().skip(1) {
        bytes[at + 5] = 0; // DOS creator
        bytes[at + 38..at + 42].fill(0); // zero external attributes
    }
    let package = load(Cursor::new(bytes)).unwrap();
    assert!(package.media.audio.is_empty());
    assert!(package.media.images.is_empty());
    assert!(package.missing_media().is_empty());
}
