#!/usr/bin/env python3
"""Build a real, reproducible SIQ archive from the original text-only test pack."""
import argparse
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path)
args = parser.parse_args()
source = Path(__file__).resolve().parent / "minimal-text"
# Fixed timestamps and explicit archive entries make the fixture reproducible.
with ZipFile(args.output, "w", compression=ZIP_DEFLATED) as archive:
    for name in ("content.xml", "[Content_Types].xml"):
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = ZIP_DEFLATED
        archive.writestr(info, (source / name).read_bytes())
