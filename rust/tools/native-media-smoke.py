#!/usr/bin/env python3
"""Exercise the actual si-media-play process with real synchronized decode sinks."""
import argparse
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import threading
import time

class Session:
    def __init__(self, binary, args, log_dir):
        self.log = (log_dir / "stdout.log").open("w")
        self.err = (log_dir / "stderr.log").open("w")
        self.lines = queue.Queue()
        self.process = subprocess.Popen([str(binary), *map(str, args)], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=self.err, text=True, bufsize=1,
            env={**os.environ, "SI_MEDIA_TEST_SINKS": "1"})
        def read():
            for line in self.process.stdout:
                self.log.write(line)
                self.log.flush()
                self.lines.put(line.strip())
            self.lines.put(None)
        self.thread = threading.Thread(target=read, daemon=True)
        self.thread.start()

    def wait(self, needle, timeout=8, allow_error=False):
        deadline = time.monotonic() + timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise AssertionError(f"timeout waiting for {needle!r}")
            try:
                line = self.lines.get(timeout=remaining)
            except queue.Empty as e:
                raise AssertionError(f"timeout waiting for {needle!r}") from e
            assert line is not None, f"process exited waiting for {needle!r}"
            if needle in line:
                return line
            if line.startswith("SI_MEDIA_ERROR") and not allow_error:
                raise AssertionError(line)

    def send(self, command):
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()

    def command(self, command):
        self.send(command)
        self.wait("SI_MEDIA_STATUS Command accepted: " + command.split()[0])

    def status(self, kind):
        self.send("status")
        status = self.wait("position_ms=")
        position = re.search(r"position_ms=Some\((\d+)\)", status)
        duration = re.search(r"duration_ms=Some\((\d+)\)", status)
        data = self.wait("DECODE ")
        counters = {key: int(value) for key, value in re.findall(r"(\w+)=(\d+)", data)}
        self.wait("SI_MEDIA_STATUS Command accepted: status")
        return (int(position[1]) if position else None, int(duration[1]) if duration else None,
            counters[f"{kind}_raw"], counters[f"{kind}_bytes"])

    def close(self):
        try:
            if self.process.poll() is None:
                self.send("quit")
                self.process.wait(timeout=5)
        finally:
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=3)
            self.thread.join(timeout=3)
            self.log.close()
            self.err.close()

def valid(binary, args, kind, log_dir):
    log_dir.mkdir(parents=True)
    s = Session(binary, args, log_dir)
    try:
        # A requested play is not proof: wait for confirmed top-level Playing,
        # advancing clock and real post-decode raw audio/video buffers.
        s.wait("StateChanged(Playing)")
        deadline = time.monotonic() + 4
        while True:
            start = s.status(kind)
            if start[0] is not None and start[0] >= 180 and start[2] >= 2 and start[3] > 0:
                break
            assert time.monotonic() < deadline, f"no decoded playback: {start}"
            time.sleep(.10)
        assert start[1] is not None and 3800 <= start[1] <= 4250, start
        # Pause is a GStreamer bus transition; the clock and raw buffer counts
        # must stabilize, not just acknowledge a command.
        s.command("pause")
        s.wait("StateChanged(Paused)")
        time.sleep(.12)
        paused = s.status(kind)
        time.sleep(.25)
        paused_again = s.status(kind)
        assert paused[0] is not None and paused_again[0] is not None, (paused, paused_again)
        assert abs(paused_again[0] - paused[0]) <= 100, (paused, paused_again)
        assert paused_again[2] - paused[2] <= 1, (paused, paused_again)
        # Absolute and relative seek both work on a real seekable container.
        s.command("seek 1800")
        time.sleep(.25)
        seeked = s.status(kind)
        assert seeked[0] is not None and abs(seeked[0] - 1800) <= 400, seeked
        s.command("seek-relative 900")
        time.sleep(.25)
        relative = s.status(kind)
        assert relative[0] is not None and abs(relative[0] - 2700) <= 400, relative
        s.command("play")
        s.wait("StateChanged(Playing)")
        s.wait("SI_MEDIA_STATUS End of clip", timeout=7)
        # EOS is stopped automatically. Replay from zero, explicit stop and
        # replay again; test counters don't reset, so ensure actual new buffers.
        s.command("play")
        s.wait("StateChanged(Playing)")
        time.sleep(.2)
        replay = s.status(kind)
        assert replay[0] is not None and replay[0] < 1300, replay
        assert replay[2] > relative[2], (relative, replay)
        s.command("stop")
        stopped = s.status(kind)
        time.sleep(.25)
        stopped_again = s.status(kind)
        assert stopped_again[2] - stopped[2] <= 1, (stopped, stopped_again)
        s.command("play")
        s.wait("StateChanged(Playing)")
        time.sleep(.2)
        final = s.status(kind)
        assert final[2] > stopped_again[2], (stopped_again, final)
        s.send("quit")
        assert s.process.wait(timeout=5) == 0
        return {"start": start, "paused": paused_again, "absolute_seek": seeked,
            "relative_seek": relative, "replay": replay, "stopped": stopped_again,
            "final": final}
    finally:
        s.close()

def invalid(binary, args, log_dir, expected_error=None):
    log_dir.mkdir(parents=True)
    s = Session(binary, args, log_dir)
    try:
        error = s.wait("SI_MEDIA_ERROR", timeout=10)
        if expected_error:
            assert expected_error.lower() in error.lower(), error
        assert s.process.wait(timeout=5) != 0, "invalid asset exited successfully"
        return {"error": error}
    finally:
        s.close()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    binary, fixtures, output = args.binary.resolve(), args.fixtures.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    matrix = fixtures / "media-matrix.siq"
    report = {}
    cases = []
    for kind, names in [
        ("video", ["question clip.mp4", "answer.mp4", "question.webm", "answer.webm"]),
        ("audio", ["question.wav", "answer.wav", "question.ogg", "answer.ogg"]),
    ]:
        for name in names:
            label = name.replace(" ", "-").replace(".", "-")
            cases.append((f"siq-{label}", valid, (["siq", kind, matrix, name], kind)))
        for name in names[:1]:
            label = name.replace(" ", "-").replace(".", "-")
            cases.append((f"file-{label}", valid, (["file", kind, fixtures / "assets" / name], kind)))
    for kind, ext in [("video", "mp4"), ("audio", "wav")]:
        for prefix, expect in [("corrupt", None), ("corrupt-answer", None), ("missing", "missing media"), ("missing-answer", "missing media")]:
            label = f"{prefix}-{kind}"
            cases.append((label, invalid, (["siq", kind, fixtures / f"{label}.siq", f"broken.{ext}"], expect)))
    cases += [
        ("truncated-mp4", invalid, (["siq", "video", fixtures / "truncated-mp4.siq", "truncated.mp4"], None)),
        ("wrong-collection", invalid, (["siq", "video", fixtures / "wrong-collection.siq", "missing.mp4"], "missing media")),
        ("duplicate-decoded", invalid, (["siq", "video", fixtures / "duplicate-decoded.siq", "question clip.mp4"], "duplicate")),
        ("unsafe-reference", invalid, (["siq", "video", matrix, "../question clip.mp4"], "unsafe")),
        ("wrong-kind", invalid, (["siq", "audio", matrix, "question.webm"], "extension")),
    ]
    failed = []
    for label, fn, parameters in cases:
        paths = output / label
        print(f"RUN {label}", flush=True)
        try:
            if fn == valid:
                data = fn(binary, *parameters, paths)
            else:
                media_args, expect = parameters
                data = fn(binary, media_args, paths, expect)
            report[label] = {"result": "pass", **data}
            print(f"PASS {label}: {data}", flush=True)
        except Exception as e:
            failed.append(label)
            report[label] = {"result": "fail", "error": repr(e)}
            print(f"FAIL {label}: {e}", flush=True)
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"{len(cases) - len(failed)}/{len(cases)} cases passed", flush=True)
    if failed:
        raise SystemExit(f"Failed: {', '.join(failed)}")

if __name__ == "__main__":
    main()
