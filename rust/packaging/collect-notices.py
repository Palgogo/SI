#!/usr/bin/env python3
"""Collect the resolved Rust dependency notices without redistributing test media.

The metadata graph includes dependencies that Cargo resolves for the two Linux
workspaces. It is intentionally conservative about dev/unused dependencies.
A missing notice file is surfaced, not silently equated with license approval.
"""
import json
from pathlib import Path
import re
import shutil
import sys

repo, out, rust_sysroot, *inputs = map(Path, sys.argv[1:])
out.mkdir(parents=True, exist_ok=True)
shutil.copyfile(repo / "LICENSE", out / "LICENSE")
# Geologica's font name table records this exact attribution and OFL version.
# The same canonical OFL-1.1 text is already checked into the C# source for Jost.
ofl = (repo / "src/SIGame/SIGame/licenses/Jost.OFL.txt").read_text()
ofl = ofl[ofl.index("-----------------------------------------------------------"):]
(out / "Geologica.OFL.txt").write_text(
    "Copyright 2020 The Geologica Project Authors (https://github.com/googlefonts/geologica)\n\n"
    "This Font Software is licensed under the SIL Open Font License, Version 1.1.\n\n" + ofl
)
entries = {}
# Restrict recursive scans to registry package sources already downloaded by
# Cargo. Copy nested third-party notices too, including font asset notices.
notice_name = re.compile(r"^(?:.*[-_])?(licen[cs]e|copying|copyright|notice|ofl|unlicense)([_.-].*|s)?$", re.I)
for source in inputs:
    metadata = json.loads(source.read_text())
    resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
    for package in metadata["packages"]:
        if package["id"] not in resolved or not package["source"]:
            continue
        key = (package["name"], package["version"])
        if key in entries:
            continue
        license_expression = package["license"]
        license_file = package["license_file"]
        if not (license_expression or license_file):
            raise SystemExit(f"No declared license metadata: {key}")
        root = Path(package["manifest_path"]).parent
        files = {
            file.relative_to(root)
            for file in root.rglob("*")
            if file.is_file() and file.resolve().is_relative_to(root.resolve()) and (
                notice_name.fullmatch(file.name)
                or any(part.lower() == "licenses" for part in file.relative_to(root).parts[:-1])
            )
        }
        if license_file:
            explicit = (root / license_file).resolve()
            if explicit.is_relative_to(root.resolve()) and explicit.is_file():
                files.add(explicit.relative_to(root.resolve()))
            else:
                raise SystemExit(f"Invalid explicit license file: {key} {license_file}")
        crate_out = out / "crates" / "-".join(key)
        for file in sorted(files):
            target = crate_out / file
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(root / file, target)
        entries[key] = {
            "name": key[0], "version": key[1],
            "license": license_expression,
            "license_file": license_file,
            "repository": package["repository"],
            "authors": package["authors"],
            "notice_files": [str(file) for file in sorted(files)],
        }

# Rust's own standard-library notices are not Cargo crates in this graph.
# Include the toolchain texts supplied by rustup, including separate third-party
# notices when present. Do not fetch any licenses from an unrelated edition.
rust_docs = rust_sysroot / "share/doc/rust"
rust_files = sorted(file for file in rust_docs.rglob("*") if file.is_file() and
                    (notice_name.fullmatch(file.name) or "copyright" in file.name.lower()
                     or "licenses" in file.relative_to(rust_docs).parts[:-1]))
if not rust_files:
    raise SystemExit(f"Rust toolchain notices not present under {rust_docs}")
for file in rust_files:
    target = out / "rust-toolchain" / file.relative_to(rust_docs)
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(file, target)
inventory = [entries[key] for key in sorted(entries)]
(out / "dependency-licenses.json").write_text(json.dumps(inventory, indent=2, ensure_ascii=False) + "\n")
missing = [f'{item["name"]} {item["version"]} ({item["license"]})' for item in inventory if not item["notice_files"]]
(out / "NOTICE-REVIEW.txt").write_text(
    "SIGame-compatible native Rust preview, based on Vladimir Khil's SI.\n"
    "Original MIT notice, embedded Geologica OFL, Rust toolchain notices, and available\n"
    "resolved Cargo dependency notices are included. System GStreamer libraries/plugins\n"
    "and fonts are installed separately by the OS package manager, not copied here.\n"
    "The dependency inventory may include non-shipped build/dev dependencies.\n"
    "This collection is not a legal/license-compatibility audit. Before an external\n"
    "release, review the following crates whose declared license metadata had no\n"
    "standalone notice file in their source archives:\n\n"
    + "\n".join(missing) + "\n"
)
print(f"Collected licenses for {len(inventory)} resolved crates; {len(missing)} need notice-file review.")
