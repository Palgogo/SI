# Native host/buzzer Xvfb startup evidence policy

Two general Rust visual jobs (#29 run 52015374888 and #32 run 52016858352)
failed before a host window appeared. Their small `host.log` artifacts contained
an Iced/Winit `Create event loop` panic ending in
`error: XNotSupported(XOpenDisplayFailed)`; there was no rendered screenshot.
Do not treat arbitrary nonzero CI results as transient.

Only `native-host-smoke.py` and `native-buzzer-smoke.py` in the general Rust
workflow use this wrapper. The screenshot/functional/HTTP/OCR assertions in
those scripts are unchanged. Other scenarios do not inherit this retry rule.

```sh
cd rust
python3 -m unittest discover -s tools -p 'test_xvfb_startup_retry.py' -v
# Requires the native release host and normal CI Xvfb tools/dependencies:
python3 tools/run_xvfb_startup_retry.py --output /tmp/native-host-check -- \
  python3 tools/native-host-smoke.py ./target/release/si-host
```

The evidence directory must be fresh. The wrapper appends that path to the
native driver arguments and starts `xvfb-run -a` with the normal screen geometry.
All of the following must hold for the **one** retry:

1. Driver exits nonzero; its initial host-window discovery loop records that the
   child already exited with the Rust panic code 101.
2. The bounded `host.log` contains the exact adjacent pinned Iced/Winit startup
   panic lines (not a substring in some unrelated log or traceback).
3. The explicit `host-prewindow-x11-failure.json` marker exists and independently
   matches that phase, code and error.
4. There is no `host-window-observed.json` (written immediately after any
   actual host-window discovery, before any resize or screenshot) and no rendered
   PNG evidence.

The exact constructor panic means the event loop could not be created; it is
not a later rendering error. A generic timeout, different exit/panic, missing
marker, Xvfb itself failing, window already seen, screenshot/OCR mismatch or
functional failure is never retried. If the known pinned panic signature changes
with a dependency upgrade, this logic fails closed until reviewed.

On verification, move **all** first-attempt files (driver output, Xvfb log,
host log, marker and generated fixture) into `first-failed-launch/` under the
same uploaded artifact root and launch one new Xvfb process. A failed second
attempt remains failed, including an identical initialization panic. Successful
first attempts never retry. Both attempts remain inspectable; the wrapper
cannot override any assertion or fabricate screenshots.

Unit tests drive the actual wrapper with two fresh synthetic Xvfb process
invocations, positive proof cases, missing/malformed/stale proof, observed
window/capture, ordinary functional failure, Xvfb startup failure, repeated
startup failure and failure after the one retry. The ordinary CI steps exercise
the real native binary on Xvfb, not the simulated command.
