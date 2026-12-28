# Local SIQ corpus acceptance (optional)

This is a **private, local** regression lane. Keep SIQ packages outside the Git
checkout, and only use material you have permission to access. Never upload
the source packs, neutral mini-cards, logs, screenshots, OCR, answers or
download URLs to public CI, issues, or artifacts. The public workflow tests the
runner's structure and redaction, not the private corpus.

## Run the same package readers the player uses

Use the extracted native preview matching your Linux distribution, after
verifying its artifact checksums and runtime dependencies (see
[packaging](../packaging/README.md)). A corpus is a directory of original
`.siq` files, not a directory of unpacked assets. No conversion or modification
of the originals is needed.

```sh
python3 rust/tools/real_corpus.py \
    --corpus /private/siq --bin /path/to/preview/bin \
    --expect-packs 6 --images > /private/corpus-report.json
```

This checks each original with three separate entry points:

- `sigame-rust-model --validate`: parse and validate internal references.
- `sigame-rust-engine`: deterministic Classic trace traversal to the end of
  the package. Validates terminal events and balanced question start/end counters,
  keeps only aggregate counts, discards the trace because it contains actual
  questions and answers. Final theme elimination may mean fewer played than
  authored questions.
- `sigame-rust-host`: actual packaged host load, including the image preflight,
  with a deliberately unavailable X display. A recognized display failure means
  the process reached the GUI backend **after** preflight; it does not mean a
  window opened. Other errors and timeouts are separate failures.

The report gives corpus ordinal (lexicographically sorted filename, case
insensitive), zero-based ZIP entry index, fixed diagnostic code, region-independent
counts, extension and semantic role (question/answer/unreferenced). It deliberately
does not display filenames, paths, private references, titles or answers.
The ordinal plus entry index selects the exact original bytes without copying
archive names into a public report. Each role/type/extension is represented by
the first matching original member; no image substitute is generated.

With `--images`, each representative original image entry is copied byte-for-byte
into a temporary neutral question+answer card, to isolate native host loading
from unrelated features of a large pack. Temporary files are cleaned up and
the real packs remain unmodified. A successful image preflight verifies the
host's decode path, not rendered pixels, scaling parity, or GIF animation.
Audio/video codec classification and decoded-buffer lifecycle tests belong to
the separate private native media corpus audit, not this metadata inventory.
When that media compatibility track is integrated, run:

```sh
python3 rust/tools/private-media-corpus.py /path/to/preview/bin/sigame-rust-media \
    /private/siq --mode both
```

This checks original selected encoded audio/video bytes and their real decode
lifecycle with headless sinks; it doesn't demonstrate audible output.

On a source checkout, a faster local check uses the same
`Host::with_image_assets` path directly, plus optional engine traversal:

```sh
(cd rust && cargo run --locked -p si-host --release --example check_packs -- \
    --private --trace -- /private/siq/*.siq)
```

This reports only ordinal, fixed stage, milliseconds and number of image
entries. The opt-in `--verbose` mode can reveal actual filenames/errors and is
for local manual debugging only. The source checker does not verify installed
runtime dependencies or GUI behavior.

## Optional native GUI smoke (dedicated Xvfb session)

Install Xvfb/xauth, xdotool, ImageMagick, Tesseract English OCR, and the native
runtime dependencies. **Run only under an isolated Xvfb display**, not your
live desktop. The runner must see no pre-existing native host or audience
window. Never capture private gameplay on public CI.

```sh
xvfb-run -a -s '-screen 0 3840x1200x24' \
    python3 rust/tools/real_corpus.py --corpus /private/siq \
    --bin /path/to/preview/bin --expect-packs 6 --images --gui \
    > /private/corpus-gui-report.json
```

The smoke uses actual host and audience windows, user-facing keyboard controls
and in-memory OCR of the host phase labels (no saved frames or OCR text).
It requires the opening state, an audience window, the first NEXT transition,
and normal process/window retirement. For each neutral original-image card it
also requires the answer reveal phase. The headless decoder sink is used so
private audio is not broadcast or captured. This isn't a complete GUI
playthrough, image-frame match, speaker output test, or a projector test.
A package may pass model/trace/preflight yet fail GUI smoke. These gates stay
distinct and failures yield a nonzero process exit.

## Public runner tests

```sh
python3 -m unittest discover -s rust/tools -p test_real_corpus.py -v
```

These use tiny neutral archive structure and mock diagnostics, not the
user's content or synthetic media asserted to be equivalent to real files.
