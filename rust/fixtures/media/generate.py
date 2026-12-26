#!/usr/bin/env python3
"""Generate original test patterns/tones and SIQ v5 packages; no external media."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET
import zipfile
from urllib.parse import quote

NS = "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"
ET.register_namespace("", NS)

def child(parent, tag, attrib=None, text=None):
    e = ET.SubElement(parent, f"{{{NS}}}{tag}", attrib or {})
    e.text = text
    return e

def pack(path, questions, entries, *, simultaneous=True):
    package = ET.Element(f"{{{NS}}}package", {"name": "Synthetic media matrix", "version": "5",
        "id": "6ed44be1-1162-41c9-9822-424242424242", "language": "en-US"})
    themes = child(child(child(package, "rounds"), "round", {"name": "Media"}), "themes")
    for number, (prompt, answer) in enumerate(questions, 1):
        if (number - 1) % 5 == 0:
            theme = child(themes, "theme", {"name": f"Formats {(number - 1) // 5 + 1}"})
            qs = child(theme, "questions")
        q = child(qs, "question", {"price": str(number * 100)})
        params = child(q, "params")
        for role, item in (("question", prompt), ("answer", answer)):
            if item is None:
                continue
            items = item if isinstance(item, list) else [item]
            param = child(params, "param", {"name": role, "type": "content"})
            for index, item in enumerate(items):
                kind, value = item[:2]
                # Explicit boolean permits sequences of simultaneous batches
                # and the C# trailing-no-wait case; legacy fixtures retain
                # their existing implicit grouping.
                wait = item[2] if len(item) == 3 else not (simultaneous and index < len(items) - 1)
                attrib = {} if kind == "text" else {"type": kind, "isRef": "True"}
                if not wait:
                    attrib["waitForFinish"] = "False"
                child(param, "item", attrib, value)
        child(child(q, "right"), "answer", text=f"Synthetic answer {number}")
    xml = ET.tostring(package, encoding="utf-8", xml_declaration=True)
    with zipfile.ZipFile(path, "w") as archive:
        # The C# reference reader accepts ordinary content-type metadata.
        # This is generated, not a copied package or protected media.
        types = b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /><Default Extension="png" ContentType="image/png" /><Default Extension="jpg" ContentType="image/jpeg" /><Default Extension="mp4" ContentType="video/mp4" /><Default Extension="webm" ContentType="video/webm" /><Default Extension="wav" ContentType="audio/wav" /><Default Extension="ogg" ContentType="audio/ogg" /></Types>'
        for name, data in [("content.xml", xml), ("[Content_Types].xml", types), *sorted(entries.items())]:
            info = zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)

def ffmpeg(output, pattern, *args):
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", pattern, "-map_metadata", "-1", "-fflags", "+bitexact",
        "-threads", "1", *args, str(output)], check=True)

def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    assets = root / "assets"
    assets.mkdir(exist_ok=True)
    ffmpeg(assets / "question.png", "testsrc2=size=160x96:rate=1", "-frames:v", "1", "-c:v", "png")
    ffmpeg(assets / "answer.jpg", "smptebars=size=96x160:rate=1", "-frames:v", "1", "-q:v", "2")
    ffmpeg(assets / "question.jpg", "testsrc2=size=120x160:rate=1", "-frames:v", "1", "-q:v", "2")
    ffmpeg(assets / "answer.png", "smptebars=size=192x108:rate=1", "-frames:v", "1", "-c:v", "png")
    for name, pattern in [("question clip.mp4", "testsrc2"), ("answer.mp4", "smptebars")]:
        ffmpeg(assets / name, f"{pattern}=size=160x96:rate=15", "-t", "4", "-c:v", "libx264",
            "-pix_fmt", "yuv420p", "-g", "15", "-movflags", "+faststart")
    for name, pattern in [("question.webm", "testsrc2"), ("answer.webm", "smptebars")]:
        ffmpeg(assets / name, f"{pattern}=size=160x96:rate=15", "-t", "4", "-c:v", "libvpx",
            "-pix_fmt", "yuv420p", "-g", "15", "-b:v", "120k", "-deadline", "good", "-cpu-used", "2")
    for name, frequency in [("question.wav", 440), ("answer.ogg", 880), ("question.ogg", 523), ("answer.wav", 659)]:
        ffmpeg(assets / name, f"sine=frequency={frequency}:sample_rate=16000", "-t", "4",
            "-c:a", "pcm_s16le" if name.endswith(".wav") else "libvorbis")
    folders = {".png": "Images", ".jpg": "Images", ".mp4": "Video", ".webm": "Video", ".wav": "Audio", ".ogg": "Audio"}
    entries = {f"{folders[p.suffix]}/{quote(p.name)}": p.read_bytes() for p in sorted(assets.iterdir()) if p.suffix in folders}
    q = [
        (("image", "question.png"), ("image", "answer.jpg")),
        (("image", "question.jpg"), ("image", "answer.png")),
        (("video", "question clip.mp4"), ("video", "answer.webm")),
        (("video", "question.webm"), ("video", "answer.mp4")),
        (("audio", "question.wav"), ("audio", "answer.ogg")),
        (("audio", "question.ogg"), ("audio", "answer.wav")),
        (("text", "Text prompt: reveal an image"), ("image", "answer.png")),
        (("image", "question.png"), ("text", "Text after image")),
        (("text", "Text prompt: reveal a video"), ("video", "answer.mp4")),
        (("video", "question.webm"), ("text", "Text after video")),
        (("image", "question.jpg"), ("video", "answer.webm")),
        (("video", "question clip.mp4"), ("image", "answer.jpg")),
        (("audio", "question.ogg"), ("image", "answer.png")),
        (("text", "Text prompt: reveal an audio tone"), ("audio", "answer.wav")),
        (("text", "Regular text question"), None),
    ]
    pack(root / "media-matrix.siq", q, entries)
    captions = [
        ([("text", "Caption with PNG"), ("image", "question.png")],
         [("text", "Caption with MP4 answer"), ("video", "answer.mp4")]),
        ([("video", "question clip.mp4"), ("text", "Caption after video")],
         [("image", "answer.jpg"), ("text", "Caption after JPEG answer")]),
        ([("text", "Caption with WAV"), ("audio", "question.wav")],
         [("audio", "answer.ogg"), ("text", "Caption after OGG answer")]),
        ([("image", "question.jpg"), ("text", "Caption after JPEG")],
         [("text", "Caption with PNG answer"), ("image", "answer.png")]),
        ([("audio", "question.ogg"), ("text", "Caption after OGG")],
         [("text", "Caption with WebM answer"), ("video", "answer.webm")]),
        (( "text", "Text-only prompt"), [("text", "Caption with WAV answer"), ("audio", "answer.wav")]),
    ]
    pack(root / "caption-matrix.siq", captions, entries)
    pack(root / "caption-sequential.siq", captions[:1], entries, simultaneous=False)
    sequences = [
        (
            [("text", "First clue Alpha", True),
             ("video", "question clip.mp4", True),
             ("text", "Question image clue", False), ("image", "question.jpg", True),
             ("audio", "question.wav", True),
             ("text", "Last prompt Omega", True)],
            [("text", "Answer introduction", True),
             ("audio", "answer.ogg", True),
             ("image", "answer.png", False), ("text", "Answer picture caption", True),
             ("video", "answer.webm", True)],
        ),
        (
            [("audio", "question.ogg", False), ("text", "Question tone caption", True),
             ("text", "Second final clue", True)],
            [("text", "Answer movie caption", False), ("video", "answer.mp4", True),
             ("text", "Answer summary", True)],
        ),
        (
            [("text", "Tail question clue", True), ("text", "Trailing no wait question", False)],
            [("text", "Waiting answer explanation", True), ("text", "Trailing no wait answer", False)],
        ),
    ]
    pack(root / "sequence-matrix.siq", sequences, entries)
    pack(root / "caption-two-media-unsupported.siq",
         [([("image", "question.png"), ("video", "question clip.mp4")], None)], entries)
    pack(root / "caption-three-items-unsupported.siq",
         [([("text", "Caption"), ("image", "question.png"), ("video", "question clip.mp4")], None)], entries)
    for kind, filename, folder in [("image", "broken.png", "Images"), ("video", "broken.mp4", "Video"),
                                    ("audio", "broken.wav", "Audio")]:
        bad = ((kind, filename), ("text", "Unused answer"))
        pack(root / f"corrupt-{kind}.siq", [bad], {f"{folder}/{filename}": b"not valid media"})
        pack(root / f"missing-{kind}.siq", [bad], {})
        pack(root / f"corrupt-answer-{kind}.siq", [(("text", "Reveal bad asset"), (kind, filename))],
             {f"{folder}/{filename}": b"not valid media"})
        pack(root / f"missing-answer-{kind}.siq", [(("text", "Reveal missing asset"), (kind, filename))], {})
    pack(root / "truncated-mp4.siq", [(("video", "truncated.mp4"), None)],
        {"Video/truncated.mp4": (assets / "question clip.mp4").read_bytes()[:64]})
    pack(root / "wrong-collection.siq", [(("video", "missing.mp4"), None)],
        {"Audio/missing.mp4": (assets / "question clip.mp4").read_bytes()})
    pack(root / "duplicate-decoded.siq", [(("video", "question clip.mp4"), None)],
        {"Video/question%20clip.mp4": (assets / "question clip.mp4").read_bytes(),
         "Video/question clip.mp4": (assets / "question clip.mp4").read_bytes()})
    manifest = {"questions": q, "caption_questions": captions, "sequence_questions": sequences, "archive_entries": {name: {"size": len(data),
        "sha256": hashlib.sha256(data).hexdigest()} for name, data in entries.items()},
        "packs": sorted(p.name for p in root.glob("*.siq"))}
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)
