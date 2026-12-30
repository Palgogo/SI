"""Exercise the actual publish script against a local Git remote and fake gh.
No real GitHub credentials, HTTP requests, package or release mutations.
"""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

import release_meta

HERE = pathlib.Path(__file__).resolve().parent
TAG = "siq-pack-v2026.12.31.100"
MOCK = '''#!/usr/bin/env python3
import hashlib, json, os, pathlib, subprocess, sys
args = sys.argv[1:]
state_path = pathlib.Path(os.environ["MOCK_GH_STATE"])
state = json.loads(state_path.read_text())
state["calls"].append(args)
state_path.write_text(json.dumps(state))
tag = os.environ["GITHUB_REF_NAME"]
mode = state["mode"]
if args == ["api", "repos/Palgogo/SI/releases?per_page=100", "--paginate"]:
    # Exercise multiple REST pages; game release remains untouched.
    print(json.dumps([{"tag_name": "linux-v0.1.7", "id": 8, "draft": False, "prerelease": True}]))
    print(json.dumps([state["release"]] if state["release"] else []))
    if mode == "newer-public-release":
        print(json.dumps([{"tag_name": "siq-pack-v2027.01.01.1", "id": 9,
                           "draft": False, "prerelease": False}]))
elif args == ["api", "repos/Palgogo/SI/releases/123/assets?per_page=100", "--paginate"]:
    print(json.dumps(state["assets"]))
elif args[:3] == ["release", "create", tag]:
    assert not state["release"]
    assert "--draft" in args and "--latest=false" in args and "--verify-tag" in args
    assert args[args.index("--target") + 1] == os.environ["GITHUB_SHA"]
    assert args[-2:] == ["--repo", "Palgogo/SI"]
    files = [pathlib.Path(name) for name in args[3:args.index("--draft")]]
    assert len(files) == 6 and all("TEST-ONLY" not in p.name for p in files)
    state["release"] = {"tag_name": tag, "id": 123, "draft": True, "prerelease": False}
    state["assets"] = [
        {"name": file.name, "digest": "sha256:" + hashlib.sha256(file.read_bytes()).hexdigest(),
         "state": "uploaded", "size": file.stat().st_size} for file in files
    ]
    if mode == "bad-digest":
        state["assets"][0]["digest"] = "sha256:" + "0" * 64
    elif mode == "missing-digest":
        del state["assets"][0]["digest"]
    elif mode == "missing-asset":
        state["assets"].pop()
    elif mode == "failed-upload":
        state_path.write_text(json.dumps(state))
        sys.exit(1)
    elif mode == "tag-moves-after-upload":
        original = subprocess.check_output(["git", "rev-parse", tag], text=True).strip()
        subprocess.run(["git", "tag", "-f", "-a", tag, "-m", "remote tag changed after asset upload"],
                       check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["git", "push", "-q", "--force", "origin", tag], check=True)
        subprocess.run(["git", "update-ref", f"refs/tags/{tag}", original], check=True)
    state_path.write_text(json.dumps(state))
elif args == ["api", "repos/Palgogo/SI/releases/123", "--method", "PATCH",
              "--field", "draft=false", "--field", "prerelease=false", "--raw-field", "make_latest=false"]:
    assert state["release"]["draft"]
    state["release"]["draft"] = False
    state_path.write_text(json.dumps(state))
    print(json.dumps(state["release"]))
else:
    raise Exception(f"Unexpected GH command {args}")
'''


class Publication(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        self.repo = self.root / "source"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "linux")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "Publication Test")
        self.git("commit", "-q", "--allow-empty", "-m", "stable source")
        self.commit = self.git("rev-parse", "HEAD")
        self.epoch = self.git("log", "-1", "--format=%ct")
        self.git("tag", "-a", TAG, "-m", "test stable")
        self.git("init", "-q", "--bare", str(self.root / "remote.git"))
        self.git("remote", "add", "origin", str(self.root / "remote.git"))
        self.git("push", "-q", "origin", "linux", TAG)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        gh = self.bin / "gh"
        gh.write_text(MOCK)
        gh.chmod(0o755)
        self.state = self.root / "gh-state.json"
        self.reset_state()
        self.event_file = self.root / "event.json"
        self.event = {"created": True, "deleted": False, "forced": False, "ref": f"refs/tags/{TAG}"}
        self.event_file.write_text(json.dumps(self.event))
        self.env = dict(os.environ, GITHUB_EVENT_PATH=str(self.event_file),
                        SIQ_TESTED_TAG_OBJECT=self.git("rev-parse", f"refs/tags/{TAG}"), PATH=f"{self.bin}:{os.environ['PATH']}",
                        GH_TOKEN="TEST-ONLY-NOT-A-CREDENTIAL", MOCK_GH_STATE=str(self.state),
                        GITHUB_EVENT_NAME="push", GITHUB_REF_TYPE="tag",
                        GITHUB_REF=f"refs/tags/{TAG}", GITHUB_REF_NAME=TAG,
                        GITHUB_SHA=self.commit, GITHUB_REPOSITORY="Palgogo/SI")
        self.assets = self.root / "assets"
        self.assets.mkdir()
        meta = release_meta.metadata(self.commit, self.epoch, tag=TAG)
        self.deb = f"siq-pack_{meta['debian_version']}_amd64.deb"
        self.arch = f"siq-pack-{meta['arch_version']}-x86_64.pkg.tar.zst"
        self.portable = f"siq-pack-{meta['release_id']}-linux-x86_64.tar.gz"
        (self.assets / "build-info.json").write_text(json.dumps(meta))
        for name in [self.deb, self.arch, self.portable, "PKGBUILD"]:
            (self.assets / name).write_text(f"neutral fake payload {name}\n")
        # A stray test-only artifact must never get uploaded.
        (self.assets / "upgrade-TEST-ONLY.pkg.tar.zst").write_text("never upload\n")
        self.write_manifest("SHA256SUMS", [self.deb, self.portable, "PKGBUILD", "build-info.json"])
        self.write_manifest("ARCH-SHA256SUMS", [self.arch])

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def reset_state(self, mode="", release=None):
        self.state.write_text(json.dumps(dict(mode=mode, release=release, assets=[], calls=[])))

    def write_manifest(self, name, names):
        output = subprocess.check_output(["sha256sum", *(f"./{file}" for file in names)],
                                         cwd=self.assets, text=True)
        (self.assets / name).write_text(output)

    def invoke(self, ok=False):
        result = subprocess.run([sys.executable, str(HERE / "publish-release.py"), str(self.assets)],
                                env=self.env, cwd=self.repo, text=True, capture_output=True)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        state = json.loads(self.state.read_text())
        published = any("--method" in call and "PATCH" in call for call in state["calls"])
        self.assertEqual(published, ok, state)
        return state

    def test_explicit_tag_publishes_and_does_not_replace_game_latest(self):
        state = self.invoke(ok=True)
        self.assertFalse(state["release"]["draft"])
        self.assertFalse(state["release"]["prerelease"])
        self.assertEqual(len(state["assets"]), 6)
        self.assertIn("make_latest=false", next(call for call in state["calls"] if "PATCH" in call))
        subprocess.run(["sha256sum", "-c", "SHA256SUMS"], cwd=self.assets, check=True,
                       stdout=subprocess.DEVNULL)

    def test_dispatch_is_build_only(self):
        self.env["GITHUB_EVENT_NAME"] = "workflow_dispatch"
        self.assertEqual(self.invoke()["calls"], [])

    def test_pr_is_build_only(self):
        self.env["GITHUB_EVENT_NAME"] = "pull_request"
        self.assertEqual(self.invoke()["calls"], [])

    def test_branch_push_is_build_only(self):
        self.env["GITHUB_REF_TYPE"] = "branch"
        self.assertEqual(self.invoke()["calls"], [])

    def test_other_repository_is_refused(self):
        self.env["GITHUB_REPOSITORY"] = "untrusted/SI"
        self.assertEqual(self.invoke()["calls"], [])

    def test_tag_not_new_is_refused(self):
        self.event["created"] = False
        self.event_file.write_text(json.dumps(self.event))
        self.assertEqual(self.invoke()["calls"], [])

    def test_forced_push_is_refused(self):
        self.event["forced"] = True
        self.event_file.write_text(json.dumps(self.event))
        self.assertEqual(self.invoke()["calls"], [])

    def test_deleted_tag_is_refused(self):
        self.event["deleted"] = True
        self.event_file.write_text(json.dumps(self.event))
        self.assertEqual(self.invoke()["calls"], [])

    def test_build_provenance_mismatch(self):
        path = self.assets / "build-info.json"
        meta = json.loads(path.read_text())
        meta["source_commit"] = "0" * 40
        path.write_text(json.dumps(meta))
        self.write_manifest("SHA256SUMS", [self.deb, self.portable, "PKGBUILD", "build-info.json"])
        self.assertEqual(self.invoke()["calls"], [])

    def test_bad_local_checksum(self):
        (self.assets / self.deb).write_text("tampered")
        self.assertEqual(self.invoke()["calls"], [])

    def test_existing_draft_remains_draft(self):
        self.reset_state(release={"tag_name": TAG, "id": 123, "draft": True, "prerelease": False})
        state = self.invoke()
        self.assertTrue(state["release"]["draft"])
        self.assertFalse(any(call[:2] == ["release", "create"] for call in state["calls"]))

    def test_existing_stable_remains_public(self):
        self.reset_state(release={"tag_name": TAG, "id": 123, "draft": False, "prerelease": False})
        self.assertFalse(self.invoke()["release"]["draft"])

    def test_newer_public_release_refused_even_when_tag_missing(self):
        self.reset_state(mode="newer-public-release")
        state = self.invoke()
        self.assertFalse(any(call[:2] == ["release", "create"] for call in state["calls"]))

    def test_bad_uploaded_digest_stays_draft(self):
        self.reset_state(mode="bad-digest")
        self.assertTrue(self.invoke()["release"]["draft"])

    def test_missing_uploaded_digest_stays_draft(self):
        self.reset_state(mode="missing-digest")
        self.assertTrue(self.invoke()["release"]["draft"])

    def test_missing_uploaded_asset_stays_draft(self):
        self.reset_state(mode="missing-asset")
        self.assertTrue(self.invoke()["release"]["draft"])

    def test_failed_upload_stays_draft(self):
        self.reset_state(mode="failed-upload")
        self.assertTrue(self.invoke()["release"]["draft"])

    def test_moved_remote_tag_refused(self):
        original = self.git("rev-parse", TAG)
        self.git("tag", "-f", "-a", TAG, "-m", "changed tag")
        self.git("push", "-q", "--force", "origin", TAG)
        # Keep the original local object to represent the tested checkout.
        self.git("update-ref", f"refs/tags/{TAG}", original)
        self.assertEqual(self.invoke()["calls"], [])

    def test_reannotated_same_commit_before_privileged_job_refused(self):
        self.git("tag", "-f", "-a", TAG, "-m", "retagged same commit after read-only build")
        self.git("push", "-q", "--force", "origin", TAG)
        self.assertEqual(self.invoke()["calls"], [])

    def test_missing_pinned_tag_object_refused(self):
        self.env.pop("SIQ_TESTED_TAG_OBJECT")
        self.assertEqual(self.invoke()["calls"], [])

    def test_remote_tag_moves_after_upload(self):
        self.reset_state(mode="tag-moves-after-upload")
        self.assertTrue(self.invoke()["release"]["draft"])

    def test_newer_stable_tag_refused(self):
        self.git("tag", "-a", "siq-pack-v2027.01.01.1", "-m", "newer")
        self.git("push", "-q", "origin", "siq-pack-v2027.01.01.1")
        self.assertEqual(self.invoke()["calls"], [])

    def test_lightweight_tag_refused(self):
        self.git("tag", "-f", TAG)
        self.git("push", "-q", "--force", "origin", TAG)
        self.assertEqual(self.invoke()["calls"], [])

    def test_commit_outside_linux_refused(self):
        self.git("checkout", "-q", "--orphan", "unrelated")
        self.git("commit", "-q", "--allow-empty", "-m", "unrelated")
        self.git("push", "-q", "--force", "origin", "unrelated:linux")
        self.git("checkout", "-q", "linux")
        self.assertEqual(self.invoke()["calls"], [])


if __name__ == "__main__":
    unittest.main()
