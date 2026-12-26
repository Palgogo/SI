#!/usr/bin/env python3
"""Run one native visual driver on fresh Xvfb; one proven pre-window retry.

The driver receives the requested evidence directory as its last argument. Its
launch loop must explicitly use xvfb_startup's marker protocol. First-attempt
logs/evidence stay inside the uploaded artifact; all ordinary nonzero results
remain nonzero, including a failure on the one permitted retry.
"""
import argparse
from pathlib import Path
import subprocess
import sys

from xvfb_startup import verified_prewindow_failure

FAILED_LAUNCH = "first-failed-launch"


def run_attempt(output: Path, screen: str, driver: list[str]) -> int:
    command = ["xvfb-run", "-a", "-e", str(output / "xvfb.log"),
               "-s", f"-screen 0 {screen}", *driver, str(output)]
    print(f"Starting fresh Xvfb: {' '.join(command)}", flush=True)
    with (output / "driver.log").open("wb") as log:
        try:
            with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as child:
                assert child.stdout is not None
                for line in child.stdout:
                    log.write(line)
                    log.flush()
                    sys.stdout.buffer.write(line)
                    sys.stdout.buffer.flush()
                return child.wait()
        except OSError as error:
            message = f"Could not start Xvfb driver: {error}\n"
            log.write(message.encode())
            print(message, file=sys.stderr, end="", flush=True)
            return 1


def preserve_first_attempt(output: Path) -> None:
    # Move, don't delete or overwrite, all first-attempt files. The archive is
    # under the original evidence root, so existing upload-artifact paths
    # retain both attempts even when the second one fails.
    archived = output / FAILED_LAUNCH
    archived.mkdir()
    for path in output.iterdir():
        if path != archived:
            path.rename(archived / path.name)


def run(output: Path, screen: str, driver: list[str]) -> int:
    # No stale marker/evidence can qualify a new invocation for a retry.
    output.mkdir(parents=True, exist_ok=False)
    first = run_attempt(output, screen, driver)
    if first == 0:
        return 0
    if not verified_prewindow_failure(output):
        print("Native scenario failed without verified pre-window XOpenDisplayFailed; not retrying.", file=sys.stderr, flush=True)
        return first
    preserve_first_attempt(output)
    print(f"Verified event-loop startup XOpenDisplayFailed before any host window; preserved {FAILED_LAUNCH}. Retrying once on fresh Xvfb.", flush=True)
    # Never loop. A failed retry, including another identical startup panic,
    # remains a failed job with both attempts available as artifacts.
    return run_attempt(output, screen, driver)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--screen", default="3840x1200x24")
    parser.add_argument("driver", nargs=argparse.REMAINDER, help="-- command args (output directory appended)")
    args = parser.parse_args()
    driver = args.driver[1:] if args.driver[:1] == ["--"] else args.driver
    if not driver:
        parser.error("a native visual driver command is required")
    try:
        status = run(args.output.resolve(), args.screen, driver)
    except OSError as error:
        print(f"Xvfb retry evidence error: {error}", file=sys.stderr, flush=True)
        return 1
    return 128 - status if status < 0 else status


if __name__ == "__main__":
    raise SystemExit(main())
