"""Exercise channel updates against an in-memory registry and release history."""

import subprocess
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import publish


class Registry(unittest.TestCase):
    def test_only_missing_tags_allow_creation(self):
        with patch.object(subprocess, "run") as command:
            command.return_value = subprocess.CompletedProcess(
                [], 1, stderr="ERROR: repo:pre: not found"
            )
            self.assertIsNone(publish.revision("repo:pre"))
            command.return_value = subprocess.CompletedProcess([], 1, stderr="401 Unauthorized")
            with self.assertRaises(RuntimeError):
                publish.revision("repo:pre")


class Releases(unittest.TestCase):
    def setUp(self):
        self.images = {}
        self.tags = {}
        self.releases = set()
        self.enterContext(patch.object(publish, "revision", self.images.get))
        self.enterContext(patch.object(publish, "run", self.query))
        self.enterContext(patch.object(subprocess, "run", self.command))

    def query(self, *args):
        match args:
            case "git", "tag", *_:
                return "\n".join(self.tags)
            case "git", "rev-list", "-1", tag:
                return self.tags[tag]
            case "git", "merge-base", a, b:
                return min(a, b)
            case "gh", "api", _, "-f", ref, "-f", sha:
                tag = ref.removeprefix("ref=refs/tags/")
                self.assertNotIn(tag, self.tags)
                self.tags[tag] = sha.removeprefix("sha=")
            case _:
                self.fail(args)

    def command(self, args, **kwargs):
        match args:
            case ["docker", "tag", _, _]:
                pass
            case ["docker", "push", image]:
                self.assertNotIn(image, self.images)
                self.images[image] = image.split("pre-")[1]
            case ["docker", "buildx", "imagetools", "create", _, "--tag", target, source]:
                self.images[target] = self.images[source]
            case ["gh", "release", "view", tag, *_]:
                return subprocess.CompletedProcess(args, int(tag not in self.releases))
            case ["gh", "release", "create", tag, *_]:
                self.assertNotIn(tag, self.releases)
                self.releases.add(tag)
            case _:
                self.fail(args)

    def push(self, sha):
        publish.publish("repo", sha, False, "")

    def stable(self, sha, number=""):
        publish.publish("repo", sha, True, number)

    def test_out_of_order_push_and_retry(self):
        self.push("b")
        self.push("a")
        self.push("b")
        self.assertEqual(self.images, {"repo:pre-a": "a", "repo:pre-b": "b", "repo:pre": "b"})
        self.assertFalse(self.tags)

    def test_promote_once_and_increment(self):
        self.push("a")
        self.stable("a", "1.2.9")
        self.stable("a")
        self.push("b")
        self.assertEqual(self.images["repo:latest"], "a")
        self.stable("b")
        self.assertEqual(self.images["repo:latest"], "b")
        self.assertEqual(self.images["repo:1.2.9"], "a")
        self.assertEqual(self.releases, {"v1.2.9", "v1.2.10"})

    def test_resume_after_tag_creation(self):
        self.push("a")
        self.tags["v1.0.0"] = "a"
        self.push("b")
        self.assertEqual(self.images["repo:1.0.0"], "a")
        self.assertEqual(self.images["repo:latest"], "a")
        self.assertEqual(self.releases, {"v1.0.0"})

    def test_reject_stale_missing_or_invalid_release(self):
        self.push("a")
        self.stable("a", "2.0.0")
        with self.assertRaises(ValueError):
            self.stable("b")
        self.push("b")
        self.push("c")
        with self.assertRaises(ValueError):
            self.stable("b")
        for number in ["1.9.9", "2.0.0", "2.1", "v2.1.0", "2.01.0", "2.1.0-pre"]:
            with self.assertRaises(ValueError):
                self.stable("c", number)
        self.assertEqual(self.tags, {"v2.0.0": "a"})

    def test_never_overwrite_version(self):
        self.push("a")
        self.tags["v1.0.0"] = "a"
        self.images["repo:1.0.0"] = "other"
        with self.assertRaises(ValueError):
            self.push("b")


if __name__ == "__main__":
    unittest.main()
