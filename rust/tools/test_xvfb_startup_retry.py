"""Exercise the wrapper end-to-end with a fake Xvfb process and driver.

The fake driver uses the SAME evidence helper as the native launchers. These
checks never intentionally break an actual X server or retry an OCR failure.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from xvfb_startup import (
    APP_LOG,
    FAILURE_MARKER,
    WINDOW_MARKER,
    exact_startup_panic,
    mark_host_window,
    record_pre_window_exit,
    verified_prewindow_failure,
)
from run_xvfb_startup_retry import FAILED_LAUNCH

TOOLS = Path(__file__).resolve().parent
WRAPPER = TOOLS / "run_xvfb_startup_retry.py"
# Exact observed #29 and #32 event-loop panic shape, with dummy process id.
PANIC = """
thread 'main' (14216) panicked at /home/runner/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/iced_winit-0.13.0/src/program.rs:192:10:
Create event loop: Os(OsError { line: 788, file: \"/home/runner/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/winit-0.30.13/src/platform_impl/linux/mod.rs\", error: XNotSupported(XOpenDisplayFailed) })
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
"""

FAKE_XVFB = """#!{python}
import json, os, subprocess, sys
from pathlib import Path
args = sys.argv[1:]
assert args[:2] == ['-a', '-e'], args
assert args[3:5] == ['-s', '-screen 0 3840x1200x24'], args
state = Path(os.environ['FAKE_XVFB_STATE'])
previous = json.loads(state.read_text()) if state.exists() else []
ordinal = len(previous) + 1
previous.append(dict(attempt=ordinal,pid=os.getpid(),args=args))
state.write_text(json.dumps(previous))
Path(args[2]).write_text(f'Fake Xvfb session {{ordinal}}\\n')
if os.environ.get('FAKE_XVFB_REFUSE') == '1':
    print('xvfb-run: error: fake Xvfb failed to start')
    sys.exit(1)
env = dict(os.environ, FAKE_XVFB_ATTEMPT=str(ordinal))
sys.exit(subprocess.run(args[5:], env=env).returncode)
"""

FAKE_DRIVER = """import os, sys
from pathlib import Path
sys.path.insert(0, os.environ['FAKE_TOOLS'])
from xvfb_startup import APP_LOG, FAILURE_MARKER, mark_host_window, record_pre_window_exit
output = Path(sys.argv[1])
scenario = os.environ['FAKE_DRIVER_SCENARIO'].split(',')[int(os.environ['FAKE_XVFB_ATTEMPT'])-1]
output.joinpath('host-text.siq').write_text('fixture')
print('driver attempt:', scenario, flush=True)
if scenario == 'success':
    output.joinpath(APP_LOG).write_text('successful host')
    mark_host_window(output, ['12345'])
    output.joinpath('01-table.png').write_bytes(b'actual-evidence-placeholder')
    sys.exit(0)
output.joinpath(APP_LOG).write_text(os.environ['FAKE_PANIC'])
if scenario == 'startup':
    assert record_pre_window_exit(output, 101)
elif scenario == 'different_exit':
    assert not record_pre_window_exit(output, 1)
elif scenario == 'different_log':
    output.joinpath(APP_LOG).write_text('unrelated startup error')
    assert not record_pre_window_exit(output, 101)
elif scenario == 'ocr_failure':
    mark_host_window(output, ['12345'])
    output.joinpath('01-table.png').write_bytes(b'functional failure evidence')
    assert not record_pre_window_exit(output, 101)
elif scenario == 'marker_then_window':
    # Wrapper must independently refuse an inconsistent/outdated marker.
    assert record_pre_window_exit(output, 101)
    mark_host_window(output, ['12345'])
elif scenario == 'marker_then_png':
    assert record_pre_window_exit(output, 101)
    output.joinpath('01-table.png').write_bytes(b'functional failure evidence')
elif scenario == 'marker_wrong_log':
    assert record_pre_window_exit(output, 101)
    output.joinpath(APP_LOG).write_text('not the recorded constructor panic')
elif scenario == 'markerless_error':
    pass
else:
    raise AssertionError('unknown fake scenario')
sys.exit(1)
"""


class EvidenceTests(unittest.TestCase):
    def test_exact_pinned_constructor_panic_not_error_token_or_different_phase(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / APP_LOG
            for valid in (PANIC, PANIC.replace("14216", "14300"), PANIC.replace("\n", "\r\n")):
                path.write_bytes(valid.encode())
                self.assertTrue(exact_startup_panic(path))
            for invalid in (
                "XNotSupported(XOpenDisplayFailed)",
                "unexpected XNotSupported(XOpenDisplayFailed) during gameplay",
                PANIC.replace("Create event loop:", "Render question:"),
                PANIC.replace("program.rs:192:10:", "program.rs:193:10:"),
                PANIC.replace("winit-0.30.13", "winit-0.31.0"),
                PANIC.replace("thread 'main'", "thread 'render'"),
                PANIC + "x" * (17 * 1024),
            ):
                path.write_text(invalid)
                self.assertFalse(exact_startup_panic(path), invalid[:80])

    def test_marker_requires_process_panic_exit_and_no_windows_or_captures(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            (output / APP_LOG).write_text(PANIC)
            for code in (None, 0, 1, -6):
                self.assertFalse(record_pre_window_exit(output, code))
            self.assertFalse((output / FAILURE_MARKER).exists())
            self.assertTrue(record_pre_window_exit(output, 101))
            self.assertTrue(verified_prewindow_failure(output))
            mark_host_window(output, ["42"])
            self.assertFalse(verified_prewindow_failure(output))
            self.assertFalse(record_pre_window_exit(output, 101))
            (output / WINDOW_MARKER).unlink()
            (output / "unexpected-frame.png").write_bytes(b"not an actual image")
            self.assertFalse(verified_prewindow_failure(output))


class WrapperTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.fake_xvfb = self.bin / "xvfb-run"
        self.fake_xvfb.write_text(FAKE_XVFB.format(python=sys.executable))
        self.fake_xvfb.chmod(0o755)
        self.driver = self.root / "driver.py"
        self.driver.write_text(FAKE_DRIVER)
        self.state = self.root / "xvfb-state.json"
        self.output = self.root / "evidence"

    def invoke(self, scenario, *, xvfb_refuses=False):
        env = dict(os.environ, PATH=str(self.bin) + os.pathsep + os.environ.get("PATH", ""),
                   FAKE_TOOLS=str(TOOLS), FAKE_PANIC=PANIC,
                   FAKE_XVFB_STATE=str(self.state), FAKE_DRIVER_SCENARIO=scenario,
                   FAKE_XVFB_REFUSE="1" if xvfb_refuses else "0")
        return subprocess.run([sys.executable, str(WRAPPER), "--output", str(self.output), "--",
                               sys.executable, str(self.driver)], env=env, text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15)

    def invocations(self):
        return json.loads(self.state.read_text()) if self.state.exists() else []

    def assert_attempts(self, count):
        attempts = self.invocations()
        self.assertEqual(len(attempts), count, attempts)
        self.assertEqual(len({entry["pid"] for entry in attempts}), count, "Xvfb process wasn't recreated")
        self.assertEqual([entry["attempt"] for entry in attempts], list(range(1, count+1)))

    def test_success_without_retry(self):
        result = self.invoke("success")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_attempts(1)
        self.assertFalse((self.output / FAILED_LAUNCH).exists())
        self.assertTrue((self.output / "01-table.png").exists())

    def test_exact_prewindow_failure_retries_once_on_fresh_xvfb_and_preserves_everything(self):
        result = self.invoke("startup,success")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assert_attempts(2)
        first = self.output / FAILED_LAUNCH
        for name in (APP_LOG, FAILURE_MARKER, "driver.log", "xvfb.log", "host-text.siq"):
            self.assertTrue((first / name).is_file(), name)
        self.assertEqual((first / APP_LOG).read_text(), PANIC)
        self.assertIn("driver attempt: startup", (first / "driver.log").read_text())
        self.assertIn("Fake Xvfb session 1", (first / "xvfb.log").read_text())
        self.assertIn("Fake Xvfb session 2", (self.output / "xvfb.log").read_text())
        self.assertIn("driver attempt: success", (self.output / "driver.log").read_text())
        self.assertTrue((self.output / WINDOW_MARKER).is_file())
        self.assertTrue((self.output / "01-table.png").is_file())
        self.assertFalse((self.output / FAILURE_MARKER).exists())

    def test_second_startup_failure_is_not_retried_again(self):
        result = self.invoke("startup,startup,success")
        self.assertNotEqual(result.returncode, 0)
        self.assert_attempts(2)
        self.assertTrue((self.output / FAILED_LAUNCH / FAILURE_MARKER).exists())
        self.assertTrue((self.output / FAILURE_MARKER).exists())

    def test_second_functional_failure_stays_failed_and_preserves_first(self):
        result = self.invoke("startup,ocr_failure,success")
        self.assertNotEqual(result.returncode, 0)
        self.assert_attempts(2)
        self.assertTrue((self.output / FAILED_LAUNCH / APP_LOG).is_file())
        self.assertTrue((self.output / "01-table.png").is_file())
        self.assertFalse((self.output / FAILURE_MARKER).exists())

    def test_generic_driver_and_ocr_failures_never_retry(self):
        for scenario in ("different_exit", "different_log", "markerless_error", "ocr_failure",
                         "marker_then_window", "marker_then_png", "marker_wrong_log"):
            with self.subTest(scenario=scenario):
                # Separate directories/state for each simulated job.
                self.state = self.root / f"state-{scenario}.json"
                self.output = self.root / f"evidence-{scenario}"
                result = self.invoke(scenario + ",success")
                self.assertNotEqual(result.returncode, 0, (scenario, result.stdout, result.stderr))
                self.assert_attempts(1)
                self.assertIn("not retrying", result.stderr)
                self.assertFalse((self.output / FAILED_LAUNCH).exists())

    def test_xvfb_itself_refusing_to_start_has_no_app_proof_and_no_retry(self):
        result = self.invoke("success", xvfb_refuses=True)
        self.assertNotEqual(result.returncode, 0)
        self.assert_attempts(1)
        self.assertFalse((self.output / APP_LOG).exists())
        self.assertFalse((self.output / FAILED_LAUNCH).exists())

    def test_actual_selection_and_special_launch_sites_fail_closed(self):
        # Exercise the actual CI driver launch loops, rather than only a
        # substitute driver using the evidence helper. The host and X11 are
        # deliberately fakes: no visual/gameplay success is asserted.
        host = self.bin / "fake-host"
        host.write_text(f"""#!{sys.executable}
import os, sys
sys.stderr.write(os.environ["FAKE_PANIC"])
sys.exit(int(os.environ["FAKE_HOST_EXIT"]))
""")
        host.chmod(0o755)
        xdotool = self.bin / "xdotool"
        xdotool.write_text(f"""#!{sys.executable}
import os, sys
if sys.argv[1] == "search" and os.environ["FAKE_HOST_WINDOW"] == "1":
    print("4242")
    sys.exit(0)
sys.exit(1)
""")
        xdotool.chmod(0o755)

        drivers = [
            ("selection", "native-selection-smoke.py", ["--scenario", "manual-override"]),
            ("special", "native-special-visual.py", []),
        ]
        for label, script, args in drivers:
            for case, child_exit, window, attempts in [
                ("prewindow", 101, False, 2),
                ("wrong-exit", 1, False, 1),
                ("window-observed", 101, True, 1),
            ]:
                with self.subTest(driver=label, case=case):
                    self.state = self.root / f"{label}-{case}-state.json"
                    evidence_root = self.root / f"{label}-{case}"
                    # Prior successful sibling scenarios must not be deleted,
                    # retried or confused with this launch's own evidence.
                    prior = evidence_root / "completed-scenario"
                    prior.mkdir(parents=True)
                    prior_frame = prior / "01-visible.png"
                    prior_frame.write_bytes(b"earlier functional evidence")
                    self.output = evidence_root / "pending-scenario"

                    env = dict(os.environ, PATH=str(self.bin) + os.pathsep + os.environ.get("PATH", ""),
                               FAKE_PANIC=PANIC, FAKE_XVFB_STATE=str(self.state),
                               FAKE_HOST_EXIT=str(child_exit), FAKE_HOST_WINDOW="1" if window else "0")
                    result = subprocess.run(
                        [sys.executable, str(WRAPPER), "--output", str(self.output), "--",
                         sys.executable, str(TOOLS / script), *args, str(host)],
                        env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15,
                    )
                    self.assertNotEqual(result.returncode, 0, (label, case, result.stdout, result.stderr))
                    self.assert_attempts(attempts)
                    self.assertEqual(prior_frame.read_bytes(), b"earlier functional evidence")
                    self.assertFalse(any(self.output.rglob("*.png")))
                    if attempts == 2:
                        first = self.output / FAILED_LAUNCH
                        self.assertTrue(verified_prewindow_failure(first), result.stdout + result.stderr)
                        self.assertEqual((first / APP_LOG).read_text(), PANIC)
                        self.assertTrue((first / "driver.log").is_file())
                        self.assertTrue(verified_prewindow_failure(self.output))
                    else:
                        self.assertFalse((self.output / FAILED_LAUNCH).exists())
                        self.assertFalse((self.output / FAILURE_MARKER).exists())
                        self.assertTrue((self.output / WINDOW_MARKER).exists() == window)


    def test_existing_output_cannot_qualify_stale_marker_or_be_overwritten(self):
        self.output.mkdir()
        (self.output / APP_LOG).write_text(PANIC)
        self.assertTrue(record_pre_window_exit(self.output, 101))
        result = self.invoke("success")
        self.assertNotEqual(result.returncode, 0)
        self.assert_attempts(0)
        self.assertTrue((self.output / FAILURE_MARKER).is_file())
        self.assertEqual((self.output / APP_LOG).read_text(), PANIC)


if __name__ == "__main__":
    unittest.main()
