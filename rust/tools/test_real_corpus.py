"""Public structural tests only. Real media belongs outside the repository."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import real_corpus as qa


class CorpusTests(unittest.TestCase):
    def make_pack(self, root):
        secret = "PRIVATE-NAME-AND-ANSWER"
        name = f"{secret}.siq"
        pack = root / name
        xml = f"""<package xmlns="{qa.NS}" name="{secret}" version="5"><rounds>
          <round name="{secret}"><themes><theme name="{secret}"><questions>
          <question price="100"><params><param name="question" type="content">
          <item type="image" isRef="True">{secret}.webp</item></param>
          <param name="answer" type="content"><item type="image" isRef="true">{secret}.webp</item>
          </param></params><right><answer>{secret}</answer></right></question>
          </questions></theme></themes></round></rounds></package>"""
        with zipfile.ZipFile(pack, "w") as archive:
            archive.writestr("content.xml", xml)
            archive.writestr(f"Images/{secret}.webp", b"exact-original-bytes")
            archive.writestr(f"Audio/{secret}.mp3", b"not-a-real-clip")
            archive.writestr(f"Images/{secret}-duplicate.jpg", b"first")
            archive.writestr(f"Images/{secret}-duplicate.jpg", b"second")
        return secret, pack

    def test_inventory_and_selection_redact_names(self):
        with tempfile.TemporaryDirectory() as temp:
            secret, pack = self.make_pack(Path(temp))
            report, assets = qa.inspect_pack(pack, 1)
            self.assertEqual(report["questions"], 1)
            self.assertEqual(report["media_by_extension"], {"mp3": 1, "webp": 1})
            self.assertNotIn(secret, json.dumps(report))
            selected = qa.select_assets(assets)
            self.assertEqual(len(selected), 2)
            images = [item for item in selected if item[0].kind == "image"]
            self.assertEqual(images[0][1], ["answer", "question"])

    def test_image_card_preserves_bytes_not_names(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            secret, pack = self.make_pack(root)
            _, assets = qa.inspect_pack(pack, 1)
            image = next(asset for asset in assets if asset.kind == "image")
            mini = qa.make_image_pack(image, root)
            with zipfile.ZipFile(mini) as z:
                self.assertEqual(z.read("Images/sample.webp"), b"exact-original-bytes")
                xml = z.read("content.xml").decode()
                self.assertNotIn(secret, xml)
                self.assertIn('name="question"', xml)
                self.assertIn('name="answer"', xml)
            self.assertFalse((root / "original-image").exists())

    def test_diagnostics_do_not_repeat_pack_errors(self):
        self.assertEqual(qa.diagnostic("filename PRIVATE: unsupported XML element"), "xml-element")
        self.assertEqual(qa.diagnostic("Game failed: final themes require a name and a question"),
                         "empty-final-theme")
        self.assertNotEqual(qa.diagnostic("invalid content display"), "display-unavailable")
        self.assertNotEqual(qa.diagnostic("missing media: XOpenDisplayFailed"), "display-unavailable")
        self.assertEqual(qa.diagnostic("panicked at winit: XNotSupported(XOpenDisplayFailed)"), "display-unavailable")
        self.assertEqual(qa.diagnostic("arbitrary private detail"), "unclassified")

    def test_preflight_separate_from_startup(self):
        with patch.object(qa, "run_quiet", return_value={"result": "fail", "code": "display-unavailable", "exit": 101}):
            self.assertEqual(qa.preflight("host", "pack", 4)["result"], "reached-display")
        with patch.object(qa, "run_quiet", return_value={"result": "pass"}):
            self.assertEqual(qa.preflight("host", "pack", 4)["result"], "fail")
        with patch.object(qa, "run_quiet", return_value={"result": "fail", "code": "image-error"}):
            self.assertEqual(qa.preflight("host", "pack", 4)["code"], "image-error")

    def test_trace_counts_verify_terminal_events_and_scrub_content(self):
        events = [{"e": label, "question": "PRIVATE-ANSWER"} for label in
                  ("driver.start", "OnRound", "OnQuestionStart", "OnContentStart",
                   "OnQuestionEnd", "OnPackageEnd", "driver.end")]
        encoded = "\n".join(json.dumps(e) for e in events).encode()
        report = qa.trace_counts(encoded)
        self.assertEqual(report["result"], "pass")
        self.assertEqual(report["questions_started"], 1)
        self.assertEqual(report["questions_ended"], 1)
        self.assertNotIn("PRIVATE-ANSWER", json.dumps(report))
        self.assertEqual(qa.trace_counts(b"{}")["code"], "incomplete-trace")
        self.assertEqual(qa.trace_counts(b"not-json-private")["code"], "invalid-trace")

    def test_public_report_contains_only_ordinals(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            secret, _ = self.make_pack(root)
            stdout = io.StringIO()
            args = ["real_corpus.py", "--corpus", str(root), "--bin", str(root), "--expect-packs", "1"]
            with patch("sys.argv", args), patch.object(qa, "run_quiet", return_value={"result": "pass"}), \
                 patch.object(qa, "preflight", return_value={"result": "reached-display"}), \
                 patch.object(qa, "engine_trace", return_value={"result": "pass"}), \
                 contextlib.redirect_stdout(stdout):
                self.assertEqual(qa.main(), 0)
            report = stdout.getvalue()
            self.assertNotIn(secret, report)
            self.assertNotIn(str(root), report)
            self.assertEqual(json.loads(report)["packs"][0]["pack"], 1)


if __name__ == "__main__":
    unittest.main()
