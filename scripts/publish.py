"""Run under the publish job's lock, after fetching the complete tag history."""

import json
import os
import re
import subprocess
import tomllib
from pathlib import Path


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def revision(image):
    result = subprocess.run(
        ["docker", "buildx", "imagetools", "inspect", image, "--format", "{{json .Image}}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        if f"{image}: not found" in result.stderr or "manifest unknown" in result.stderr.lower():
            return None
        raise RuntimeError(result.stderr)
    return json.loads(result.stdout)["config"]["Labels"]["org.opencontainers.image.revision"]


def alias(source, target, sha, *, fixed=False, forward_only=False):
    current = revision(target)
    if current == sha:
        return
    # CI can finish out of order, including on retries of old commits.
    if forward_only and current and run("git", "merge-base", current, sha) != current:
        return
    if fixed and current:
        raise ValueError(f"Refusing to replace {target} at {current}")
    subprocess.run(
        ["docker", "buildx", "imagetools", "create", "--prefer-index=false", "--tag", target, source],
        check=True,
    )


def version(value):
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", value):
        raise ValueError(f"Expected X.Y.Z, got {value!r}")
    return tuple(map(int, value.split(".")))


def next_version(previous, requested):
    if requested:
        candidate = version(requested)
        if previous and candidate <= version(previous):
            raise ValueError("Stable versions must increase")
        return requested
    if not previous:
        return tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    major, minor, patch = version(previous)
    return f"{major}.{minor}.{patch + 1}"


def reconcile(image, number, sha):
    source = f"{image}:pre-{sha}"
    if revision(source) != sha:
        raise ValueError(f"Missing tested build {source}")
    alias(source, f"{image}:{number}", sha, fixed=True)
    alias(source, f"{image}:latest", sha)
    tag = f"v{number}"
    if subprocess.run(["gh", "release", "view", tag, "--json", "tagName"], check=False).returncode:
        subprocess.run(
            [
                "gh",
                "release",
                "create",
                tag,
                "--verify-tag",
                "--generate-notes",
                "--title",
                tag,
                "--notes",
                f"Docker image: `{image}:{number}`",
            ],
            check=True,
        )


def publish(image, sha, promote, requested):
    source = f"{image}:pre-{sha}"
    if not promote:
        existing = revision(source)
        if existing is None:
            subprocess.run(["docker", "tag", "obsidian-mcp:local", source], check=True)
            subprocess.run(["docker", "push", source], check=True)
        elif existing != sha:
            raise ValueError(f"Unexpected revision for {source}")
        alias(source, f"{image}:pre", sha, forward_only=True)

    tags = run("git", "tag", "--list", "v*").splitlines()
    previous = max(
        (t[1:] for t in tags if re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", t)), key=version, default=None
    )
    if previous:
        released = run("git", "rev-list", "-1", f"v{previous}")
        reconcile(image, previous, released)
        if promote and released == sha:
            if requested and requested != previous:
                raise ValueError(f"Already released as {previous}")
            return
        if promote and run("git", "merge-base", released, sha) != released:
            raise ValueError("Cannot promote an older commit")

    if promote:
        if revision(f"{image}:pre") != sha or revision(source) != sha:
            raise ValueError("Wait for this main commit to publish to pre before promoting")
        number = next_version(previous, requested)
        # The tag records intent before any stable writes, so the next push can finish them.
        run(
            "gh",
            "api",
            "repos/{owner}/{repo}/git/refs",
            "-f",
            f"ref=refs/tags/v{number}",
            "-f",
            f"sha={sha}",
        )
        reconcile(image, number, sha)


if __name__ == "__main__":
    publish(
        os.environ["IMAGE"].lower(),
        os.environ["GITHUB_SHA"],
        os.environ["GITHUB_EVENT_NAME"] == "workflow_dispatch",
        os.environ["VERSION"],
    )
