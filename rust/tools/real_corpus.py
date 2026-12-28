#!/usr/bin/env python3
"""Optional, local-only regression runner for user-authorized SIQ material.

Outputs only ordinal IDs, aggregate counts and fixed diagnostic codes. Never
prints subprocess diagnostics, OCR, archive names/references, or media bytes.
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import signal
import stat
import subprocess
import tempfile
import time
from urllib.parse import unquote
import xml.etree.ElementTree as ET
import zipfile


XML_LIMIT = 2 * 1024**2
MEDIA_LIMIT = 512 * 1024**2
ENTRY_LIMIT = 4096
FOLDERS = {"Audio": "audio", "Video": "video", "Images": "image"}
EXTENSIONS = {"jpg", "jpeg", "png", "webp", "avif", "gif", "mp3", "wav",
              "ogg", "oga", "opus", "flac", "m4a", "aac", "wma", "mp4",
              "m4v", "mkv", "webm", "avi", "mov", "ogv", "wmv", "mpeg", "mpg"}
NS = "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"


def diagnostic(raw):
    """Fixed codes, never a dynamic string from a pack or subprocess."""
    s = raw.lower()
    # Do NOT classify generic "display" text as preflight evidence: it could
    # occur in an actual parse/validation failure.
    if all(marker in s for marker in ("panicked at", "xnotsupported", "xopendisplayfailed")):
        return "display-unavailable"
    for needle, label in (
        ("unsupported xml element", "xml-element"), ("package logo", "logo"),
        ("non-regular zip entry", "zip-entry"), ("unsafe", "unsafe-reference"),
        ("duplicate", "duplicate"), ("missing referenced media", "missing-media"),
        ("missing media", "missing-media"), ("explicit media duration", "duration"),
        ("parameter type", "parameter-type"), ("numberset", "number-set"),
        ("placement or timing", "placement-timing"), ("html", "html"),
        ("empty final theme", "empty-final-theme"), ("final themes require a name and a question", "empty-final-theme"),
        ("only text and embedded media questions", "unsupported-content"), ("unsupported image", "image-format"),
        ("image", "image-error"), ("extension", "extension"),
        ("codec", "codec"), ("plugin", "plugin"), ("missing element", "plugin"),
        ("gstreamer", "gstreamer"), ("unsupported", "unsupported"),
        ("invalid", "invalid"), ("limit", "limit"),
    ):
        if needle in s:
            return label
    return "unclassified"


def private_env(extra=None):
    env = os.environ.copy()
    # Don't accidentally inherit a test sink or an overridden media helper.
    for key in ("SI_MEDIA_TEST_XIMAGE", "SI_MEDIA_TEST_SINKS", "SI_MEDIA_PLAYER",
                "WAYLAND_DISPLAY", "WAYLAND_SOCKET"):
        env.pop(key, None)
    if extra:
        env.update(extra)
    return env


def run_quiet(command, timeout, env=None):
    # stdout can be an entire model/engine answer trace. Discard it. Keep stderr
    # only in memory (capped after process completion), and never return it.
    try:
        p = subprocess.run([str(x) for x in command], stdin=subprocess.DEVNULL,
                           stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                           timeout=timeout, env=env)
    except subprocess.TimeoutExpired:
        return {"result": "timeout"}
    except OSError:
        return {"result": "unavailable"}
    if p.returncode == 0:
        return {"result": "pass"}
    return {"result": "fail", "code": diagnostic(p.stderr[:65536].decode("utf-8", "replace")),
            "exit": p.returncode}


def trace_counts(raw):
    """Validate terminal events and aggregate counts without emitting trace rows."""
    counts = Counter()
    accepted = {"driver.start", "OnPackageEnd", "driver.end",
                "OnQuestionStart", "OnQuestionEnd", "OnContentStart", "OnRound"}
    try:
        for line in raw.splitlines():
            event = json.loads(line).get("e")
            if event in accepted:
                counts[event] += 1
    except (ValueError, AttributeError, TypeError):
        return {"result": "fail", "code": "invalid-trace"}
    summary = {"round_events": counts["OnRound"],
               "questions_started": counts["OnQuestionStart"],
               "questions_ended": counts["OnQuestionEnd"],
               "content_batches": counts["OnContentStart"]}
    if (counts["driver.start"] != 1 or counts["driver.end"] != 1
            or counts["OnPackageEnd"] != 1 or counts["OnQuestionStart"] == 0
            or counts["OnQuestionStart"] != counts["OnQuestionEnd"]):
        return {"result": "fail", "code": "incomplete-trace", **summary}
    return {"result": "pass", **summary}


def engine_trace(engine, pack, timeout):
    # The trace contains game content. It lives only in memory and is reduced
    # to fixed counters; no temporary trace file, stdout log, or raw diagnostic.
    try:
        p = subprocess.run([str(engine), str(pack)], stdin=subprocess.DEVNULL,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
    except subprocess.TimeoutExpired:
        return {"result": "timeout"}
    except OSError:
        return {"result": "unavailable"}
    if p.returncode:
        return {"result": "fail", "code": diagnostic(p.stderr[:65536].decode("utf-8", "replace")),
                "exit": p.returncode}
    return trace_counts(p.stdout)


def preflight(host, pack, timeout):
    # No actual display. This is intentionally NOT native startup evidence.
    env = private_env({"WINIT_UNIX_BACKEND": "x11", "DISPLAY": ":65534"})
    result = run_quiet([host, "--selection-seconds", "0", pack, "QA1", "QA2"], timeout, env)
    if result.get("code") == "display-unavailable" and result.get("exit") == 101:
        return {"result": "reached-display", "code": "display-unavailable"}
    if result["result"] == "pass":
        return {"result": "fail", "code": "unexpected-exit"}
    return result


@dataclass(frozen=True)
class Asset:
    pack: Path
    pack_id: int
    index: int
    member: str
    reference: str
    kind: str
    extension: str
    roles: tuple[str, ...]


def suffix(name):
    value = PurePosixPath(name).suffix.lower().lstrip(".")
    return value if value in EXTENSIONS else "other"


def local_name(tag):
    return tag.rpartition("}")[2]


def safe_regular(info):
    mode = info.external_attr >> 16
    return not info.is_dir() and (info.create_system != 3 or
            stat.S_IFMT(mode) in (0, stat.S_IFREG)) and 0 < info.file_size <= MEDIA_LIMIT


def inspect_pack(pack, pack_id):
    """Return sanitized inventory + exact internal selection handles (memory only)."""
    try:
        with zipfile.ZipFile(pack) as z:
            infos = z.infolist()
            if len(infos) > ENTRY_LIMIT:
                return {"result": "fail", "code": "entry-limit"}, []
            xml = z.getinfo("content.xml")
            if xml.file_size > XML_LIMIT:
                return {"result": "fail", "code": "xml-limit"}, []
            xml_data = z.read(xml)
            if b"<!DOCTYPE" in xml_data.upper() or b"<!ENTITY" in xml_data.upper():
                return {"result": "fail", "code": "xml-dtd"}, []
            root = ET.fromstring(xml_data)
            names = Counter(unquote(i.filename) for i in infos)
            roles = defaultdict(set)
            for p in root.iter():
                if local_name(p.tag) != "param" or p.get("name") not in ("question", "answer"):
                    continue
                for item in p:
                    kind = item.get("type")
                    folder = {"audio": "Audio", "video": "Video", "image": "Images"}.get(kind)
                    if local_name(item.tag) == "item" and folder and item.get("isRef", "").lower() == "true":
                        roles[folder + "/" + (item.text or "")].add(p.get("name"))
            assets = []
            for index, info in enumerate(infos):
                name = unquote(info.filename)
                prefix, sep, reference = name.partition("/")
                if (not sep or prefix not in FOLDERS or not safe_regular(info)
                        or names[name] != 1):
                    continue
                assets.append(Asset(pack, pack_id, index, info.filename, reference,
                                    FOLDERS[prefix], suffix(reference),
                                    tuple(sorted(roles.get(name, {"unreferenced"})))))
            counts = Counter(a.extension for a in assets)
            counts_by_role = Counter(f"{a.kind}:{role}" for a in assets for role in a.roles)
            return {"result": "pass", "entries": len(infos),
                    "questions": sum(local_name(e.tag) == "question" for e in root.iter()),
                    "rounds": sum(local_name(e.tag) == "round" for e in root.iter()),
                    "media_by_extension": dict(sorted(counts.items())),
                    "assets_by_role": dict(sorted(counts_by_role.items())),
                    "unresolved_role_references": sum(n not in names or names[n] != 1 for n in roles)}, assets
    except (OSError, KeyError, ValueError, RuntimeError, zipfile.BadZipFile, ET.ParseError):
        return {"result": "fail", "code": "inventory-read"}, []


def copy_member(asset, destination):
    with zipfile.ZipFile(asset.pack) as z:
        info = z.infolist()[asset.index]
        if info.filename != asset.member or not safe_regular(info):
            raise ValueError("archive changed")
        with z.open(info) as src, destination.open("wb") as dst:
            remaining = info.file_size
            while remaining:
                data = src.read(min(remaining, 1024**2))
                if not data:
                    raise ValueError("short archive entry")
                dst.write(data)
                remaining -= len(data)
            if src.read(1):
                raise ValueError("excess archive entry")


def select_assets(assets):
    # Pick a representative ORIGINAL member for each role/kind/extension.
    # Stable ordering: sorted pack paths, ZIP index. Codec-specific AV testing
    # lives in the separate private media audit tool.
    chosen = {}
    for asset in assets:
        for role in asset.roles:
            key = asset.kind, role, asset.extension
            if key not in chosen:
                chosen[key] = asset
    unique = defaultdict(list)
    for (_, role, _), asset in chosen.items():
        unique[(asset.pack_id, asset.index)].append(role)
    selected = {(a.pack_id, a.index): a for a in chosen.values()}
    return [(selected[key], sorted(unique[key])) for key in sorted(selected)]


def terminate_group(p):
    # Native host can spawn a decoder. Retire only the process group we own.
    try:
        os.killpg(p.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        p.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        p.wait(timeout=3)


def make_image_pack(asset, temporary):
    """Minimal neutral SIQ using the EXACT selected image bytes, not a stand-in."""
    clip = temporary / "original-image"
    copy_member(asset, clip)
    ext = asset.extension if asset.extension != "other" else "bin"
    alias = "sample." + ext
    root = ET.Element("package", {"name": "Private sample", "version": "5", "xmlns": NS})
    rounds = ET.SubElement(root, "rounds")
    rnd = ET.SubElement(rounds, "round", {"name": "Local check"})
    theme = ET.SubElement(ET.SubElement(rnd, "themes"), "theme", {"name": "Sample"})
    q = ET.SubElement(ET.SubElement(theme, "questions"), "question", {"price": "100"})
    params = ET.SubElement(q, "params")
    for role in ("question", "answer"):
        param = ET.SubElement(params, "param", {"name": role, "type": "content"})
        ET.SubElement(param, "item", {"type": "image", "isRef": "true"}).text = alias
    ET.SubElement(ET.SubElement(q, "right"), "answer").text = "QA"
    pack = temporary / "sample.siq"
    with zipfile.ZipFile(pack, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("content.xml", ET.tostring(root, encoding="utf-8", xml_declaration=True))
        z.write(clip, arcname="Images/" + alias)
    clip.unlink()
    return pack


def xcmd(*args, input=None):
    return subprocess.run(args, input=input, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          timeout=10, check=True).stdout


def window_ids(title, pid=None):
    # Restrict to windows bearing the expected fixed title and, if supplied,
    # launched process PID. The dedicated Xvfb session must have no other host.
    try:
        args = ["xdotool", "search", "--onlyvisible"]
        if pid is not None:
            args += ["--all", "--pid", str(pid)]
        args += ["--name", "^" + title + "$"]
        return xcmd(*args).decode().split()
    except subprocess.CalledProcessError:
        return []


def wait_window(title, process, timeout):
    stop = time.monotonic() + timeout
    while time.monotonic() < stop and process.poll() is None:
        windows = window_ids(title)
        if len(windows) == 1:
            return windows[0]
        if len(windows) > 1:
            return None
        time.sleep(.2)
    return None


def ocr_host(window):
    # Rendered pixels are processed entirely in memory. OCR may contain quiz
    # answers: never save the PNG, return the text, or log an assertion.
    xcmd("xdotool", "windowraise", window)
    xcmd("xdotool", "windowfocus", window)
    geom = dict(line.split("=", 1) for line in
                xcmd("xdotool", "getwindowgeometry", "--shell", window).decode().splitlines()
                if "=" in line)
    crop = f"{int(geom['WIDTH'])}x{int(geom['HEIGHT'])}+{int(geom['X'])}+{int(geom['Y'])}"
    # Crop the visible desktop after raising, avoiding stale pixels from
    # a window drawable after opening another top-level window.
    png = xcmd("import", "-window", "root", "-crop", crop, "+repage", "png:-")
    mask = xcmd("convert", "png:-", "-colorspace", "Gray", "-threshold", "55%",
                "-negate", "png:-", input=png)
    raw = xcmd("tesseract", "stdin", "stdout", "-l", "eng", "--psm", "11", "tsv", input=mask)
    rows = []
    for line in raw.decode("utf-8", "replace").splitlines()[1:]:
        cols = line.split("\t")
        if len(cols) == 12 and cols[-1].strip():
            rows.append((cols[-1].upper(), tuple(map(int, cols[6:10]))))
    # Phase text is in host header, not question/answer contents; constrain to
    # top portion of 1000x720 window to reduce mistaken private body matches.
    top = " ".join(word for word, (_, y, _, _) in rows if 45 <= y < 175)
    for phase in ("CHOOSE QUESTION", "SPECIAL QUESTION", "FINAL THEME ELIMINATION",
                  "FINAL WAGERS", "FINAL QUESTION", "ANSWER REVEALED", "GAME FINISHED",
                  "QUESTION"):
        if phase in top:
            return phase, rows
    return None, rows


def wait_phase(window, wanted, timeout):
    stop = time.monotonic() + timeout
    while time.monotonic() < stop:
        phase, rows = ocr_host(window)
        if phase in wanted:
            return phase, rows
        time.sleep(.25)
    return None, []


def host_smoke(host, pack, timeout, image_card=False):
    """Actual GUI opening, first selection/reveal, and normal EXIT in isolated X11."""
    report = {"result": "fail", "startup": False, "audience": False,
              "first_transition": False, "answer_reveal": False if image_card else None, "clean_exit": False}
    if any(shutil.which(x) is None for x in ("xdotool", "import", "convert", "tesseract")):
        return {"result": "unavailable", "code": "x11-tools"}
    if not os.environ.get("DISPLAY"):
        return {"result": "unavailable", "code": "display-unavailable"}
    if window_ids("SIGame Native Host") or window_ids("SIGame Player Board"):
        return {"result": "unavailable", "code": "occupied-display"}
    env = private_env({"WINIT_UNIX_BACKEND": "x11", "SI_MEDIA_TEST_SINKS": "1"})
    with tempfile.TemporaryFile() as err:
        try:
            p = subprocess.Popen([str(host), "--selection-seconds", "0", str(pack), "QA1", "QA2"],
                                 stdout=subprocess.DEVNULL, stderr=err, stdin=subprocess.DEVNULL,
                                 env=env, start_new_session=True)
        except OSError:
            return {"result": "unavailable", "code": "host-executable"}
        try:
            window = wait_window("SIGame Native Host", p, timeout)
            if not window:
                err.seek(0)
                report["code"] = diagnostic(err.read(65536).decode("utf-8", "replace")) if p.poll() is not None else "host-window-timeout"
                return report
            report["startup"] = True
            xcmd("xdotool", "windowsize", window, "1000", "720")
            xcmd("xdotool", "windowmove", window, "0", "0")
            phase, _ = wait_phase(window, {"CHOOSE QUESTION", "FINAL THEME ELIMINATION"}, timeout)
            if phase is None:
                report["code"] = "initial-phase-not-observed"
                return report
            xcmd("xdotool", "key", "b")
            board = wait_window("SIGame Player Board", p, timeout)
            if not board:
                report["code"] = "audience-window-timeout"
                return report
            report["audience"] = True
            xcmd("xdotool", "windowmove", board, "1080", "0")
            xcmd("xdotool", "windowraise", window)
            xcmd("xdotool", "windowfocus", window)
            xcmd("xdotool", "key", "n")
            wanted = ({"QUESTION", "SPECIAL QUESTION"} if phase == "CHOOSE QUESTION"
                      else {"FINAL WAGERS", "FINAL QUESTION"})
            phase, _ = wait_phase(window, wanted, timeout)
            if phase is None:
                report["code"] = "next-phase-not-observed"
                return report
            report["first_transition"] = True
            if image_card:
                # The private mini-card uses a known ordinary image question
                # and explicit image answer. Observe actual host phase changes.
                time.sleep(.35)
                xcmd("xdotool", "key", "n")
                phase, _ = wait_phase(window, {"ANSWER REVEALED"}, timeout)
                if phase is None:
                    report["code"] = "answer-phase-not-observed"
                    return report
                report["answer_reveal"] = True
            _, rows = ocr_host(window)
            matches = [xywh for word, xywh in rows if word == "EXIT" and xywh[1] < 60]
            if len(matches) != 1:
                report["code"] = "exit-control-not-observed"
                return report
            x, y, w, h = matches[0]
            xcmd("xdotool", "mousemove", "--window", window, str(x+w//2), str(y+h//2), "click", "1")
            if p.wait(timeout=7) != 0:
                report["code"] = "host-exit"
                return report
            if window_ids("SIGame Native Host") or window_ids("SIGame Player Board"):
                report["code"] = "window-retirement"
                return report
            report["clean_exit"] = True
            report["result"] = "pass"
            return report
        except (OSError, ValueError, KeyError, subprocess.SubprocessError):
            report["code"] = "x11-smoke-failure"
            return report
        finally:
            terminate_group(p)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, required=True, help="Local directory of authorized .siq files")
    parser.add_argument("--bin", type=Path, required=True, help="Installed or extracted preview bin/ directory")
    parser.add_argument("--expect-packs", type=int, help="Fail if corpus size differs")
    parser.add_argument("--timeout", type=float, default=45)
    parser.add_argument("--images", action="store_true", help="Preflight exact selected original image bytes in temporary neutral mini-cards")
    parser.add_argument("--gui", action="store_true", help="Actual native GUI smoke; run only in a dedicated Xvfb session")
    args = parser.parse_args()
    if args.timeout <= 0 or args.timeout > 180:
        parser.error("timeout must be in (0,180] seconds")
    if not args.corpus.is_dir() or not args.bin.is_dir():
        parser.error("corpus and bin must be directories")
    packs = sorted((p.resolve() for p in args.corpus.iterdir() if p.is_file() and not p.is_symlink()
                    and p.suffix.lower() == ".siq"), key=lambda p: p.name.casefold())
    if not packs or (args.expect_packs is not None and len(packs) != args.expect_packs):
        parser.error("wrong number of local SIQ files")
    model, engine, host = (args.bin.resolve() / ("sigame-rust-" + kind)
                           for kind in ("model", "engine", "host"))
    report = {"packs": [], "selected_assets": [],
              "limitations": ["preflight is not GUI startup", "engine trace is not native host gameplay",
                              "selected media inventory is not codec verification",
                              "GUI smoke is not a full playthrough or image-pixel parity test"]}
    all_assets = []
    failed = False
    with tempfile.TemporaryDirectory(prefix="siq-real-corpus-") as directory:
        temporary = Path(directory)
        for pack_id, path in enumerate(packs, 1):
            inventory, assets = inspect_pack(path, pack_id)
            all_assets += assets
            result = {"pack": pack_id, "inventory": inventory,
                      "model": run_quiet([model, "--validate", path], args.timeout),
                      "engine_trace": engine_trace(engine, path, args.timeout),
                      "host_preflight": preflight(host, path, args.timeout)}
            if args.gui:
                result["gui"] = host_smoke(host, path, args.timeout)
            report["packs"].append(result)
            failed |= inventory["result"] != "pass" or result["model"]["result"] != "pass" or result["engine_trace"]["result"] != "pass" or result["host_preflight"]["result"] != "reached-display"
            if args.gui:
                failed |= result["gui"]["result"] != "pass"
        for asset, covered in select_assets(all_assets):
            result = {"pack": asset.pack_id, "entry_index": asset.index, "kind": asset.kind,
                      "extension": asset.extension, "roles": covered}
            if args.images and asset.kind == "image":
                try:
                    sample = make_image_pack(asset, temporary)
                    result["image_preflight"] = preflight(host, sample, args.timeout)
                    failed |= result["image_preflight"]["result"] != "reached-display"
                    if args.gui:
                        result["image_gui"] = host_smoke(host, sample, args.timeout, image_card=True)
                        failed |= result["image_gui"]["result"] != "pass"
                except (OSError, RuntimeError, ValueError, zipfile.BadZipFile):
                    result["image_preflight"] = {"result": "fail", "code": "sample-read"}
                    failed = True
            report["selected_assets"].append(result)
    print(json.dumps(report, ensure_ascii=True, indent=2))
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
