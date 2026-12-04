#!/usr/bin/env python3
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("deploy_site", Path(__file__).with_name("deploy-site.py"))
deploy_site = importlib.util.module_from_spec(spec)
spec.loader.exec_module(deploy_site)


class Manifest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.stage = Path(self.temp.name)
        for name in deploy_site.REQUIRED:
            (self.stage / name).parent.mkdir(parents=True, exist_ok=True)
            (self.stage / name).write_text(name)

    def tearDown(self):
        self.temp.cleanup()

    def test_root_is_checked_as_index(self):
        files = deploy_site.manifest(self.stage)
        self.assertEqual(files[""], files["index.html"])

    def test_missing_release_path_is_refused(self):
        (self.stage / "app/SHA256SUMS").unlink()
        with self.assertRaisesRegex(deploy_site.Failure, "app/SHA256SUMS"):
            deploy_site.manifest(self.stage)

    def test_preview_stage_is_refused(self):
        (self.stage / "index.html").write_text('<body data-test-catalog="true">')
        with self.assertRaisesRegex(deploy_site.Failure, "Preview"):
            deploy_site.manifest(self.stage)
        (self.stage / "index.html").write_text("index")
        (self.stage / "store-test").mkdir()
        with self.assertRaisesRegex(deploy_site.Failure, "Preview"):
            deploy_site.manifest(self.stage)

    def test_symlink_is_refused(self):
        (self.stage / "link.html").symlink_to(self.stage / "index.html")
        with self.assertRaisesRegex(deploy_site.Failure, "Symbolic"):
            deploy_site.manifest(self.stage)

    def test_relay_file_limit(self):
        for i in range(deploy_site.MAX_FILES):
            (self.stage / f"f{i}.txt").write_text("x")
        with self.assertRaisesRegex(deploy_site.Failure, "limits"):
            deploy_site.manifest(self.stage)

    def test_public_copy_is_expected_without_email_off_markers(self):
        (self.stage / "privacy.html").write_text("mail <!--email_off--><b>a@x</b><!--/email_off-->.")
        served = "mail <b>a@x</b>.".encode()
        self.assertEqual(deploy_site.public_digest(self.stage, "privacy.html"), deploy_site.hashlib.sha256(served).hexdigest())
        self.assertEqual(deploy_site.public_digest(self.stage, ""), deploy_site.manifest(self.stage)["index.html"])


if __name__ == "__main__":
    unittest.main()
