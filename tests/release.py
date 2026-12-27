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
            self.assertIsNone(publish.build("repo:pre"))
            command.return_value = subprocess.CompletedProcess([], 1, stderr="401 Unauthorized")
            with self.assertRaises(RuntimeError):
                publish.build("repo:pre")


class Releases(unittest.TestCase):
    def setUp(self):
        self.images = {}
        self.labels = {}
        self.tags = {}
        self.pre = None
        self.releases = set()
        self.enterContext(patch.object(publish, "build", self.lookup))
        self.enterContext(patch.object(publish, "run", self.query))
        self.enterContext(patch.object(subprocess, "run", self.command))

    def lookup(self, image):
        if image in self.images:
            return self.images[image], self.labels[image]
        return None

    def query(self, *args):
        match args:
            case "git", "tag", "--list", tag:
                return tag if tag in self.tags else ""
            case "git", "rev-list", "-1", tag:
                return self.tags[tag.removeprefix("refs/tags/")]
            case "git", "merge-base", a, b:
                return min(a, b)
            case "gh", "api", "repos/{owner}/{repo}/releases", "--paginate", "--jq", query:
                if '.tag_name == "pre"' in query:
                    return "published" if self.pre else ""
                return "\n".join(self.releases)
            case (
                "gh",
                "api",
                "--method",
                "PATCH",
                "repos/{owner}/{repo}/git/refs/tags/pre",
                "-f",
                sha,
                *_,
            ):
                self.tags["pre"] = sha.removeprefix("sha=")
            case "gh", "release", action, "pre", "--target", sha, *flags:
                self.assertEqual(action, "edit" if self.pre else "create")
                self.assertIn("--prerelease", flags)
                self.assertIn(f"repo:pre-{sha}", flags[-1])
                self.assertEqual(self.tags.setdefault("pre", sha), sha)
                self.pre = sha
            case "gh", "release", "create", tag, "--target", sha, *_:
                self.assertNotIn(tag, self.releases)
                self.releases.add(tag)
                self.tags[tag] = sha
            case _:
                self.fail(args)

    def command(self, args, **kwargs):
        match args:
            case ["docker", "tag", _, _]:
                pass
            case ["docker", "push", image]:
                self.assertNotIn(image, self.images)
                self.images[image] = image.split("pre-")[1]
                self.labels[image] = image.split(":")[1]
            case ["docker", "buildx", "build", _, "--push", "--tag", target, "-"]:
                base, label = kwargs["input"].splitlines()
                self.images[target] = self.images[base.removeprefix("FROM ")]
                self.labels[target] = label.removeprefix("LABEL org.opencontainers.image.version=")
            case ["docker", "buildx", "imagetools", "create", _, "--tag", target, source]:
                self.images[target] = self.images[source]
                self.labels[target] = self.labels[source]
            case _:
                self.fail(args)

    def push(self, sha):
        publish.publish("repo", sha, "push", "")

    def stable(self, sha, number=""):
        publish.publish("repo", sha, "workflow_dispatch", number)

    def test_out_of_order_push_and_retry(self):
        self.push("b")
        self.push("a")
        self.push("b")
        self.assertEqual(self.images, {"repo:pre-a": "a", "repo:pre-b": "b", "repo:pre": "b"})
        self.assertEqual(self.tags, {"pre": "b"})
        self.assertEqual(self.pre, "b")

    def test_update_and_repair_rolling_prerelease(self):
        self.push("a")
        self.stable("a", "0.1.0")
        self.push("b")
        self.assertEqual(self.pre, "b")
        self.pre = None
        self.push("b")
        self.assertEqual(self.pre, "b")
        self.assertEqual(self.tags, {"pre": "b", "v0.1.0": "a"})
        self.assertEqual(self.lookup("repo:latest"), ("a", "0.1.0"))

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

    def test_published_release_uses_tag_and_preserves_newer_latest(self):
        self.push("a")
        self.push("b")
        self.tags.update({"1.0.0": "a", "v1.1.0": "b"})
        self.releases.update(["1.0.0", "v1.1.0"])
        for tag in ["v1.1.0", "1.0.0", "v1.1.0"]:
            publish.publish("repo", self.tags[tag], "release", tag)
        self.assertEqual(self.lookup("repo:latest"), ("b", "1.1.0"))
        self.assertEqual(self.lookup("repo:1.0.0"), ("a", "1.0.0"))
        self.assertEqual(self.lookup("repo:pre"), ("b", "pre-b"))

    def test_unpublished_tag_cannot_promote(self):
        self.tags["v1.0.0"] = "a"
        self.push("a")
        with self.assertRaises(ValueError):
            publish.publish("repo", "a", "release", "v1.0.0")
        self.assertNotIn("repo:latest", self.images)

    def test_resume_after_release_creation(self):
        self.push("a")
        self.tags["v1.0.0"] = "a"
        self.releases.add("v1.0.0")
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
        self.assertEqual(self.tags, {"pre": "c", "v2.0.0": "a"})

    def test_never_overwrite_version(self):
        self.push("a")
        self.tags["v1.0.0"] = "a"
        self.releases.add("v1.0.0")
        self.images["repo:1.0.0"] = "other"
        self.labels["repo:1.0.0"] = "1.0.0"
        with self.assertRaises(ValueError):
            self.push("b")


if __name__ == "__main__":
    unittest.main()
