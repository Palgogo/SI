#!/usr/bin/env python3
"""Fail packaging if an embedded font changes without reviewing its notice."""
import hashlib
import json
from pathlib import Path
import sys

repo = Path(sys.argv[1])
metadata = json.loads(Path(sys.argv[2]).read_text())
resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
iced = [
    package for package in metadata["packages"]
    if package["name"] == "iced_graphics" and package["id"] in resolved
]
if len(iced) != 1 or iced[0]["version"] != "0.13.0":
    raise SystemExit("Review embedded fonts and their notices for the new iced_graphics version")
fonts = Path(iced[0]["manifest_path"]).parent / "fonts"
reviewed = {
    repo / "src/SImulator/SImulator/webtable/e30b805477ba6904b1b0.ttf":
        "84c64f3d512f8231b6140c6365ee6a6ea65fa0329b0138dd7f8f159d27212df3",
    fonts / "FiraSans-Regular.ttf":
        "3dabf3d48bf4599f95cffd92f99ea426a014d5311f52a5eb5ec3af265e97cd97",
    fonts / "Iced-Icons.ttf":
        "89ce457409339061b0333d2ed374e4e3666a3c673304505963078d67b61efb77",
}
for font, expected in reviewed.items():
    if hashlib.sha256(font.read_bytes()).hexdigest() != expected:
        raise SystemExit(f"Review embedded font notice after font change: {font.name}")
    print(f"Reviewed embedded font: {font.name} {expected}")
