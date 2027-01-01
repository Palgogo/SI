#!/usr/bin/python3
"""Deterministic unit tests for the image-based visual assertions (no display needed)."""
import io
from pathlib import Path
import tempfile
import unittest
import zipfile
import xml.etree.ElementTree as ET
from PIL import Image, ImageDraw

import choice_media
import colors


class BoardColorTests(unittest.TestCase):
    def test_wrong_and_selected_are_disjoint(self):
        # CSS gradients and real CI pixels from the selected, wrong and correct states.
        for rgb in [(180, 40, 40), (206, 38, 25), (170, 24, 13), (119, 14, 6), (206, 32, 19)]:
            with self.subTest(rgb=rgb):
                self.assertEqual(colors.name(rgb), "red")
        for rgb in [(199, 59, 28), (226, 111, 29), (220, 100, 25)]:
            with self.subTest(rgb=rgb):
                self.assertEqual(colors.name(rgb), "orange")
        self.assertEqual(colors.name((44, 203, 95)), "green")
        self.assertEqual(colors.name((48, 52, 80)), "grey")

    def test_four_card_colors(self):
        im = Image.new("RGB", (1280, 720), (255, 255, 255))
        d = ImageDraw.Draw(im)
        for y, col in zip((.28, .48, .68, .88), ((180, 40, 40), (44, 203, 95), (48, 52, 80), (48, 52, 80))):
            d.rectangle((1000, int(720 * (y - .07)), 1279, int(720 * (y + .07))), fill=col)
        self.assertEqual(colors.read_colors(im), dict(A="red", B="green", C="grey", D="grey"))


class MarkerTests(unittest.TestCase):
    def test_authored_fixture(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "test.siq"
            choice_media.make_pack(Path(__file__).with_name("options.xml"), path)
            with zipfile.ZipFile(path) as z:
                root = ET.fromstring(z.read("content.xml"))
                marker = root.find(".//{*}param[@name='answer']/{*}item")
                self.assertEqual(marker.get("type"), "image")
                self.assertEqual(marker.get("isRef"), "True")
                im = Image.open(io.BytesIO(z.read("Images/" + marker.text)))
                self.assertEqual(im.size, (960, 540))
                self.assertEqual(root.find(".//{*}right/{*}answer").text, "B")

    def test_marker_detection(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "screen.png"
            screen = Image.new("RGB", (1280, 720), (48, 52, 80))
            screen.save(path)
            self.assertEqual(choice_media.check(path, "absent"), 0)
            self.assertEqual(choice_media.check(path, "present"), 1)
            marker = Image.new("RGB", (640, 360), choice_media.MAGENTA)
            ImageDraw.Draw(marker).rectangle((320, 0, 639, 359), fill=choice_media.CYAN)
            screen.paste(marker, (100, 250))
            screen.save(path)
            self.assertEqual(choice_media.check(path, "absent"), 1)
            self.assertEqual(choice_media.check(path, "present"), 0)


if __name__ == "__main__":
    unittest.main()
