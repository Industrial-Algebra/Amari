#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Verify crates.io packages publish in dependency-safe tiers."""

import json
import os
import pathlib
import re
import subprocess
import sys

import crates_index

ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github/workflows/publish.yml"
DIRECTORY_HELPER = ROOT / "scripts/publish-crate-dir.sh"
PROVIDERS = ("amari-z3-sys", "amari-z3")


def load_tiers():
    workflow = WORKFLOW.read_text()
    match = re.search(r"TIERS=\(\n(?P<body>.*?)\n\s*\)", workflow, re.DOTALL)
    if match is None:
        raise AssertionError("publish workflow TIERS array not found")
    tier_lines = re.findall(r'^\s*"([^"]+)"\s*$', match.group("body"), re.MULTILINE)
    if not tier_lines:
        raise AssertionError("publish workflow TIERS array is empty")
    return [line.split() for line in tier_lines]


def cargo_packages(manifest=None):
    command = ["cargo", "metadata", "--no-deps", "--format-version", "1"]
    if manifest is not None:
        command.extend(["--manifest-path", manifest])
    metadata = json.loads(subprocess.check_output(command, cwd=ROOT, text=True))
    return metadata["packages"]


def load_packages():
    packages = {}
    for package in cargo_packages():
        packages[package["name"]] = package
    for provider in PROVIDERS:
        manifest = f"vendor/{provider.removeprefix('amari-')}/Cargo.toml"
        for package in cargo_packages(manifest):
            if package["name"] in packages:
                raise AssertionError(f"duplicate package in metadata: {package['name']}")
            packages[package["name"]] = package
    return packages


def directory_for(name):
    return subprocess.check_output([str(DIRECTORY_HELPER), name], cwd=ROOT, text=True).strip()


def verify_schedule():
    tiers = load_tiers()
    published = [crate for tier in tiers for crate in tier]
    if len(published) != len(set(published)):
        raise AssertionError("publish workflow contains duplicate crates across tiers")

    packages = load_packages()
    tier_of = {}
    for index, tier in enumerate(tiers):
        for name in tier:
            tier_of[name] = index
    positions = {name: index for index, name in enumerate(published)}
    errors = []

    expected = set(packages) - {"amari-wasm"}
    scheduled = set(published)
    for name in sorted(expected - scheduled):
        errors.append(f"{name}: missing from publish schedule")
    for name in sorted(scheduled - expected):
        errors.append(f"{name}: unexpected package in publish schedule")

    for name in published:
        if name not in packages:
            continue
        actual_directory = pathlib.Path(packages[name]["manifest_path"]).parent.resolve()
        expected_directory = (ROOT / directory_for(name)).resolve()
        if actual_directory != expected_directory:
            errors.append(
                f"{name}: directory {actual_directory} != workflow {expected_directory}"
            )
        for dependency in packages[name]["dependencies"]:
            # Dev-dependencies do not constrain downstream publish order.
            if dependency.get("kind") == "dev":
                continue
            dependency_name = dependency["name"]
            if dependency_name not in tier_of or dependency_name == name:
                continue
            if tier_of[dependency_name] >= tier_of[name]:
                errors.append(
                    f"{name} (tier {tier_of[name]}): dependency {dependency_name} "
                    f"must be in a strictly earlier tier (found tier "
                    f"{tier_of[dependency_name]})"
                )

    if positions.get("amari-discovery", -1) >= positions.get("amari", -1):
        errors.append("amari-discovery must be published before amari")
    if positions.get("amari") != len(published) - 1:
        errors.append("amari must be the final scheduled crate")

    if errors:
        raise AssertionError("invalid publish tiers:\n- " + "\n- ".join(errors))
    return {
        "tiers": tiers,
        "published": published,
        "packages": packages,
        "scheduled_packages": {name: packages[name] for name in published},
    }


def registry_preflight(packages, opener=None):
    counts = {"published": 0, "missing": 0}
    for name in sorted(packages):
        version = packages[name]["version"]
        state = crates_index.classify(name, version, opener=opener)
        if state == "published" and name in PROVIDERS and os.environ.get(
            "PROVIDER_RECOVERY_APPROVED"
        ) != "true":
            raise AssertionError(
                f"{name}@{version} already exists; operator confirmation against "
                "approved prior publication evidence is required before a recovery "
                "skip (set PROVIDER_RECOVERY_APPROVED=true only after approval)"
            )
        counts[state] += 1
    print(
        "registry preflight passed "
        f"({len(packages)} crates, {counts['published']} published, "
        f"{counts['missing']} missing)"
    )
    return counts


def main(argv=None, opener=None):
    argv = sys.argv[1:] if argv is None else argv
    if argv not in ([], ["--registry-preflight"]):
        raise SystemExit("usage: verify-publish-order.py [--registry-preflight]")
    summary = verify_schedule()
    print(
        f"publish tiers are dependency-safe ({len(summary['tiers'])} tiers, "
        f"{len(summary['published'])} crates)"
    )
    if argv == ["--registry-preflight"]:
        registry_preflight(summary["scheduled_packages"], opener=opener)
    return summary


if __name__ == "__main__":
    main()
