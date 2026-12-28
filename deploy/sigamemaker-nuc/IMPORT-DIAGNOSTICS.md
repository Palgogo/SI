# Multi-draft import diagnostics (SIQ Studio)

The persistent status card describes the import of a **new** draft; it does not
perform the import, write files, or change any other draft. The original source
archive remains untouched. `web/import-report.js` owns the card and the existing
interactive import error/repair report. `web/import-status.css` is loaded from the
same origin by the module when the first status is created.

## Integration contract

```js
import {createImportStatus, inspectArchiveDiagnostics} from './import-report.js';

const status=createImportStatus(file.name); // reading
try {
  const bytes=new Uint8Array(await file.arrayBuffer());
  status.update('validating');
  // Allow the loading phase to paint before the synchronous ZIP/XML parser.
  await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
  const archiveDiagnostics=inspectArchiveDiagnostics(bytes);
  const sourceMediaCount=archiveDiagnostics?.sourceMediaCount;
  const review=createImportReview(bytes); // existing importer
  const state=review.scan();
  if(!state.result){
    // Keep `status`, `archiveDiagnostics`, `sourceMediaCount`, and `review` with the import session.
    status.update('review',{total:state.issues.length});
    // Show existing importReportHTML and explicit repair/clear choices.
    // For repaired scans: set state.archiveDiagnostics before importReadyHTML.
    // Cancel/close/replace session: status.dispose().
    return;
  }
  // Before any durable create, ask for explicit permission if
  // importCompatibilityWarnings(state.result,archiveDiagnostics) is nonempty.
  // The repaired-review Open pack choice already shows these warnings.
  status.update('uploading',{done:0,total:state.result.media.size});
  // During actual upload call status.update('uploading',{done,total})
  // (done counts completed durable blob-store operations, including dedup hits).
  // Before the final durable create-draft request: status.update('saving').
  // ONLY after that request confirms durable success:
  status.complete(state.result,{summary:state.summary,sourceMediaCount,archiveDiagnostics});
}catch(error){
  status.fail(error);
  // Also open the existing full error report; the card only shows the first
  // three reasons compactly.
}
```

When a user explicitly chooses **Open pack** after review, close the modal before
uploading, without canceling the session. The card is outside the modal so its
progress stays visible while rendering package tabs; a top-layer modal would
otherwise hide it. Start a new independent draft only after the actual validated
import has completed. Never mark failure after successful durable creation as a
failed write just because subsequent editor rendering failed.

The valid phases are `reading`, `validating`, `review`, `uploading`, and `saving`.
`complete` and `fail` are terminal. Their report remains until the user dismisses
it or starts a new import. Calling `dispose` only removes that import's card;
stale asynchronous callbacks cannot mutate a newer card. Optional
`update(phase,{done,total,detail})` reports progress or detail. Optional
`complete(result,{summary,sourceMediaCount,archiveDiagnostics,warnings})` passes reviewed decisions
and any additional warning strings.

The `sourceMediaCount` is the number of media entries in the source ZIP central
directory (Images/Audio/Video), not a claim about referenced media, recognized
codecs, or playback. The inspection inflates no media. A malformed archive still
uses the existing parser's actual validation path. If some entries were not
included in the imported model, both the ready review and the final status state
that count; they remain in the original file. Package counts describe the copied
rounds, themes, questions, and distinct media references, including empty slots
left by explicitly cleared questions. The card does not certify playback,
validate formats beyond the existing importer, or preserve unknown data that the
importer does not model. Actual SIQ round-trip/media validation is a separate
gate. All imported strings are escaped or set as text; no active HTML from a pack
is rendered.

`inspectArchiveDiagnostics(bytes)` adds a bounded inspection of `content.xml`
(maximum 16 MiB, no DTD) and counts other archive entries from the central
directory. It returns counts, conventional metadata field labels, and counts of
unknown fields, never metadata values, unknown field names, or incidental file
paths. It audits the current package-level importer/exporter behavior: package
attributes name/id/version/difficulty/language and the direct info authors and
comments are modeled; other root metadata may be omitted, multiple authors are
flattened, and date/generator are generated on export. It does not claim to
identify every possible omission in nested question XML. ZIP container metadata
and optional editor hints are not preserved as original bytes. Other incidental
files are not included automatically. No media or arbitrary archive object is
decoded by this inspection. The compatibility notice is always visible on success
and in the ready review, even when the optional metadata inspection cannot run.

For a clean import, call `importCompatibilityWarnings(result,archiveDiagnostics)`
before committing the new draft. Nonempty output requires an explicit user choice
to import a copy with the disclosed restrictions. Routine regeneration of
`date`/`generator` and container/editor hint files remains advisory (disclosed in
the final report), so the editor's own normal exported fixtures need no additional
confirmation. On repaired imports, show the diagnostics in the existing ready
review and use its explicit Open pack action instead of double-prompting.

## Focused regression tests

```sh
node --test tests/import-status.mjs
# Requires Chromium/Playwright and ffmpeg, same as the existing browser tests.
CHROMIUM_PATH=/path/to/chromium python tests/import-status-e2e.py
```

The browser test loads the real parser and imports an existing neutral fixture,
asserting exact counts, accessible progress, review warnings, terminal state,
stale callback isolation, keyboard dismiss, mobile bounds and zero unexpected
HTTP, browser, or console errors. The test does not write a persistent draft:
the integrated browser tests must separately exercise the application hook and
actual server API, including large and failed media uploads.
