#!/bin/bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

# Verify every published local crate appears in CI/CD workflows.
#
# Local packages are enumerated from feature-enabled cargo metadata rather
# than a one-line workspace-members grep: the excluded-but-local providers
# (amari-z3, amari-z3-sys) must be counted, and parsing cargo metadata keeps
# the workspace member list authoritative.

echo "🔍 Verifying workspace crates are in CI/CD workflows..."
echo ""

python3 - <<'PY'
import json
import pathlib
import re
import subprocess

root = pathlib.Path.cwd()
workflow = (root / ".github/workflows/publish.yml").read_text()
match = re.search(r"TIERS=\(\n(?P<body>.*?)\n\s*\)", workflow, re.DOTALL)
if match is None:
    raise SystemExit("publish workflow TIERS array not found")
tier_lines = re.findall(r'^\s*"([^"]+)"\s*$', match.group("body"), re.MULTILINE)
if not tier_lines:
    raise SystemExit("publish workflow TIERS array is empty")
publish_crates = {
    crate for line in tier_lines for crate in line.split()
}

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--all-features"],
        cwd=root,
    )
)
local_crates = {
    package["name"]
    for package in metadata["packages"]
    if package.get("source") is None
}
for provider in ("amari-z3", "amari-z3-sys"):
    if provider not in local_crates:
        raise SystemExit(
            f"{provider}: local provider manifest is missing from "
            "feature-enabled metadata"
        )

# amari-wasm is published to npm. The root amari aggregate is excluded from
# the set comparison and checked separately below.
excluded = {"amari-wasm", "amari"}
expected = local_crates - excluded
publish_compare = publish_crates - {"amari"}
if "amari" not in publish_crates:
    raise SystemExit("root amari aggregate is missing from publish tiers")

missing_from_publish = sorted(expected - publish_compare)
extra_in_publish = sorted(publish_compare - expected)

print("📦 Local crates:")
print("\n".join(sorted(expected)))
print("")
print("🚀 Crates in publish.yml:")
print("\n".join(sorted(publish_crates)))
print("")

if missing_from_publish or extra_in_publish:
    if missing_from_publish:
        print("⚠️  Crates in the workspace but NOT in publish.yml:")
        for crate in missing_from_publish:
            print(f"   - {crate}")
        print("")
    if extra_in_publish:
        print("⚠️  Crates in publish.yml but NOT in local metadata:")
        for crate in extra_in_publish:
            print(f"   - {crate}")
        print("")
    raise SystemExit(1)

print("✅ All local crates are properly configured in publish workflow!")
PY
