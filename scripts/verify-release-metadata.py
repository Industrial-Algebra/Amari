#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Verify release metadata consistency for the tagged version.

Checks, against feature-enabled cargo metadata:

- every package listed in ``workspace_members`` has the expected release
  version;
- independent local packages (the excluded-but-local providers amari-z3 and
  amari-z3-sys) keep their own versions, which are derived from metadata
  rather than hardcoded;
- every internal local-path dependency edge uses ``*``, an exact ``=version``
  pin, or a caret ``^version`` requirement matching the target package's
  workspace/independent version;
- external registry/Git edges are ignored (they are not internal edges), and
  internal edges are identified by resolved local path identity, so a
  same-named external package cannot be accepted by accident.

``--self-test`` exercises the rejection path in memory: a wrong provider pin
must be rejected without mutating any real manifest.
"""

import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
PROVIDERS = ("amari-z3", "amari-z3-sys")


def load_metadata():
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--all-features"],
            cwd=ROOT,
        )
    )


def verify(metadata, expected):
    errors = []
    packages = metadata["packages"]
    workspace_members = set(metadata["workspace_members"])

    local_packages = {}
    local_dirs = {}
    for package in packages:
        if package.get("source") is not None:
            continue
        local_packages[package["name"]] = package
        local_dirs[pathlib.Path(package["manifest_path"]).resolve().parent] = package[
            "name"
        ]

    for provider in PROVIDERS:
        package = local_packages.get(provider)
        if package is None or not package.get("manifest_path"):
            errors.append(
                f"{provider}: local provider manifest is missing from "
                "feature-enabled metadata"
            )

    workspace = [p for p in packages if p["id"] in workspace_members]
    independent = [
        p
        for p in packages
        if p.get("source") is None and p["id"] not in workspace_members
    ]

    for package in workspace:
        if package["version"] != expected:
            errors.append(
                f"{package['name']}: version {package['version']} != {expected}"
            )

    allowed_by_name = {
        package["name"]: {"*", f"={package['version']}", f"^{package['version']}"}
        for package in workspace + independent
    }

    for package in packages:
        if package.get("source") is not None:
            continue
        for dependency in package.get("dependencies", []):
            path = dependency.get("path")
            if not path:
                # External registry/Git edge: not an internal dependency.
                continue
            target = local_dirs.get(pathlib.Path(path).resolve())
            if target is None:
                continue
            allowed = allowed_by_name.get(target)
            if allowed is None:
                continue
            requirement = dependency["req"]
            if requirement not in allowed:
                errors.append(
                    f"{package['name']}: internal dependency {target} has "
                    f"requirement {requirement!r} "
                    f"(allowed for {target}: {sorted(allowed)})"
                )

    return errors, len(workspace), len(independent)


def fake_metadata(provider_pin):
    return {
        "workspace_members": ["amari-rewrite 0.25.0"],
        "packages": [
            {
                "id": "amari-rewrite 0.25.0",
                "name": "amari-rewrite",
                "version": "0.25.0",
                "source": None,
                "manifest_path": "/repo/amari-rewrite/Cargo.toml",
                "dependencies": [
                    {
                        "name": "amari-z3",
                        "req": provider_pin,
                        "kind": None,
                        "path": "/repo/vendor/z3",
                    },
                    {
                        "name": "amari-z3-sys",
                        "req": "=0.11.0",
                        "kind": None,
                        "path": "/repo/vendor/z3-sys",
                    },
                    {
                        "name": "katakuri",
                        "req": "*",
                        "kind": None,
                        "source": "git+https://example.invalid/Katakuri.git?rev=deadbeef",
                    },
                ],
            },
            {
                "id": "amari-z3 0.20.2",
                "name": "amari-z3",
                "version": "0.20.2",
                "source": None,
                "manifest_path": "/repo/vendor/z3/Cargo.toml",
                "dependencies": [
                    {
                        "name": "amari-z3-sys",
                        "req": "=0.11.0",
                        "kind": None,
                        "path": "/repo/vendor/z3-sys",
                    }
                ],
            },
            {
                "id": "amari-z3-sys 0.11.0",
                "name": "amari-z3-sys",
                "version": "0.11.0",
                "source": None,
                "manifest_path": "/repo/vendor/z3-sys/Cargo.toml",
                "dependencies": [],
            },
        ],
    }


def self_test():
    errors, _, _ = verify(fake_metadata("=0.20.2"), "0.25.0")
    if errors:
        raise AssertionError(
            "self-test: correct provider pin was rejected:\n- " + "\n- ".join(errors)
        )
    errors, _, _ = verify(fake_metadata("=0.19.0"), "0.25.0")
    if not errors:
        raise AssertionError(
            "self-test: incorrect provider pin was accepted"
        )
    print("release metadata self-test passed (correct pin accepted, wrong pin rejected)")


def main():
    arguments = sys.argv[1:]
    if arguments == ["--self-test"]:
        self_test()
        return 0
    if len(arguments) != 1:
        raise SystemExit("usage: verify-release-metadata.py <expected-version> | --self-test")

    expected = arguments[0]
    errors, workspace_count, independent_count = verify(load_metadata(), expected)
    if errors:
        raise AssertionError("release metadata mismatch:\n- " + "\n- ".join(errors))

    print(
        f"release metadata is consistent at {expected} "
        f"({workspace_count} workspace packages, "
        f"{independent_count} independent local packages)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
