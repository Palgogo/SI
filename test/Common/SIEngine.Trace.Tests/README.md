# Engine trace tests

Golden traces record how the offline engine plays every bundled pack, and what the package reader reads from it.
Any change to `SIEngine`, `SIEngine.Core` or `SIPackages` that changes behaviour shows up here as a diff.
The format, policies and engine contract are in [FORMAT.md](FORMAT.md).

| Test | Checks |
|---|---|
| `Golden`, `Policy` | trace equals `Golden/<pack>.<rules>[.<policy>].jsonl`, for 6 policies (FORMAT.md) |
| `PackageModel` | reader output equals `Golden/<pack>.model.jsonl` |
| `Invariants` | rules every trace must follow, for every pack and policy |
| `Wait_PlaysTheSameAsPass` | pausing does not change what is played |
| `EngineContractTests` | edge cases a port must reproduce; reference values of the generators |
| `ExternalPacks` | generator only, for packs outside the repository |

Fixtures: every `.siq` bundled in the repository, plus the synthetic packs in `Synthetic/<name>/`. Those are plain
`content.xml` files, zipped to `Packs/synthetic-<name>.siq` at build time. Add a question there when a mutant survives
or an engine method never appears in any golden file.

`mutants.sh` makes six small changes to the engine and the reader, one at a time, and expects the tests to fail each
time. Run it after changing the fixtures or the invariants, and before trusting the traces for a port:
`test/Common/SIEngine.Trace.Tests/mutants.sh` (about 3 minutes; it restores every file).

```sh
dotnet test test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj               # compare
UPDATE_GOLDEN=1 dotnet test test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj  # rewrite
TRACE_PACKS_DIR=~/packs TRACE_OUT_DIR=~/traces dotnet test test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj --filter Name=ExternalPacks
```

When a golden test fails after an upstream merge, read the diff before regenerating. Each difference is either an
intended fix (regenerate and name it in the commit message) or a regression (fix the code). Invariant failures are
never fixed by regenerating.

Packs outside the repository (your own `.siq` files) are never copied here.
