#!/usr/bin/python3
"""Build and check a synthetic SIQ whose answer is a distinctive wide PNG, not a text fallback.

choice_media.py pack options.xml OUTPUT.siq
choice_media.py check IMAGE.png absent|present

No third-party media: both coloured bands are generated here. Use both colours and a
minimum area in the media pane to distinguish the actual image from the board UI.
"""
import io
import sys
import zipfile
import xml.etree.ElementTree as ET
from collections import Counter
from PIL import Image, ImageDraw


MARKER = "vscreen-marker.png"
WIDTH, HEIGHT = 960, 540
MAGENTA, CYAN = (223, 0, 221), (0, 239, 251)


def make_pack(options_xml, output):
    root = ET.parse(options_xml).getroot()
    ns = root.tag.split("}")[0][1:]
    ET.register_namespace("", ns)
    params = root.find(".//{%s}question/{%s}params" % (ns, ns))
    answer = ET.SubElement(params, "{%s}param" % ns, {"name": "answer", "type": "content"})
    ET.SubElement(answer, "{%s}item" % ns, {"type": "image", "isRef": "True"}).text = MARKER
    root.set("name", "Offline choice with explicit image reveal")
    root.set("id", "00000000-0000-0000-0000-000000000045")
    marker = Image.new("RGB", (WIDTH, HEIGHT), MAGENTA)
    ImageDraw.Draw(marker).rectangle((WIDTH // 2, 0, WIDTH - 1, HEIGHT - 1), fill=CYAN)
    png = io.BytesIO()
    marker.save(png, "PNG")
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("content.xml", ET.tostring(root, encoding="utf-8", xml_declaration=True))
        z.writestr("Images/" + MARKER, png.getvalue())
        z.writestr("[Content_Types].xml", '<?xml version="1.0" encoding="utf-8"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="xml" ContentType="si/xml" />'
            '<Default Extension="png" ContentType="image/png" /></Types>')


def marker_counts(im):
    # Count the marker colours over the left 70% of the screen; the rest contains options.
    # Work with palette neighbourhoods to tolerate compositor rounding.
    im = im.convert("RGB")
    w, h = im.size
    pixels = Counter(im.crop((0, 0, int(w * .70), h)).getdata())
    return tuple(sum(count for pixel, count in pixels.items()
        if max(abs(x - y) for x, y in zip(pixel, colour)) <= 12) / (w * h)
        for colour in (MAGENTA, CYAN))


def check(image, expect):
    magenta, cyan = marker_counts(Image.open(image))
    if expect == "absent":
        ok = magenta < .002 and cyan < .002
    elif expect == "present":
        # At least 3% of the whole board per band. A visible full left-pane image is much larger.
        ok = magenta > .03 and cyan > .03
    else:
        raise ValueError(f"unknown expectation {expect}")
    print(f"{'ok  ' if ok else 'FAIL'} {image}: marker {expect}, magenta {magenta:.1%}, cyan {cyan:.1%}")
    return 0 if ok else 1


if __name__ == "__main__":
    mode, arg1, arg2 = sys.argv[1:]
    if mode == "pack":
        make_pack(arg1, arg2)
    elif mode == "check":
        sys.exit(check(arg1, arg2))
    else:
        raise ValueError(f"unknown mode {mode}")
