"""Run under the publish job's lock, after fetching the complete tag history."""

import json
import os
import re
import subprocess
import tomllib
from pathlib import Path


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def build(image):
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
    labels = json.loads(result.stdout)["config"]["Labels"]
    return labels["org.opencontainers.image.revision"], labels["org.opencontainers.image.version"]


def alias(source, target, expected, *, forward_only=False):
    current = build(target)
    if current == expected:
        return
    # CI can finish out of order, including on retries of old commits.
    if forward_only and current and run("git", "merge-base", current[0], expected[0]) != current[0]:
        return
    subprocess.run(
        ["docker", "buildx", "imagetools", "create", "--prefer-index=false", "--tag", target, source],
        check=True,
    )
    if build(target) != expected:
        raise ValueError(f"Registry did not return the expected build for {target}")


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


def publish_pre(image, sha):
    source = f"{image}:pre-{sha}"
    expected = (sha, f"pre-{sha}")
    existing = build(source)
    if existing is None:
        subprocess.run(["docker", "tag", "obsidian-mcp:local", source], check=True)
        subprocess.run(["docker", "push", source], check=True)
    elif existing != expected:
        raise ValueError(f"Unexpected build for {source}")
    alias(source, f"{image}:pre", expected, forward_only=True)


def update_prerelease(image, sha):
    if build(f"{image}:pre") != (sha, f"pre-{sha}"):
        return
    state = run(
        "gh",
        "api",
        "repos/{owner}/{repo}/releases",
        "--paginate",
        "--jq",
        '.[] | select(.tag_name == "pre") | if .prerelease and (.draft | not) then "published" else "reserved" end',
    )
    if state == "reserved":
        raise ValueError("The pre release is a draft or stable release")
    if run("git", "tag", "--list", "pre"):
        current = run("git", "rev-list", "-1", "refs/tags/pre")
        if current != sha:
            if run("git", "merge-base", current, sha) != current:
                raise ValueError("Refusing to move the pre tag backwards")
            run(
                "gh",
                "api",
                "--method",
                "PATCH",
                "repos/{owner}/{repo}/git/refs/tags/pre",
                "-f",
                f"sha={sha}",
                "-F",
                "force=true",
            )
    notes = (
        "Tracks the latest passing build of `main`. This channel updates on every successful push.\n\n"
        f"```sh\ndocker pull {image}:pre\n```\n\n"
        f"Pin this build with `{image}:pre-{sha}`.\n\n"
        "[Latest stable release](https://github.com/0libote/obsidian-mcp/releases/latest)"
    )
    run(
        "gh",
        "release",
        "edit" if state else "create",
        "pre",
        "--target",
        sha,
        "--prerelease",
        "--title",
        f"Pre-release · {sha[:7]}",
        "--notes",
        notes,
    )


def tested_image(image, sha):
    source = f"{image}:pre-{sha}"
    if build(source) != (sha, f"pre-{sha}"):
        raise ValueError(f"Missing tested build {source}. Wait for the main push to finish.")
    return source


def reconcile(image, number, sha, *, latest):
    target = f"{image}:{number}"
    expected = (sha, number)
    existing = build(target)
    if existing is None:
        source = tested_image(image, sha)
        # Inherit the tested filesystem and change only the stable version label.
        subprocess.run(
            ["docker", "buildx", "build", "--provenance=false", "--push", "--tag", target, "-"],
            input=f"FROM {source}\nLABEL org.opencontainers.image.version={number}\n",
            text=True,
            check=True,
        )
        if build(target) != expected:
            raise ValueError(f"Unexpected build for {target}")
    elif existing != expected:
        raise ValueError(f"Refusing to replace {target} at {existing}")
    if latest:
        alias(target, f"{image}:latest", expected)


def stable_releases():
    tags = run(
        "gh",
        "api",
        "repos/{owner}/{repo}/releases",
        "--paginate",
        "--jq",
        ".[] | select(.draft == false and .prerelease == false) | .tag_name",
    )
    releases = {}
    for tag in tags.splitlines():
        if re.fullmatch(r"v?[0-9]+\.[0-9]+\.[0-9]+", tag):
            number = tag.removeprefix("v")
            if number in releases:
                raise ValueError(f"Duplicate stable version {number}")
            releases[number] = tag
    return releases


def publish(image, sha, event, requested):
    if event == "push":
        publish_pre(image, sha)
        update_prerelease(image, sha)

    releases = stable_releases()
    previous = max(releases, key=version, default=None)
    if event == "release":
        number = requested.removeprefix("v")
        version(number)
        if releases.get(number) != requested or run("git", "rev-list", "-1", requested) != sha:
            raise ValueError("Release must match its published tag and commit")
        reconcile(image, number, sha, latest=number == previous)
        return

    if previous:
        released = run("git", "rev-list", "-1", releases[previous])
        reconcile(image, previous, released, latest=True)
        if event == "workflow_dispatch":
            if released == sha and (not requested or requested == previous):
                return
            if run("git", "merge-base", released, sha) != released:
                raise ValueError("Cannot promote an older commit")

    if event == "workflow_dispatch":
        tested_image(image, sha)
        if build(f"{image}:pre") != (sha, f"pre-{sha}"):
            raise ValueError("Wait for this main commit to publish to pre before promoting")
        number = next_version(previous, requested)
        tag = f"v{number}"
        if run("git", "tag", "--list", tag) and run("git", "rev-list", "-1", tag) != sha:
            raise ValueError(f"{tag} already points at another commit")
        run(
            "gh",
            "release",
            "create",
            tag,
            "--target",
            sha,
            "--generate-notes",
            "--title",
            tag,
            "--notes",
            f"Docker image: `{image}:{number}`",
        )
        reconcile(image, number, sha, latest=True)


if __name__ == "__main__":
    publish(
        os.environ["IMAGE"].lower(),
        os.environ["GITHUB_SHA"],
        os.environ["GITHUB_EVENT_NAME"],
        os.environ["VERSION"],
    )
