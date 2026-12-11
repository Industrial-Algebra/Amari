#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0

import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = "@industrialalgebra/amari-wasm"
SCOPE = "industrialalgebra"
NPM_SCOPE = "@industrialalgebra"
REGISTRY = "https://registry.npmjs.org"


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def scope_values(command):
    tokens = shlex.split(command)
    values = []
    for index, token in enumerate(tokens):
        if token == "--scope":
            require(index + 1 < len(tokens), f"missing scope value: {command}")
            values.append(tokens[index + 1])
        elif token.startswith("--scope="):
            values.append(token.split("=", 1)[1])
    return values


def check_builds(relative, commands, expected_count):
    require(len(commands) == expected_count, f"{relative}: expected {expected_count} builds")
    for command in commands:
        values = scope_values(command)
        require(values == [SCOPE], f"{relative}: wrong scope in {command}")


source_path = ROOT / "amari-wasm/package.json"
source = json.loads(source_path.read_text())
require(source.get("name") == PACKAGE, "source package name is not the Thue package")
build_scripts = [source["scripts"][name] for name in ("build", "build:node", "build:bundler")]
check_builds("amari-wasm/package.json", build_scripts, 3)

for relative, expected_count in (
    ("build-release.sh", 3),
    (".github/workflows/ci.yml", 2),
    (".github/workflows/publish.yml", 4),
):
    lines = (ROOT / relative).read_text().splitlines()
    commands = [line.strip() for line in lines if "wasm-pack build" in line]
    check_builds(relative, commands, expected_count)

ci = (ROOT / ".github/workflows/ci.yml").read_text()
publish = (ROOT / ".github/workflows/publish.yml").read_text()
require("pkg/package.json" in ci, "CI does not explicitly check pkg/package.json")
for manifest in ("pkg/package.json", "pkg-node/package.json", "pkg-bundler/package.json"):
    require(manifest in publish, f"publish does not explicitly check {manifest}")
require("scripts/check-npm-version.sh" in publish, "publish does not call the registry check")
require("NPM_TOKEN" not in publish, "publish advertises an unimplemented token fallback")
publish_command = (
    "npm publish --ignore-scripts --access public "
    f"--registry={REGISTRY} --scope={NPM_SCOPE}"
)
require(publish_command in publish, "publish command is not pinned to npmjs and the Thue scope")

check_script = ROOT / "scripts/check-npm-version.sh"
require(check_script.is_file(), "scripts/check-npm-version.sh is missing")
check_text = check_script.read_text()
require("npm config get registry" in check_text, "default registry is not checked")
require(
    "npm config get @industrialalgebra:registry" in check_text,
    "scoped registry is not checked",
)
require(f"--registry={REGISTRY}" in check_text, "view is not pinned to npmjs")
require(f"--scope={NPM_SCOPE}" in check_text, "view is not pinned to the Thue scope")
require("--prefer-online" in check_text, "view does not bypass cached registry data")
require("--no-offline" in check_text, "view does not override offline npm configuration")
require("mktemp -d" in check_text, "view does not create a private npm cache")
require('--cache="$cache_dir"' in check_text, "view does not use its private npm cache")
require("rm -rf -- \"$cache_dir\"" in check_text, "private npm cache is not cleaned up")

doc = (ROOT / "docs/development/PUBLISHING.md").read_text()
blocks = [part.split("```", 1)[0] for part in doc.split("```bash")[1:]]
require(len(blocks) == 3, "expected evidence, publish, and tag Bash blocks")
for index, block in enumerate(blocks, 1):
    require(block.lstrip().startswith("set -euo pipefail"), f"doc Bash block {index} is not strict")
publish_block = blocks[1]
require(
    publish_block.index('test "$ACTUAL_SHA256" = "$EXPECTED_SHA256"')
    < publish_block.index("npm publish"),
    "digest check does not precede publication",
)
tag_block = blocks[2]
require("grep -Fxq 'version-exists=true'" in tag_block, "tag block lacks live presence check")
tag_target = 'test "$(git rev-parse \'v0.25.0^{commit}\')" = "$APPROVED_COMMIT"'
require(tag_target in tag_block, "tag target commit is not verified")
require(tag_block.index(tag_target) < tag_block.index("git push origin v0.25.0"), "tag target check follows push")

STUB = r'''#!/usr/bin/env bash
set -u
printf '%s\n' "$*" >> "$NPM_LOG"
if [[ "$1" == "config" && "$2" == "get" ]]; then
  case "$3" in
    registry)
      printf '%s\n' "${STUB_DEFAULT_REGISTRY-https://registry.npmjs.org/}"
      exit "${STUB_DEFAULT_STATUS:-0}"
      ;;
    @industrialalgebra:registry)
      printf '%s\n' "${STUB_SCOPED_REGISTRY-undefined}"
      exit "${STUB_SCOPED_STATUS:-0}"
      ;;
  esac
fi
if [[ "$1" == "view" ]]; then
  if [[ "${STUB_CACHE_ONLY:-0}" == "1" ]]; then
    if [[ " $* " == *" --no-offline "* && " $* " == *" --prefer-online "* ]]; then
      printf 'npm error code E503\n'
    else
      printf 'npm error code E404\n'
    fi
    exit 1
  fi
  printf '%s' "${STUB_VIEW_OUTPUT-}"
  exit "${STUB_VIEW_STATUS:-0}"
fi
exit 97
'''


def run_registry_case(name, overrides, expected_status, expected_output=None, expect_view=True):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        bin_dir = root / "bin"
        bin_dir.mkdir()
        stub = bin_dir / "npm"
        stub.write_text(STUB)
        stub.chmod(0o755)
        log = root / "npm.log"
        output = root / "github-output"
        env = os.environ.copy()
        env.update(
            PATH=f"{bin_dir}:{env['PATH']}",
            NPM_LOG=str(log),
            GITHUB_OUTPUT=str(output),
            STUB_VIEW_OUTPUT="0.24.1\n",
            STUB_VIEW_STATUS="0",
            npm_config_cache=str(root / "seeded-user-cache"),
        )
        env.update(overrides)
        result = subprocess.run(
            [str(check_script), PACKAGE, "0.24.1"],
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )
        require(result.returncode == expected_status, f"{name}: status {result.returncode}")
        contents = output.read_text() if output.exists() else ""
        if expected_output is None:
            require("version-exists=" not in contents, f"{name}: wrote {contents!r}")
        else:
            require(expected_output in contents, f"{name}: missing {expected_output}")
        calls = log.read_text() if log.exists() else ""
        require(("view " in calls) == expect_view, f"{name}: unexpected view calls: {calls}")
        if expect_view:
            require(f"--registry={REGISTRY}" in calls, f"{name}: view lacks registry")
            require(f"--scope={NPM_SCOPE}" in calls, f"{name}: view lacks scope")
            require("--prefer-online" in calls, f"{name}: view can use cached data")
            require("--no-offline" in calls, f"{name}: view permits offline mode")
            require("--cache=" in calls, f"{name}: view lacks a private cache")
            view_command = next(line for line in calls.splitlines() if line.startswith("view "))
            cache_arg = next(arg for arg in shlex.split(view_command) if arg.startswith("--cache="))
            cache_path = Path(cache_arg.split("=", 1)[1])
            require(not cache_path.exists(), f"{name}: private cache was not removed")


run_registry_case("existing", {}, 0, "version-exists=true")
run_registry_case(
    "absent",
    {"STUB_VIEW_STATUS": "1", "STUB_VIEW_OUTPUT": "npm error code E404\n"},
    0,
    "version-exists=false",
)
run_registry_case(
    "explicit npmjs scope",
    {"STUB_SCOPED_REGISTRY": "https://registry.npmjs.org/", "STUB_VIEW_STATUS": "1", "STUB_VIEW_OUTPUT": "npm error code E404\n"},
    0,
    "version-exists=false",
)
run_registry_case(
    "server failure",
    {"STUB_VIEW_STATUS": "1", "STUB_VIEW_OUTPUT": "npm error code E503\n"},
    1,
)
run_registry_case("wrong version", {"STUB_VIEW_OUTPUT": "0.24.0\n"}, 1)
run_registry_case(
    "cache-only offline",
    {"STUB_CACHE_ONLY": "1", "npm_config_offline": "true"},
    1,
)
run_registry_case(
    "offline config overridden for live lookup",
    {"npm_config_offline": "true", "STUB_VIEW_STATUS": "1", "STUB_VIEW_OUTPUT": "npm error code E404\n"},
    0,
    "version-exists=false",
)
run_registry_case(
    "scoped mirror",
    {"STUB_SCOPED_REGISTRY": "https://mirror.invalid/"},
    1,
    expect_view=False,
)
run_registry_case(
    "default mirror",
    {"STUB_DEFAULT_REGISTRY": "https://mirror.invalid/"},
    1,
    expect_view=False,
)
run_registry_case("config failure", {"STUB_SCOPED_STATUS": "1"}, 1, expect_view=False)
run_registry_case(
    "alternate scope",
    {
        "npm_config_scope": "@other",
        "npm_config_@other:registry": "https://mirror.invalid/",
    },
    0,
    "version-exists=true",
)

print("Thue npm package and registry controls passed")
