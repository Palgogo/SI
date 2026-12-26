#!/usr/bin/env python3
"""Compare the actual Full HD Rust board to the checked-in C# reference layout."""
import csv
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

binary = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=True)
root = Path(__file__).resolve().parents[2]
source = root / "rust/fixtures/board-text"
pack = output / "board-text.siq"
for name in ("board-table", "host-table"):
    shutil.copyfile(root / f"docs/linux/screenshots/{name}.png", output / f"original-{name}.png")

with ZipFile(pack, "w", compression=ZIP_DEFLATED) as archive:
    for name in ("content.xml", "[Content_Types].xml"):
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = ZIP_DEFLATED
        archive.writestr(info, (source / name).read_bytes())


def cmd(*args):
    return subprocess.check_output(args, text=True, timeout=15, stderr=subprocess.PIPE)


def park(window, x, y, width=None, height=None):
    if width and height:
        cmd("xdotool", "windowsize", window, str(width), str(height))
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        cmd("xdotool", "windowmove", window, str(x), str(y))
        geometry = dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line)
        if abs(int(geometry["X"])-x) <= 2 and abs(int(geometry["Y"])-y) <= 2 and (
                width is None or (int(geometry["WIDTH"]) == width and int(geometry["HEIGHT"]) == height)):
            print("window geometry", window, geometry, flush=True)
            return
        time.sleep(0.25)
    raise AssertionError(f"window did not move/resize: {geometry}")


def capture_root(window, path):
    # Crop the actual virtual desktop, not XGetImage on an obscured client
    # drawable (which can return stale pixels after opening another window).
    g = dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line)
    geom = f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}"
    cmd("import", "-window", "root", "-crop", geom, "+repage", str(path))


def words(path, langs="eng+rus"):
    mask = subprocess.check_output(
        ["convert", str(path), "-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"], timeout=15,
    )
    data = subprocess.run(
        ["tesseract", "stdin", "stdout", "-l", langs, "--psm", "11", "tsv"],
        input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=15,
    ).stdout.decode()
    return [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]


def capture(window, path, predicate, langs="eng+rus"):
    deadline = time.monotonic() + 25
    result = []
    while time.monotonic() < deadline:
        cmd("xdotool", "windowraise", window)
        cmd("xdotool", "windowfocus", window)
        capture_root(window, path)
        result = words(path, langs)
        if predicate(result):
            return result
        time.sleep(0.25)
    raise AssertionError(f"{path.name}: OCR {[r['text'] for r in result]}")


def window(name):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        try:
            ids = cmd("xdotool", "search", "--onlyvisible", "--name", f"^{name}$").split()
            if len(ids) == 1:
                return ids[0]
        except subprocess.CalledProcessError:
            pass
        time.sleep(0.2)
    raise RuntimeError(f"No {name} window")


def click(window, result, label, index=0):
    matches = [r for r in result if r["text"].casefold() == label.casefold()]
    r = matches[index]
    cmd("xdotool", "windowraise", window)
    cmd("xdotool", "windowfocus", window)
    cmd("xdotool", "mousemove", "--window", window, str(int(r["left"])+int(r["width"])//2),
        str(int(r["top"])+int(r["height"])//2), "click", "1")
    cmd("xdotool", "mousemove", "--window", window, "2", "2")


def color(path, x, y):
    raw = cmd("convert", str(path), "-crop", f"16x16+{x}+{y}", "+repage", "-scale", "1x1!",
              "-format", "%[fx:r],%[fx:g],%[fx:b]", "info:")
    return [round(float(c)*255) for c in raw.split(",")]



def glyph_geometry(w, h, row, col):
    header = .165 if w >= 1100 else .267
    row_height = h*(1-header)/5
    cell_width = w*.12
    inset = max(6, int(w/192))
    x = int(w*.4 + col*cell_width + inset)
    y = int(h*header + row*row_height + inset)
    return f"{int(cell_width-2*inset)}x{int(row_height-2*inset)}+{x}+{y}"


def glyph_mask(path, geometry):
    # The original board uses the exact same Geologica font. Compare the
    # shape of actual rendered digits to independently captured C# glyphs.
    # This avoids otherwise frequent 300/500 OCR confusion. Aspect ratio
    # catches missing/truncated digits before the normalized shape comparison.
    args = ["convert",str(path),"-crop",geometry,"+repage","-colorspace","Gray",
            "-threshold","55%","-trim","+repage"]
    w,h = map(int,cmd(*args,"-format","%w %h","info:").split())
    raw = subprocess.check_output([*args,"-resize","96x52!","-depth","8","gray:-"],timeout=15)
    assert len(raw)==96*52 and w>6 and h>6,(path.name,geometry,w,h)
    return raw,w/h


def verify_grid(path):
    w,h = map(int,cmd("identify","-format","%w %h",str(path)).split())
    ref = output/"original-board-table.png"
    templates = [glyph_mask(ref,glyph_geometry(1920,1080,0,col)) for col in range(5)]
    evidence = []
    for row in range(5):
        for col in range(5):
            actual,aspect = glyph_mask(path,glyph_geometry(w,h,row,col))
            distances = [sum(abs(a-b) for a,b in zip(actual,mask))/(255*len(actual))
                         for mask,_ in templates]
            nearest = min(range(5),key=distances.__getitem__)
            expected = (col+1)*100
            distance = distances[col]
            aspect_delta = abs(aspect/templates[col][1]-1)
            assert nearest==col and distance<=.16 and aspect_delta<=.18, (
                path.name,row,col,expected,(nearest+1)*100,distances,aspect_delta)
            assert sorted(distances)[1]-distance>.008,(path.name,row,col,distances)
            evidence.append(f"row={row+1} col={col+1} value={expected} glyph_distance={distance:.3f} aspect_delta={aspect_delta:.3f}")
    (path.with_suffix(".cells.txt")).write_text("\n".join(evidence)+"\n")


def verify_names(path, width, height, names):
    # Compare ten name glyphs to the original board, not only OCR
    # (the latter confuses some short Cyrillic labels at small sizes).
    rows = 2 if width < 1100 else 1
    cols = (len(names)+rows-1)//rows
    cards_h = height*(.224 if rows==2 else .122)
    ref = output/"original-board-table.png"
    templates = [glyph_mask(ref,f"192x70+{i*192}+0") for i in range(len(names))]
    name_evidence = []
    for i,name in enumerate(names):
        c,r = i%cols,i//cols
        cell_width = width/cols
        cell_h = cards_h/rows
        geometry = f"{int(cell_width)}x{int(cell_h*.53)}+{int(c*cell_width)}+{int(r*cell_h)}"
        actual,aspect = glyph_mask(path,geometry)
        distances = [sum(abs(a-b) for a,b in zip(actual,mask))/(255*len(actual))
                     for mask,_ in templates]
        closest = min(range(len(names)), key=distances.__getitem__)
        aspect_delta=abs(aspect/templates[i][1]-1)
        assert closest==i and distances[i]<=.20 and aspect_delta<=.22, (
            path.name,name,names[closest],distances,aspect_delta)
        name_evidence.append(f"{name}: glyph_distance={distances[i]:.3f}, aspect_delta={aspect_delta:.3f}")
    path.with_suffix(".names.txt").write_text("\n".join(name_evidence)+"\n", encoding="utf-8")


def verify_at_resolution(board, path, width, height, names):
    park(board, 1450, 0, width, height)
    deadline = time.monotonic() + 35
    failure = None
    while time.monotonic() < deadline:
        capture_root(board,path)
        try:
            assert cmd("identify","-format","%wx%h",str(path)) == f"{width}x{height}"
            verify_grid(path)
            verify_names(path, width, height, names)
            return
        except AssertionError as error:
            failure = error
            time.sleep(.25)
    raise AssertionError(f"{path.name}: {failure}")


players = ["Аня","Борис","Вера","Глеб","Даша","Егор","Женя","Зоя","Игорь","Катя"]
theme_names = ["Космос","География","Наука","Видео","Музыка"]
prices = [str(x) for x in range(100, 501, 100)]
with (output / "full-hd.log").open("w") as log:
    process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(pack), *players], env=dict(os.environ, WINIT_UNIX_BACKEND="x11"), stdout=log, stderr=subprocess.STDOUT)
    try:
        host = window("SIGame Native Host")
        park(host, 0, 0, 1366, 850)
        # Wait until resized host has actually laid out the fifth row.
        host_words = capture(host, output/"rust-host-table.png",
            lambda r: any(w["text"]=="OPEN" for w in r) and any(w["text"]=="EXIT" and int(w["left"])>1200 for w in r) and any(w["text"]=="Музыка" and int(w["left"])<300 and int(w["top"])>500 for w in r), "eng+rus")
        click(host, host_words, "OPEN")
        board = window("SIGame Player Board")
        park(board, 1450, 0, 1920, 1080)
        rust = output/"rust-board-table.png"
        def render_at(result, min_last_row_y):
            return set(theme_names).issubset({w["text"] for w in result}) and any(
                word["text"]=="Музыка" and int(word["top"])>min_last_row_y for word in result)
        result = capture(board, rust, lambda r: render_at(r, 900))
        verify_grid(rust)
        assert cmd("identify","-format","%wx%h",str(rust)) == "1920x1080"
        seen = {w["text"] for w in result}
        assert set(theme_names).issubset(seen), seen
        # A mixed-language whole-screen OCR pass can transcribe a perfectly
        # visible Cyrillic name as Latin (e.g. Женя). Verify all ten actual
        # name glyphs against the independent C# templates at Full HD too.
        verify_names(rust, 1920, 1080, players)
        # The original contains the same 10 player names, themes and 25 prices.
        # Check all name cards separately to avoid OCR merging adjacent columns.
        for index, name in enumerate(players):
            crop = output/"card-sample.png"
            cmd("convert", str(rust), "-crop", f"192x132+{index*192}+0", "+repage", str(crop))
            card = " ".join(w["text"] for w in words(crop,"rus"))
            assert name.casefold() in card.casefold(), (name, card)
        crop.unlink()
        (output/"full-hd-ocr.txt").write_text(" ".join(w["text"] for w in result)+"\n", encoding="utf-8")
        # Sample non-text background regions across each row. This is a tolerant
        # palette/layout comparison against the real checked-in C# screenshot,
        # not a misleading full-frame pixel equality check.
        reference = output/"original-board-table.png"
        evidence = []
        for y in (195, 375, 555, 735, 915):
            for x in (20, 800, 1030, 1260, 1490, 1720):
                expected, actual = color(reference,x,y), color(rust,x,y)
                delta = max(abs(a-b) for a,b in zip(expected,actual))
                evidence.append(f"{x},{y}: C#={expected} Rust={actual} max_delta={delta}")
                assert delta <= 16,(x,y,expected,actual)
        (output/"palette-comparison.txt").write_text("\n".join(evidence)+"\n")
        # Also capture the reference-sized host after the actual board opens.
        park(host, 0, 0, 1366, 850)
        capture(host, output/"rust-host-board-open.png", lambda r: any(w["text"]=="CLOSE" for w in r) and any(w["text"]=="EXIT" and int(w["left"])>1200 for w in r), "eng+rus")
        # Same actual board, reduced window: retain all 25 cell prices.
        verify_at_resolution(board, output/"rust-board-720p.png", 1280, 720, players)
        verify_at_resolution(board, output/"rust-board-16x10.png", 1280, 800, players)
        verify_at_resolution(board, output/"rust-board-compact.png", 820, 640, players)
        # Real compact host layout as well, all five themes accessible with visible NEXT and scores.
        park(host, 0, 0, 820, 640)
        capture(host, output/"rust-host-compact.png", lambda r: any(w["text"]=="NEXT" for w in r) and any(w["text"]=="Музыка" for w in r), "eng+rus")
        print("Full HD: 10 cards, 5 themes, 25 prices, 30 palette regions; 720p, 16:10 and compact: 25 prices and 10 names each.", flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
