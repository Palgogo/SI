#!/usr/bin/env python3
"""Packaging unit checks, independent of compiling/running the native binary."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent


class PackagingTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="sigame-rust-package-test-")
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)

    def test_relocated_launcher_arguments_and_helper(self):
        prefix = self.work / "preview with spaces"
        bin_dir = prefix / "bin"
        lib_dir = prefix / "lib/sigame-rust-preview"
        bin_dir.mkdir(parents=True)
        lib_dir.mkdir(parents=True)
        launcher = bin_dir / "sigame-rust-host"
        launcher.write_bytes((HERE / "launcher.sh").read_bytes())
        launcher.chmod(0o755)
        host = lib_dir / "si-host"
        # This is deliberately a unit fixture for argument/env forwarding,
        # not evidence of real native gameplay (separate installed E2E).
        host.write_text('#!/bin/sh\nprintf "%s\\n" "$SI_MEDIA_PLAYER" "$@"\n')
        host.chmod(0o755)
        link = self.work / "launcher link"
        link.symlink_to(launcher)
        result = subprocess.check_output(
            [str(link), "pack with spaces.siq", "Player A", "Player B"],
            env={**os.environ, "SI_MEDIA_PLAYER": "/not-the-package-helper"}, text=True,
        )
        self.assertEqual(result.splitlines(), [
            str(lib_dir / "si-media-play"), "pack with spaces.siq", "Player A", "Player B",
        ])

    def package(self, name, version, license_expression, revision="unknown",
                repository="https://example.invalid", license_file=None):
        root = self.work / f"{name}-{version}"
        root.mkdir()
        (root / ".cargo_vcs_info.json").write_text(json.dumps({"git": {"sha1": revision}}))
        return root, {
            "id": name, "name": name, "version": version,
            "source": "registry+https://example.invalid",
            "authors": ["Synthetic fixture authors"], "repository": repository,
            "license": license_expression, "license_file": license_file,
            "manifest_path": str(root / "Cargo.toml"),
        }

    def collect(self, packages, check=True, tree=None):
        metadata = self.work / "metadata.json"
        metadata.write_text(json.dumps({
            "resolve": {"nodes": [{"id": package["id"]} for package in packages]},
            "packages": packages,
        }))
        sysroot = self.work / "fake-sysroot"
        (sysroot / "share/doc/rust/licenses").mkdir(parents=True, exist_ok=True)
        (sysroot / "share/doc/rust/COPYRIGHT-library.html").write_text("Synthetic Rust attribution")
        (sysroot / "share/doc/rust/licenses/MIT.txt").write_text("Synthetic license")
        out = self.work / "notices"
        arguments = ["python3", str(HERE / "collect-notices.py"), str(REPO), str(out), str(sysroot), str(metadata)]
        if tree is not None:
            tree_file = self.work / "build-tree.txt"
            tree_file.write_text(tree)
            arguments.extend(["--build-tree", str(tree_file)])
        process = subprocess.run(
            arguments,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=check,
        )
        return out, process

    def test_notice_collection_and_missing_review(self):
        root, included = self.package("fixture-included", "1.0", "MIT")
        (root / "LICENSE").write_text("Synthetic MIT notice")
        (root / "assets/licenses").mkdir(parents=True)
        (root / "assets/licenses/font.txt").write_text("Synthetic font notice")
        _, missing = self.package("fixture-missing", "2.0", "Apache-2.0")
        out, _ = self.collect([included, missing])
        self.assertEqual((out / "crates/fixture-included-1.0/LICENSE").read_text(), "Synthetic MIT notice")
        self.assertTrue((out / "crates/fixture-included-1.0/assets/licenses/font.txt").is_file())
        self.assertTrue((out / "rust-toolchain/licenses/MIT.txt").is_file())
        self.assertTrue((out / "Geologica.OFL.txt").is_file())
        self.assertTrue((out / "FiraSans.OFL.txt").is_file())
        self.assertTrue((out / "FontAwesome.OFL.txt").is_file())
        self.assertIn("fixture-missing 2.0 (Apache-2.0)", (out / "NOTICE-REVIEW.txt").read_text())
        self.assertNotIn("fixture-included 1.0", (out / "NOTICE-REVIEW.txt").read_text())

    def test_exact_upstream_notice_requires_verified_revision(self):
        _, good = self.package("iced_graphics", "0.13.0", "MIT",
                               revision="9458967963411b04dd8d41aa06b6349fbeb7a1f6",
                               repository="https://github.com/iced-rs/iced")
        _, new = self.package("iced_future_version", "99.0", "MIT",
                              revision="unknown", repository="https://github.com/iced-rs/iced")
        out, _ = self.collect([good, new])
        copied = out / "crates/iced_graphics-0.13.0/verified-upstream/LICENSE"
        self.assertEqual(copied.read_bytes(), (HERE / "upstream-notices/iced-0.13/LICENSE").read_bytes())
        self.assertIn("iced_future_version 99.0", (out / "NOTICE-REVIEW.txt").read_text())

    def test_missing_license_metadata_fails_closed(self):
        _, unknown = self.package("fixture-unknown", "1.0", None)
        _, process = self.collect([unknown], check=False)
        self.assertNotEqual(process.returncode, 0)
        self.assertIn("No declared license metadata", process.stderr)

    def test_active_dependency_without_notice_fails_but_inactive_is_inventoried(self):
        _, active = self.package("fixture-active", "1.0", "MIT")
        _, inactive = self.package("fixture-optional", "2.0", "MIT")
        out, process = self.collect([active, inactive], check=False, tree="fixture-active v1.0\n")
        self.assertNotEqual(process.returncode, 0)
        self.assertIn("Active build dependency lacks a preserved license notice: fixture-active 1.0", process.stderr)
        review = (out / "NOTICE-REVIEW.txt").read_text()
        self.assertIn("fixture-active 1.0 (MIT) [included in active normal/build graph]", review)
        self.assertIn("fixture-optional 2.0 (MIT) [outside active normal/build graph]", review)
        (self.work / "fixture-active-1.0/LICENSE").write_text("Synthetic notice")
        _, process = self.collect([active, inactive], tree="fixture-active v1.0\n")
        self.assertEqual(process.returncode, 0)

    def test_explicit_license_cannot_escape_source_archive(self):
        (self.work / "outside.txt").write_text("Not a crate license")
        _, outside = self.package("fixture-escape", "1.0", "MIT", license_file="../outside.txt")
        _, process = self.collect([outside], check=False)
        self.assertNotEqual(process.returncode, 0)
        self.assertIn("Invalid explicit license file", process.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
