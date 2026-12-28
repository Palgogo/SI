#!/usr/bin/env python3
"""Exercise real, locally authorized SIQ audio/video members through si-media-play.

No fixture contents, filenames, questions, private paths, raw decoder errors,
screenshots, or extracted clips are included in output. Never run this script
against a corpus you lack permission to use; never upload the private inputs.
"""
import argparse
from collections import Counter
from dataclasses import dataclass
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import tempfile
import threading
import time
from urllib.parse import unquote
import zipfile

MAX_CLIP = 512 * 1024 * 1024
AUDIO_EXT = {".mp3", ".wav", ".ogg", ".oga", ".opus", ".flac", ".m4a", ".aac", ".wma"}
VIDEO_EXT = {".mp4", ".m4v", ".mkv", ".webm", ".avi", ".mov", ".ogv", ".wmv", ".mpeg", ".mpg"}


@dataclass(frozen=True)
class Sample:
    pack: Path
    raw_member: str
    reference: str
    kind: str
    extension: str
    signature: str
    audio: bool
    video: bool


class TestFailure(Exception):
    """Fixed diagnostic categories only; no private paths or raw helper output."""


def extract(pack, member, output):
    # The caller chooses the destination. Never extract an archive-supplied path.
    with zipfile.ZipFile(pack) as archive:
        info = archive.getinfo(member)
        if not 0 < info.file_size <= MAX_CLIP or info.is_dir():
            raise TestFailure("invalid member size")
        with archive.open(info) as source, output.open("wb") as target:
            copied = 0
            while chunk := source.read(1024 * 1024):
                copied += len(chunk)
                if copied > info.file_size:
                    raise TestFailure("member size mismatch")
                target.write(chunk)
            if copied != info.file_size:
                raise TestFailure("member size mismatch")


def probe(path):
    result = subprocess.run(
        ["ffprobe", "-v", "error", "-protocol_whitelist", "file,pipe",
         "-show_entries", "stream=codec_name,codec_type,pix_fmt:stream_disposition=attached_pic",
         "-of", "json", str(path)],
        capture_output=True, timeout=20,
    )
    if result.returncode:
        raise TestFailure("ffprobe could not classify member")
    streams = json.loads(result.stdout)["streams"]
    audio = any(s.get("codec_type") == "audio" for s in streams)
    video = any(
        s.get("codec_type") == "video" and not s.get("disposition", {}).get("attached_pic")
        for s in streams
    )
    labels = []
    for s in streams:
        kind, codec = s.get("codec_type", "unknown"), s.get("codec_name", "unknown")
        pixel = s.get("pix_fmt", "")
        if not all(re.fullmatch(r"[a-zA-Z0-9_]*", x) for x in (kind, codec, pixel)):
            raise TestFailure("unrecognized stream metadata")
        label = f"{kind}:{codec}" + (f":{pixel}" if pixel else "")
        if s.get("disposition", {}).get("attached_pic"):
            label += ":cover"
        labels.append(label)
    return "+".join(sorted(labels)), audio, video


def inventory(packs, directory, per_group, per_pack):
    groups = Counter()
    chosen_counts = Counter()
    selected = []
    errors = Counter()
    for pack in packs:
        try:
            with zipfile.ZipFile(pack) as archive:
                entries = sorted(archive.infolist(), key=lambda i: i.filename)
        except (OSError, zipfile.BadZipFile):
            errors["archive unreadable"] += 1
            continue
        for info in entries:
            if info.is_dir():
                continue
            try:
                member = unquote(info.filename, errors="strict")
                folder, _, ref = member.partition("/")
                ext = Path(ref).suffix.lower()
                if folder not in ("Audio", "Video"):
                    continue
                kind = "audio" if folder == "Audio" else "video"
                valid = AUDIO_EXT if kind == "audio" else VIDEO_EXT
                if ext not in valid:
                    errors["unsupported media extension"] += 1
                    continue
                probe_path = directory / ("probe" + ext)
                try:
                    extract(pack, info.filename, probe_path)
                    signature, audio, video = probe(probe_path)
                finally:
                    probe_path.unlink(missing_ok=True)
                if kind == "audio" and not audio or kind == "video" and not video:
                    raise TestFailure("member has no expected stream")
                label = f"{kind}:{ext}:{signature}"
                groups[label] += 1
                key = (pack if per_pack else None, label)
                if per_group is None or chosen_counts[key] < per_group:
                    selected.append(Sample(pack, info.filename, ref, kind, ext,
                                           label, audio, video))
                    chosen_counts[key] += 1
            except TestFailure as err:
                errors[str(err)] += 1
            except (OSError, TimeoutError, subprocess.TimeoutExpired, ValueError,
                    KeyError, zipfile.BadZipFile, RuntimeError):
                errors["member unreadable or classification timed out"] += 1
    return selected, groups, errors


class Session:
    def __init__(self, binary, args):
        self.lines = queue.Queue()
        self.process = subprocess.Popen(
            [str(binary), *map(str, args)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True, bufsize=1,
            env={**os.environ, "SI_MEDIA_TEST_SINKS": "1", "SI_MEDIA_TEST_XIMAGE": "0"},
        )
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()

    def read(self):
        try:
            for line in self.process.stdout:
                self.lines.put(line.strip())
        finally:
            self.lines.put(None)

    def wait(self, needle, timeout=12):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                line = self.lines.get(timeout=max(0, deadline - time.monotonic()))
            except queue.Empty:
                break
            if line is None:
                raise TestFailure("helper exited before confirmation")
            if line.startswith("SI_MEDIA_ERROR"):
                raise TestFailure("helper reported playback or extraction error")
            if needle in line:
                return line
        raise TestFailure("helper confirmation timed out")

    def send(self, command):
        try:
            self.process.stdin.write(command + "\n")
            self.process.stdin.flush()
        except (OSError, ValueError):
            raise TestFailure("helper input closed") from None

    def command(self, command):
        self.send(command)
        self.wait("SI_MEDIA_STATUS Command accepted: " + command.split()[0])

    def status(self):
        self.send("status")
        timing = self.wait("position_ms=")
        position = re.search(r"position_ms=Some\((\d+)\)", timing)
        duration = re.search(r"duration_ms=Some\((\d+)\)", timing)
        data = self.wait("DECODE ")
        counters = {key: int(value) for key, value in re.findall(r"(\w+)=(\d+)", data)}
        self.wait("SI_MEDIA_STATUS Command accepted: status")
        return (int(position[1]) if position else None,
                int(duration[1]) if duration else None,
                counters["audio_raw"], counters["video_raw"],
                counters["audio_bytes"], counters["video_bytes"])

    def close(self):
        if self.process.poll() is None:
            try:
                self.send("quit")
                self.process.wait(timeout=5)
            except (TestFailure, subprocess.TimeoutExpired):
                self.process.kill()
                self.process.wait(timeout=5)
        self.thread.join(timeout=3)
        self.process.stdin.close()
        self.process.stdout.close()


def require(condition, category):
    if not condition:
        raise TestFailure(category)


def decoded(status, sample, previous=None):
    if previous is None:
        previous = (None, None, 0, 0, 0, 0)
    if sample.audio and not (status[2] > previous[2] and status[4] > previous[4]):
        return False
    if sample.kind == "video" and not (status[3] > previous[3] and status[5] > previous[5]):
        return False
    # Cover art or unexpected video cannot create a video/visualizer in audio mode.
    require(sample.kind != "audio" or status[3] == 0, "audio mode emitted video buffers")
    require(sample.audio or status[2] == 0, "silent video emitted audio buffers")
    return True


def play(binary, args, sample):
    s = Session(binary, args)
    try:
        s.wait("StateChanged(Playing)")
        deadline = time.monotonic() + 8
        while True:
            start = s.status()
            if start[0] is not None and decoded(start, sample):
                break
            require(time.monotonic() < deadline, "decoded buffers absent")
            time.sleep(.10)
        require(start[1] is not None, "duration missing")
        # A sub-second clip may reach EOS before a human could pause it.
        # Require decoded samples and clean exit, but do not pretend its
        # transport lifecycle could be meaningfully exercised.
        if start[1] < 1800:
            s.send("quit")
            require(s.process.wait(timeout=5) == 0, "unclean short-clip exit")
            return "decode-only-short"
        s.command("pause")
        s.wait("StateChanged(Paused)")
        time.sleep(.15)
        paused = s.status()
        time.sleep(.25)
        stable = s.status()
        require(paused[0] is not None and stable[0] is not None
                and abs(stable[0] - paused[0]) <= 100, "paused clock advanced")
        require(stable[2] - paused[2] <= 1 and stable[3] - paused[3] <= 1,
                "paused decode advanced")
        target = min(start[1] // 2, max(100, start[1] - 1000))
        s.command("seek " + str(target))
        deadline = time.monotonic() + 6
        while True:
            seeked = s.status()
            if seeked[0] is not None and abs(seeked[0] - target) <= 500:
                break
            require(time.monotonic() < deadline, "seek position did not converge")
            time.sleep(.10)
        s.command("play")
        s.wait("StateChanged(Playing)")
        deadline = time.monotonic() + 8
        while True:
            resumed = s.status()
            if decoded(resumed, sample, seeked):
                break
            require(time.monotonic() < deadline, "no decoded buffers after resume")
            time.sleep(.10)
        s.command("stop")
        stopped = s.status()
        time.sleep(.25)
        later = s.status()
        require(later[2] - stopped[2] <= 1 and later[3] - stopped[3] <= 1,
                "stopped decode advanced")
        s.command("play")
        s.wait("StateChanged(Playing)")
        deadline = time.monotonic() + 8
        while True:
            replay = s.status()
            if decoded(replay, sample, later):
                break
            require(time.monotonic() < deadline, "no decoded buffers after replay")
            time.sleep(.10)
        s.send("quit")
        require(s.process.wait(timeout=5) == 0, "unclean helper exit")
        return "decode-pause-seek-resume-stop-replay"
    finally:
        s.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="built or installed si-media-play/sigame-rust-media")
    parser.add_argument("corpus", type=Path, help="private directory of original .siq packs")
    parser.add_argument("--per-group", type=int, default=1, help="representatives per codec signature")
    parser.add_argument("--per-pack", action="store_true", help="select representatives within each pack")
    parser.add_argument("--all", action="store_true", help="exercise every audio/video file (may take a long time)")
    parser.add_argument("--mode", choices=["siq", "file", "both"], default="both")
    args = parser.parse_args()
    if args.per_group < 1:
        parser.error("--per-group must be positive")
    packs = sorted(args.corpus.glob("*.siq"))
    if not packs:
        parser.error("no SIQ packs in corpus")
    results = Counter()
    failures = Counter()
    with tempfile.TemporaryDirectory(prefix="sigame-private-media-") as temp:
        directory = Path(temp)
        selected, groups, inventory_errors = inventory(
            packs, directory, None if args.all else args.per_group, args.per_pack)
        print(json.dumps({"packs": len(packs), "classified": sum(groups.values()),
                          "groups": groups, "selected": len(selected),
                          "inventory_failures": inventory_errors}, sort_keys=True), flush=True)
        for sample in selected:
            modes = ("siq", "file") if args.mode == "both" else (args.mode,)
            for mode in modes:
                path = directory / ("sample" + sample.extension)
                try:
                    if mode == "file":
                        extract(sample.pack, sample.raw_member, path)
                        commands = ["file", sample.kind, path]
                    else:
                        commands = ["siq", sample.kind, sample.pack.resolve(), sample.reference]
                    result = play(args.binary.resolve(), commands, sample)
                    results[f"{mode}:{sample.signature}:{result}"] += 1
                except TestFailure as err:
                    failures[f"{mode}:{sample.signature}:{err}"] += 1
                except (OSError, KeyError, ValueError, subprocess.TimeoutExpired, zipfile.BadZipFile):
                    failures[f"{mode}:{sample.signature}:execution failed"] += 1
                finally:
                    path.unlink(missing_ok=True)
    total = sum(results.values()) + sum(failures.values())
    print(json.dumps({"passed": sum(results.values()), "attempted": total,
                      "results": results, "failures": failures}, sort_keys=True), flush=True)
    return int(not selected or bool(inventory_errors) or bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
