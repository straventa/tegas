"""action-check.sh, the script of action.yml, with a made-up `tegas`, and
with the built one for your own profiles."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

from load import ROOT
from test_skill import program

PROFILE = """{"profile-format": 1, "rule-set": 1, "name": "visit-note", "version": "1.0",
"title": "Visit note", "untagged-total": "error", "fields": {"client": "text"},
"rules": [{"kind": "required", "field": "client"}]}
"""
NOTE = """---
format: 1
profile: visit-note@1.0
title: A visit
lang: en
client: Example Harbour Hotels
---

Hello.
"""


# On Windows the job of the action in checks.yml tries the script.
@unittest.skipUnless(os.name == "posix", "a made-up program as a shell script")
class Action(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = pathlib.Path(temp.name)
        self.repo = self.temp / "repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "-q", self.repo], check=True)
        (self.repo / "a.tegas").write_text("x\n")
        (self.temp / "tegas").write_text('#!/bin/sh\necho \'{"files":[]}\'\n')
        (self.temp / "tegas").chmod(0o755)

    def check(self, files, **more):
        env = {"PATH": os.environ["PATH"], "TEGAS_BIN": str(self.temp), "FILES": files, **more}
        return subprocess.run(
            [shutil.which("bash"), ROOT / "scripts" / "action-check.sh"],
            cwd=self.repo, env=env, capture_output=True, text=True, timeout=60,
        )

    def test_matching_files_pass(self):
        done = self.check("**/*.tegas")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_no_file(self):
        done = self.check("*.none")
        self.assertEqual(done.returncode, 1)
        self.assertIn("no file matches", done.stdout)

    def test_a_pattern_that_git_refuses_fails_though_another_matches(self):
        done = self.check("*.tegas\n../*.tegas")
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        self.assertIn("git cannot use the pattern", done.stdout)

    def test_a_pattern_is_not_run(self):
        self.check("$(touch ran)")
        self.assertFalse((self.repo / "ran").exists())

    def own_profile(self, note=NOTE):
        (self.temp / "tegas").unlink()
        (self.temp / "tegas").symlink_to(program().resolve())
        (self.repo / "a.tegas").write_text(note)
        folder = self.repo / "my profiles"
        folder.mkdir()
        (folder / "visit-note@1.0.json").write_text(PROFILE)

    def test_your_own_profile_passes_with_its_folder(self):
        self.own_profile()
        done = self.check("*.tegas", PROFILE_DIR="my profiles")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_your_own_profile_is_not_known_without_its_folder(self):
        self.own_profile()
        done = self.check("*.tegas", PROFILE_DIR="")
        self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
        self.assertIn("T2001", done.stdout)

    def test_a_broken_rule_of_your_own_profile_fails(self):
        self.own_profile(NOTE.replace("client: Example Harbour Hotels\n", ""))
        done = self.check("*.tegas", PROFILE_DIR="my profiles")
        self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
        self.assertIn("client", done.stdout)
        self.assertNotIn("T2001", done.stdout)

    def test_a_profile_folder_that_is_not_there(self):
        done = self.check("*.tegas", PROFILE_DIR="no such folder")
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        self.assertIn("profile-dir is not a folder: no such folder", done.stdout)

    def test_a_profile_folder_is_not_run(self):
        self.check("*.tegas", PROFILE_DIR="$(touch ran)")
        self.assertFalse((self.repo / "ran").exists())
