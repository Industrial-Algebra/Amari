#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Verify crates.io packages publish in dependency-safe tiers.

The publish workflow groups crates into TIERS: crates within one tier must
not depend on any published crate in the same tier, and every published
internal dependency must live in a strictly earlier tier. Tier boundaries are
the only points where the workflow waits for crates.io indexing.

The package map is built from feature-enabled cargo metadata so that the
excluded-but-local providers (amari-z3, amari-z3-sys under vendor/) resolve
locally instead of being mistaken for registry packages. Internal edges are
identified by their resolved local manifest path, not by package name alone,
so a same-named registry or Git package can never be treated as internal.
"""

import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
workflow = (ROOT / ".github/workflows/publish.yml").read_text()
match = re.search(r"TIERS=\(\n(?P<body>.*?)\n\s*\)", workflow, re.DOTALL)
if match is None:
    raise AssertionError("publish workflow TIERS array not found")

tier_lines = re.findall(r'^\s*"([^"]+)"\s*$', match.group("body"), re.MULTILINE)
if not tier_lines:
    raise AssertionError("publish workflow TIERS array is empty")

tiers = [line.split() for line in tier_lines]
published = [crate for tier in tiers for crate in tier]
if len(published) != len(set(published)):
    raise AssertionError("publish workflow contains duplicate crates across tiers")

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--all-features"], cwd=ROOT
    )
)

# Local packages are the only ones with no registry/Git source. The two
# vendored providers are local packages even though they are excluded from
# the workspace, so they must be in this map for every workflow crate to
# resolve locally.
local_packages = {}
local_dirs = {}
for package in metadata["packages"]:
    if package.get("source") is not None:
        continue
    local_packages[package["name"]] = package
    local_dirs[pathlib.Path(package["manifest_path"]).resolve().parent] = package["name"]

provider_errors = []
for provider in ("amari-z3", "amari-z3-sys"):
    package = local_packages.get(provider)
    if package is None or not package.get("manifest_path"):
        provider_errors.append(
            f"{provider}: local provider manifest is missing from "
            "feature-enabled metadata"
        )


def internal_dependency_name(dependency):
    """Return the local package name a dependency edge resolves to, if any."""
    path = dependency.get("path")
    if not path:
        return None
    return local_dirs.get(pathlib.Path(path).resolve())


tier_of = {}
for index, tier in enumerate(tiers):
    for name in tier:
        tier_of[name] = index
positions = {name: index for index, name in enumerate(published)}
errors = list(provider_errors)

for name in published:
    if name not in local_packages:
        errors.append(f"{name}: does not resolve to a local package")
        continue
    for dependency in local_packages[name].get("dependencies", []):
        # Dev-dependencies do not constrain publish order: path-only
        # dev-deps are stripped at package time, and versioned dev-deps
        # never affect downstream resolution of the published crate.
        # Build dependencies stay (they compile the published crate).
        if dependency.get("kind") == "dev":
            continue
        dependency_name = internal_dependency_name(dependency)
        if dependency_name is None:
            continue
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

if errors:
    raise AssertionError("invalid publish tiers:\n- " + "\n- ".join(errors))

print(
    f"publish tiers are dependency-safe ({len(tiers)} tiers, "
    f"{len(published)} crates, {len(local_packages)} local packages)"
)
