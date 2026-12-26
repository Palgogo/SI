"""Fail-closed evidence for one specific native X11 initialization failure.

This is not a general retry policy. A launcher may record the failure only
while waiting for its FIRST host window and after the child has exited. The
wrapper independently rechecks the marker and exact pinned event-loop panic.
"""
import json
from pathlib import Path
import re

WINDOW_MARKER = "host-window-observed.json"
FAILURE_MARKER = "host-prewindow-x11-failure.json"
APP_LOG = "host.log"
MAX_STARTUP_LOG_BYTES = 16 * 1024

# Actual #29 and #32 failing buzzer artifacts (427 bytes) contain these two
# adjacent lines, with a different process id and runner path. Require the
# pinned Iced/Winit constructor panic, not any line quoting its error token.
PREWINDOW_PANIC = re.compile(
    r"^thread 'main'(?: \(\d+\))? panicked at [^\r\n]*/iced_winit-0\.13\.0/src/program\.rs:192:10:\r?\n"
    r'Create event loop: Os\(OsError \{ line: 788, file: "[^"\r\n]*/winit-0\.30\.13/src/platform_impl/linux/mod\.rs", '
    r'error: XNotSupported\(XOpenDisplayFailed\) \}\)\r?$',
    re.MULTILINE,
)


def exact_startup_panic(log_path: Path) -> bool:
    try:
        with log_path.open("rb") as log:
            data = log.read(MAX_STARTUP_LOG_BYTES + 1)
    except OSError:
        return False
    if len(data) > MAX_STARTUP_LOG_BYTES:
        return False
    try:
        text = data.decode("utf-8")
    except UnicodeError:
        return False
    return PREWINDOW_PANIC.search(text) is not None


def no_render_evidence(output: Path) -> bool:
    # Use the earliest witness (window discovery), not merely the first
    # successful screenshot. Also refuse any PNG evidence if the launcher
    # never wrote its marker due to a harness error.
    return not (output / WINDOW_MARKER).exists() and not any(output.rglob("*.png"))


def mark_host_window(output: Path, window_ids) -> None:
    """Record any actual discovered host window before focus/resize/OCR."""
    path = output / WINDOW_MARKER
    if not path.exists():
        path.write_text(json.dumps({"host_windows": [str(w) for w in window_ids]}) + "\n")


def record_pre_window_exit(output: Path, returncode: int | None) -> bool:
    """Only call in the initial window-discovery loop, never after assertions.

    Returncode 101 is Rust's unwinding panic exit. The exact Create event loop
    panic occurs before a window can be created, so the marker and absence of
    any actual window/capture prove this isn't a gameplay/OCR failure.
    """
    if returncode != 101 or not no_render_evidence(output) or not exact_startup_panic(output / APP_LOG):
        return False
    marker = {
        "version": 1,
        "phase": "before-first-host-window",
        "child_exit_code": 101,
        "error": "XNotSupported(XOpenDisplayFailed)",
        "log": APP_LOG,
    }
    (output / FAILURE_MARKER).write_text(json.dumps(marker, indent=2) + "\n")
    return True


def verified_prewindow_failure(output: Path) -> bool:
    """A retry must be supported by all independent conditions, not just grep."""
    try:
        marker = json.loads((output / FAILURE_MARKER).read_text())
    except (OSError, ValueError, UnicodeError):
        return False
    if marker != {
        "version": 1,
        "phase": "before-first-host-window",
        "child_exit_code": 101,
        "error": "XNotSupported(XOpenDisplayFailed)",
        "log": APP_LOG,
    }:
        return False
    return no_render_evidence(output) and exact_startup_panic(output / APP_LOG)
