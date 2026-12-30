#!/usr/bin/env python3
"""Canonical date/hash version, native ordering and immutable release identity."""
import argparse
import datetime as dt
import json
import re

TAG = re.compile(r"siq-pack-v([0-9]{4}\.[0-9]{2}\.[0-9]{2})\.([1-9][0-9]{0,8})\Z")
SEQ = re.compile(r"[1-9][0-9]{0,8}\Z")


def metadata(commit, epoch, sequence=None, tag=None):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("full lowercase Git SHA required")
    if not re.fullmatch(r"[0-9]+", str(epoch)):
        raise ValueError("nonnegative commit epoch required")
    stamp = dt.datetime.fromtimestamp(int(epoch), dt.timezone.utc)
    date = stamp.strftime("%Y.%m.%d")
    if tag is not None:
        match = TAG.fullmatch(tag)
        if not match or sequence is not None:
            raise ValueError("release tag must be siq-pack-vYYYY.MM.DD.N; no sequence override")
        date, sequence = match.groups()
        dt.date.fromisoformat(date.replace(".", "-"))
    if sequence is None or not SEQ.fullmatch(str(sequence)):
        raise ValueError("sequence must be positive, unpadded, at most nine digits")
    short = commit[:7]
    native = f"{date}.{sequence}"
    return {
        "schema_version": 1,
        "version": f"{date}+g{short}",
        "sequence": int(sequence),
        "source_commit": commit,
        "source_date_epoch": int(epoch),
        "release_tag": tag,
        "release_id": f"{native}.g{short}",
        "debian_version": f"{native}+g{short}-1",
        "arch_version": f"{native}.g{short}-1",
        "platform": "linux-x86_64",
    }


def check_tag_order(tag, existing):
    current = TAG.fullmatch(tag)
    if not current:
        raise ValueError("invalid CLI release tag")
    date, sequence = current.groups()
    candidate = (dt.date.fromisoformat(date.replace(".", "-")), int(sequence))
    for value in existing:
        other = TAG.fullmatch(value)
        if other and value != tag:
            try:
                previous = (dt.date.fromisoformat(other[1].replace(".", "-")), int(other[2]))
            except ValueError:
                # A noncanonical calendar date is not a valid release.
                continue
            if previous >= candidate:
                raise ValueError(f"release version is not greater than existing {value}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--epoch", required=True)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--sequence")
    group.add_argument("--tag")
    parser.add_argument("--check-order", action="store_true", help="read existing Git tags on stdin and enforce monotonic sequence")
    args = parser.parse_args()
    try:
        if args.check_order:
            import sys
            check_tag_order(args.tag or "", sys.stdin.read().splitlines())
        print(json.dumps(metadata(args.commit, args.epoch, args.sequence, args.tag), sort_keys=True, indent=2))
    except (ValueError, OverflowError, OSError) as exc:
        parser.error(str(exc))
