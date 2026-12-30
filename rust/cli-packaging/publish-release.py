#!/usr/bin/env python3
"""Publish only the explicit, fully tested siq-pack stable tag; never edit an old release."""
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys

import release_meta

REPO = "Palgogo/SI"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def gh_api(path):
    # A listing (not GET by tag) includes drafts visible to this job's token.
    remaining = command("gh", "api", path, "--paginate")
    decoder = json.JSONDecoder()
    pages = []
    while remaining:
        page, end = decoder.raw_decode(remaining)
        require(isinstance(page, list), "unexpected paginated GitHub API response")
        pages.append(page)
        remaining = remaining[end:].lstrip()
    require(bool(pages), "empty GitHub API response")
    return pages


def matching_releases(tag):
    releases = [item for page in gh_api(f"repos/{REPO}/releases?per_page=100") for item in page]
    release_meta.check_tag_order(tag, [item["tag_name"] for item in releases
                                       if not item["draft"] and not item["prerelease"]])
    return [item for item in releases if item["tag_name"] == tag]


def sha(path):
    require(path.is_file() and not path.is_symlink(), f"not a regular release file: {path.name}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_manifest(path, expected):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536,
            f"invalid checksum manifest: {path.name}")
    result = {}
    for line in path.read_text().splitlines():
        match = re.fullmatch(r"([0-9a-f]{64}) [ *](?:\./)?([^/\\]+)", line)
        require(match is not None, f"invalid checksum entry in {path.name}")
        digest, name = match.groups()
        require(name in expected and name not in result, f"unexpected checksum entry: {name}")
        require(sha(path.parent / name) == digest, f"checksum mismatch: {name}")
        result[name] = digest
    require(result.keys() == set(expected), f"incomplete checksum manifest: {path.name}")


def verify_tag(tag, commit, tag_object):
    ref = f"refs/tags/{tag}"
    require(re.fullmatch(r"[0-9a-f]{40}", tag_object) is not None, "missing exact tested tag object")
    require(command("git", "rev-parse", ref) == tag_object
            and command("git", "cat-file", "-t", tag_object) == "tag",
            "annotated tag object differs from the read-only package gate")
    require(command("git", "rev-parse", f"{ref}^{{commit}}") == commit,
            "tag and tested source differ")
    remote = {}
    for row in command("git", "ls-remote", "origin", "refs/heads/linux", "refs/tags/siq-pack-v*").splitlines():
        digest, name = row.split("\t")
        remote[name] = digest
    require(remote.get(ref) == tag_object and remote.get(ref + "^{}") == commit,
            "remote stable tag moved or is missing")
    linux = remote.get("refs/heads/linux")
    require(linux is not None and subprocess.run(
        ["git", "merge-base", "--is-ancestor", commit, linux], check=False
    ).returncode == 0, "tested commit is not reachable from current origin/linux")
    release_meta.check_tag_order(tag, [
        branch.removeprefix("refs/tags/") for branch in remote
        if branch.startswith("refs/tags/") and not branch.endswith("^{}")
    ])


def verify_release(tag, expected, draft):
    matches = matching_releases(tag)
    require(len(matches) == 1, "expected exactly one matching release")
    item = matches[0]
    require(item["draft"] is draft and item["prerelease"] is False,
            "unexpected release state")
    assets = [asset for page in gh_api(f"repos/{REPO}/releases/{item['id']}/assets?per_page=100")
              for asset in page]
    require(len(assets) == len(expected), "unexpected uploaded asset count")
    for asset in assets:
        name = asset["name"]
        require(name in expected and asset["state"] == "uploaded",
                f"unexpected uploaded asset: {name}")
        digest, size = expected[name]
        require(asset.get("digest") == f"sha256:{digest}" and asset["size"] == size,
                f"uploaded asset size or SHA-256 differs: {name}")
    require({asset["name"] for asset in assets} == expected.keys(), "missing uploaded asset")
    require(type(item["id"]) is int and item["id"] > 0, "invalid release identity")
    return item["id"]


def prepare_assets(directory, metadata):
    artifact_metadata = json.loads((directory / "build-info.json").read_text())
    require(all(artifact_metadata.get(k) == v for k, v in metadata.items()),
            "build-info provenance does not match the stable tag")
    deb = f"siq-pack_{metadata['debian_version']}_amd64.deb"
    arch = f"siq-pack-{metadata['arch_version']}-x86_64.pkg.tar.zst"
    portable = f"siq-pack-{metadata['release_id']}-linux-x86_64.tar.gz"
    files = [deb, portable, "PKGBUILD", "build-info.json"]
    read_manifest(directory / "SHA256SUMS", files)
    read_manifest(directory / "ARCH-SHA256SUMS", [arch])
    files.insert(1, arch)
    files.append("SHA256SUMS")
    (directory / "SHA256SUMS").write_text("".join(
        f"{sha(directory / name)}  {('./' if name in {deb, arch, portable} else '')}{name}\n"
        for name in files[:-1]
    ))
    expected = {name: (sha(directory / name), (directory / name).stat().st_size)
                for name in files}
    return files, expected


def publish(directory, environment):
    tag = environment.get("GITHUB_REF_NAME", "")
    commit = environment.get("GITHUB_SHA", "")
    require(environment.get("GITHUB_REPOSITORY") == REPO
            and environment.get("GITHUB_EVENT_NAME") == "push"
            and environment.get("GITHUB_REF_TYPE") == "tag"
            and environment.get("GITHUB_REF") == f"refs/tags/{tag}",
            "publication requires a stable tag push in Palgogo/SI")
    event_file = environment.get("GITHUB_EVENT_PATH")
    require(bool(event_file), "missing push event payload")
    event = json.loads(pathlib.Path(event_file).read_text())
    require(event.get("created") is True and event.get("deleted") is False
            and event.get("forced") is False and event.get("ref") == f"refs/tags/{tag}",
            "publication requires a newly created stable tag, not a forced update or deletion")
    require(command("git", "rev-parse", "HEAD") == commit, "checkout is not the tested commit")
    metadata = release_meta.metadata(commit, command("git", "log", "-1", "--format=%ct"), tag=tag)
    tag_object = environment.get("SIQ_TESTED_TAG_OBJECT", "")
    verify_tag(tag, commit, tag_object)

    files, expected = prepare_assets(directory, metadata)
    require(not matching_releases(tag), "refuse existing draft or release; review it separately")
    verify_tag(tag, commit, tag_object)
    subprocess.run(["gh", "release", "create", tag,
                    *(str(directory / name) for name in files),
                    "--draft", "--latest=false", "--verify-tag", "--target", commit,
                    "--title", f"siq-pack {tag.removeprefix('siq-pack-v')}",
                    "--notes-file", "rust/cli-packaging/CHANGELOG.md", "--repo", REPO], check=True)

    # A failed upload/check leaves a nonpublic draft for manual investigation.
    release_id = verify_release(tag, expected, draft=True)
    verify_tag(tag, commit, tag_object)
    # Publish by exact release ID, not a second tag lookup. Never mark CLI latest.
    require(verify_release(tag, expected, draft=True) == release_id, "draft identity changed")
    command("gh", "api", f"repos/{REPO}/releases/{release_id}", "--method", "PATCH",
            "--field", "draft=false", "--field", "prerelease=false",
            "--raw-field", "make_latest=false")
    require(verify_release(tag, expected, draft=False) == release_id, "published release identity changed")


if __name__ == "__main__":
    try:
        require(len(sys.argv) == 2, "usage: publish-release.py ASSET_DIRECTORY")
        publish(pathlib.Path(sys.argv[1]).resolve(), os.environ)
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as exc:
        print(f"Refuse publication: {exc}", file=sys.stderr)
        sys.exit(1)
