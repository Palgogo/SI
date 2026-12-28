#!/usr/bin/env python3
"""Independent original simultaneous-media corpus; no external media."""
import argparse
import hashlib
import json
from pathlib import Path
from urllib.parse import quote

from generate import ffmpeg, pack


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    assets = root / "assets"
    assets.mkdir(exist_ok=True)
    # Distinct geometry and patterns, rather than variants of the same bars,
    # permit independent matching of each screen item and anti-leakage checks.
    for name, source, codec in [
        ("left question.png", "testsrc2=size=480x270:rate=1", "png"),
        ("right question.jpg", "rgbtestsrc=size=240x320:rate=1", "mjpeg"),
        ("left answer.jpg", "smptehdbars=size=480x270:rate=1", "mjpeg"),
        ("right answer.png", "testsrc=size=240x320:rate=1", "png"),
    ]:
        ffmpeg(assets / name, source, "-frames:v", "1", "-c:v", codec)
    for name, frequency in [("question tone.wav", 440), ("answer tone.ogg", 880)]:
        ffmpeg(assets / name, f"sine=frequency={frequency}:sample_rate=16000", "-t", "4",
               "-c:a", "pcm_s16le" if name.endswith(".wav") else "libvorbis")
    for name, source in [("clip one.mp4", "testsrc2"), ("clip two.mp4", "smptebars")]:
        ffmpeg(assets / name, f"{source}=size=160x96:rate=15", "-t", "4",
               "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "15")

    folders = {".png": "Images", ".jpg": "Images", ".wav": "Audio",
               ".ogg": "Audio", ".mp4": "Video"}
    entries = {f"{folders[p.suffix]}/{quote(p.name)}": p.read_bytes()
               for p in sorted(assets.iterdir()) if p.suffix in folders}

    # Existing pack() sets the first N-1 wait flags false, final one true.
    # Case 400 deliberately interleaves audio and text between screen images.
    questions = [
        ([("image", "left question.png"), ("image", "right question.jpg")],
         [("image", "left answer.jpg"), ("image", "right answer.png")]),
        ([("image", "left question.png"), ("audio", "question tone.wav")],
         [("audio", "answer tone.ogg"), ("image", "right answer.png")]),
        ([("text", "Caption with question image and tone"), ("audio", "question tone.wav"),
          ("image", "right question.jpg")],
         [("image", "left answer.jpg"), ("audio", "answer tone.ogg"),
          ("text", "Caption after answer image and tone")]),
        ([("image", "left question.png"), ("audio", "question tone.wav"),
          ("text", "Caption between two pictures"), ("image", "right question.jpg")],
         [("text", "Caption before two answer pictures"), ("image", "left answer.jpg"),
          ("image", "right answer.png"), ("audio", "answer tone.ogg")]),
    ]
    pack(root / "multi-asset-matrix.siq", questions, entries)
    unsupported = {
        "multi-asset-two-videos.siq":
            [([("video", "clip one.mp4"), ("video", "clip two.mp4")], None)],
        "multi-asset-image-video.siq":
            [([("image", "left question.png"), ("video", "clip one.mp4")], None)],
        "multi-asset-two-audios.siq":
            [([("image", "left question.png"), ("audio", "question tone.wav"),
               ("audio", "answer tone.ogg")], None)],
        "multi-asset-five-images.siq":
            [([("image", "left question.png"), ("image", "right question.jpg"),
               ("image", "left answer.jpg"), ("image", "right answer.png"),
               ("image", "left question.png")], None)],
        "multi-asset-unsupported-answer.siq":
            [(("text", "Do not silently discard the second answer video"),
              [("video", "clip one.mp4"), ("video", "clip two.mp4")])],
    }
    for name, cases in unsupported.items():
        pack(root / name, cases, entries)
    manifest = {
        "multi_asset_questions": questions,
        "unsupported_packs": list(unsupported),
        "archive_entries": {name: {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
                            for name, data in entries.items()},
        "packs": sorted(p.name for p in root.glob("*.siq")),
    }
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)
