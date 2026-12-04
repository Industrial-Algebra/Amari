#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Verify the rewrite 0.25 release gates.

Default mode (``python3 scripts/verify-rewrite-release.py``) is read-only and
runs in ordinary CI:

- feature-enabled cargo metadata pins the rewrite manifest contract (SMT
  wiring, default-exclusion, exact provider pins, Katakuri revision,
  Borsalino version requirement);
- the CI command inventory is parsed per job so every required rewrite
  feature row appears exactly once in its intended job and no SMT/all-features
  command leaks into another job;
- publish tiers are checked for the provider/rewrite/discovery ordering.

``--self-test`` validates the real workflow and then proves three mutated
in-memory workflows are rejected (omitted no-default-SMT row, SMT command
injected into ``rewrite-features``, aggregate Z3 command injected into a
third job). It also exercises the index-state parser and the publish-plan
model.

``--publish-preflight`` additionally fails on the two known external
publication blockers and on any scheduled crate/version that is yanked in the
sparse index. It resolves every scheduled crate's mapped manifest version and
queries its index state *before* any registry write.

``--index-state VERSION --crate NAME`` consumes a complete sparse-index response on stdin
and prints exactly ``active``, ``yanked``, or ``missing``.
"""

from __future__ import annotations

import argparse
import contextlib
import copy
import hashlib
import io
import json
import os
import pathlib
import re
import shlex
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request

try:
    import yaml
except ImportError:  # --index-state remains stdlib-only
    yaml = None


def parse_yaml(text):
    class UniqueKeyLoader(yaml.SafeLoader):
        pass

    def unique_mapping(loader, node, deep=False):
        mapping = {}
        for key_node, value_node in node.value:
            key = loader.construct_object(key_node, deep=deep)
            if key in mapping:
                raise ValueError(f"duplicate YAML key {key!r}")
            mapping[key] = loader.construct_object(value_node, deep=deep)
        return mapping

    UniqueKeyLoader.add_constructor(
        yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, unique_mapping
    )
    return yaml.load(text, Loader=UniqueKeyLoader)

ROOT = pathlib.Path(__file__).resolve().parents[1]
CI = ROOT / ".github/workflows/ci.yml"
PUBLISH = ROOT / ".github/workflows/publish.yml"

KATAKURI_REV = "b24c31a11ce4863513262ed5f6bd7cdc28261071"
PROVIDERS = ("amari-z3", "amari-z3-sys")
BACKEND_DEPENDENCIES = {
    "amari-z3",
    "amari-z3-sys",
    "katakuri",
    "borsalino-tensor",
    "amari-network",
    "amari-holographic",
}

# Workflow crate name -> manifest directory relative to the repository root.
WORKFLOW_DIRS = {
    "amari": ".",
    "amari-z3": "vendor/z3",
    "amari-z3-sys": "vendor/z3-sys",
}

REWRITE_FEATURES_JOB = "rewrite-features"
Z3_JOB = "test-z3-vendored"


def validate_yaml_documents():
    if yaml is None:
        return ["PyYAML 6.0.3 is required for workflow validation"]
    if yaml.__version__ != "6.0.3":
        return [f"PyYAML 6.0.3 is required, found {yaml.__version__}"]
    errors = []
    for path in (CI, PUBLISH):
        try:
            document = parse_yaml(path.read_text())
            if not isinstance(document, dict) or not isinstance(
                document.get("jobs"), dict
            ):
                errors.append(f"{path.name}: missing a jobs mapping")
        except Exception as error:  # noqa: BLE001 - YAML diagnostics vary
            errors.append(f"{path.name}: invalid YAML: {error}")
    return errors


def workflow_manifest_dirs(text=None):
    """Resolve and validate the complete publish case block."""
    text = text or PUBLISH.read_text()
    case = re.search(r'case\s+"\$crate"\s+in(?P<body>.*?)\n\s*esac', text, re.DOTALL)
    errors = []
    arms = []
    if case is None:
        if "--emit-plan" not in text:
            errors.append("publish workflow crate case block not found")
    else:
        for segment in case.group("body").split(";;"):
            if not segment.strip():
                continue
            match = re.fullmatch(
                r'\s*([^)\n]+?)\)\s*dir="([^"]+)"\s*', segment, re.DOTALL
            )
            if match is None:
                errors.append(f"unsupported publish case arm {segment.strip()!r}")
            else:
                arms.append((match.group(1), match.group(2)))
    actual = dict(arms)
    if case is None and "--emit-plan" in text:
        return dict(WORKFLOW_DIRS)
    for pattern, _ in arms:
        if pattern != "*" and re.fullmatch(r"[A-Za-z0-9_-]+", pattern) is None:
            errors.append(f"unsupported publish case pattern {pattern!r}")
    names = [name for name, _ in arms]
    duplicates = sorted({name for name in names if names.count(name) > 1})
    if duplicates:
        errors.append("duplicate publish directory arms: " + ", ".join(duplicates))
    if not arms or arms[-1][0] != "*":
        errors.append("publish workflow wildcard mapping must be the final case arm")
    if actual.get("*") != "$crate":
        errors.append('publish workflow wildcard mapping must remain `*) dir="$crate" ;;`')
    for name, expected in WORKFLOW_DIRS.items():
        if name not in actual:
            errors.append(f"publish workflow has no directory mapping for {name}")
        elif actual[name] != expected:
            errors.append(
                f"publish workflow maps {name} to {actual[name]!r}, "
                f"expected {expected!r}"
            )
    if errors:
        raise AssertionError("; ".join(errors))
    return actual


def verify_workflow_dirs(text=None):
    try:
        workflow_manifest_dirs(text)
    except AssertionError as error:
        return [str(error)]
    return []


EXPECTED_COMMANDS = {
    REWRITE_FEATURES_JOB: [
        "cargo test -p amari-rewrite",
        "cargo test -p amari-rewrite --no-default-features",
        "cargo test -p amari-rewrite --features serialize",
        "cargo test -p amari-rewrite --features macros",
        "cargo test -p amari-rewrite --features completion",
        "cargo test -p amari-rewrite --features neural",
        "cargo test -p amari-rewrite --features network",
        "cargo test -p amari-rewrite --features holographic-guidance",
        "cargo test -p amari-rewrite --features completion,neural,network,holographic-guidance",
    ],
    Z3_JOB: [
        "cargo test -p amari-rewrite --features smt",
        "cargo test -p amari-rewrite --no-default-features --features smt",
        "cargo test -p amari-rewrite --features smt,completion",
        "cargo test -p amari-rewrite --all-features",
    ],
}


# ---------------------------------------------------------------------------
# Metadata
# ---------------------------------------------------------------------------
def cargo_metadata():
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--all-features"],
            cwd=ROOT,
        )
    )


def local_packages(metadata):
    return {
        package["name"]: package
        for package in metadata["packages"]
        if package.get("source") is None
    }


def rewrite_package(metadata):
    for package in metadata["packages"]:
        if package["name"] == "amari-rewrite" and package.get("source") is None:
            return package
    raise AssertionError("amari-rewrite local package not found in cargo metadata")


def feature_closure(features, root, aliases=None):
    aliases = aliases or {}
    seen = set()
    dependencies = set()
    stack = [root]
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.add(current)
        for item in features.get(current, []):
            if item.startswith("dep:"):
                alias = item.removeprefix("dep:")
                dependencies.add(f"dep:{aliases.get(alias, alias)}")
            elif "/" in item:
                owner = item.split("/", 1)[0]
                owner = aliases.get(owner, owner)
                if owner in BACKEND_DEPENDENCIES:
                    dependencies.add(f"dep:{owner}")
            elif item in features:
                stack.append(item)
    return seen, dependencies


def verify_manifest(metadata):
    errors = []
    local = local_packages(metadata)
    missing_providers = [name for name in PROVIDERS if name not in local]
    if missing_providers:
        errors.append(
            "feature-enabled metadata omits local provider(s): "
            + ", ".join(missing_providers)
        )
    rewrite = rewrite_package(metadata)
    features = rewrite["features"]

    smt = set(features.get("smt", []))
    for required in ("dep:amari-z3", "dep:amari-z3-sys"):
        if required not in smt:
            errors.append(f"amari-rewrite feature `smt` must enable `{required}`")
    if "dep:z3" in smt:
        errors.append("amari-rewrite feature `smt` must not enable `dep:z3`")

    aliases = {
        dependency["rename"]: dependency["name"]
        for dependency in rewrite["dependencies"]
        if dependency.get("rename")
    }
    default_closure, default_dependencies = feature_closure(
        features, "default", aliases
    )
    for backend in ("smt", "neural", "network", "holographic-guidance"):
        if backend in default_closure:
            errors.append(
                f"amari-rewrite default features must not enable backend `{backend}`"
            )

    for dependency in sorted(default_dependencies):
        if dependency.removeprefix("dep:") in BACKEND_DEPENDENCIES:
            errors.append(
                f"amari-rewrite default feature graph must not enable `{dependency}`"
            )

    _, smt_dependencies = feature_closure(features, "smt", aliases)
    for required in ("dep:amari-z3", "dep:amari-z3-sys"):
        if required not in smt_dependencies:
            errors.append(f"smt closure must enable `{required}`")

    normal = {
        dependency["name"]: dependency
        for dependency in rewrite["dependencies"]
        if dependency.get("kind") is None
    }

    for dependency in normal.values():
        if dependency["name"] in BACKEND_DEPENDENCIES and dependency.get("optional") is False:
            errors.append(
                f"backend dependency {dependency['name']} must be optional"
            )

    for provider in PROVIDERS:
        package = local.get(provider)
        if package is None:
            continue
        expected_manifest = (ROOT / WORKFLOW_DIRS[provider] / "Cargo.toml").resolve()
        actual_manifest = pathlib.Path(package["manifest_path"]).resolve()
        if actual_manifest != expected_manifest:
            errors.append(
                f"{provider} manifest {actual_manifest} does not match the "
                f"publish mapping {expected_manifest}"
            )
        dependency = normal.get(provider)
        expected = f"={package['version']}"
        if dependency is None:
            errors.append(f"amari-rewrite must depend on local provider {provider}")
            continue
        if dependency["req"] != expected:
            errors.append(
                f"amari-rewrite dependency {provider} requirement "
                f"{dependency['req']!r} != {expected!r}"
            )
        dependency_path = dependency.get("path")
        if not dependency_path:
            errors.append(
                f"amari-rewrite dependency {provider} must keep its local path edge"
            )
        elif pathlib.Path(dependency_path).resolve() != actual_manifest.parent:
            errors.append(
                f"amari-rewrite dependency {provider} path {dependency_path} "
                f"does not resolve to {actual_manifest.parent}"
            )

        if provider == "amari-z3-sys" and "vendored" not in dependency["features"]:
            errors.append("amari-z3-sys must enable the vendored provider")

    wrapper = local.get("amari-z3")
    sys_provider = local.get("amari-z3-sys")
    if wrapper is not None and sys_provider is not None:
        sys_edges = [
            dependency
            for dependency in wrapper["dependencies"]
            if dependency["name"] == "amari-z3-sys" and dependency.get("kind") is None
        ]
        expected = f"={sys_provider['version']}"
        if len(sys_edges) != 1 or sys_edges[0]["req"] != expected:
            errors.append(f"amari-z3 must pin amari-z3-sys to {expected}")
        elif not sys_edges[0].get("path") or pathlib.Path(
            sys_edges[0]["path"]
        ).resolve() != pathlib.Path(sys_provider["manifest_path"]).resolve().parent:
            errors.append("amari-z3 must use the mapped local amari-z3-sys path")

    katakuri = normal.get("katakuri")
    if katakuri is None:
        errors.append("amari-rewrite must declare the Katakuri Git pin")
    else:
        source = katakuri.get("source") or ""
        if not source.startswith("git+"):
            errors.append("Katakuri must remain a Git dependency")
        if f"rev={KATAKURI_REV}" not in source:
            errors.append(
                f"Katakuri Git pin must use rev {KATAKURI_REV} (found {source!r})"
            )
        if katakuri["req"] != "*":
            errors.append(
                "Katakuri must remain unversioned until an optimizer-capable "
                "registry release is verified"
            )

    borsalino = normal.get("borsalino-tensor")
    if borsalino is None:
        errors.append("amari-rewrite must declare the Borsalino dependency")
    else:
        source = borsalino.get("source") or ""
        if not source.startswith("git+"):
            errors.append("Borsalino must remain a Git dependency")
        if borsalino["req"] not in {"0.1.0", "^0.1.0", "=0.1.0"}:
            errors.append(
                "Borsalino must declare an explicit `version = \"0.1.0\"` "
                f"requirement (found {borsalino['req']!r})"
            )

    return errors


def publication_blockers():
    return [
        "Katakuri: registry 0.2.0 lacks `optimizer`; an optimizer-capable "
        f"registry release is required (working tree pins Git rev {KATAKURI_REV}).",
        "Borsalino: borsalino-tensor 0.1.0 is not on crates.io; a registry "
        "release is required before publication.",
    ]


# ---------------------------------------------------------------------------
# CI inventory
# ---------------------------------------------------------------------------
def job_bodies(text):
    lines = text.splitlines()
    start = None
    for index, line in enumerate(lines):
        if line.strip() == "jobs:" and line.startswith("jobs:"):
            start = index
            break
    if start is None:
        return {}
    jobs = {}
    current = None
    for line in lines[start + 1 :]:
        match = re.match(r'^  ["\']?([A-Za-z0-9_-]+)["\']?\s*:(?:\s+#.*)?$', line)
        if match:
            current = match.group(1)
            jobs[current] = []
            continue
        if current is not None:
            jobs[current].append(line)
    return {name: "\n".join(body) for name, body in jobs.items()}


def step_bodies(job_text):
    bodies = []
    current = None
    for line in job_text.splitlines():
        if re.match(r"^      - ", line):
            if current is not None:
                bodies.append("\n".join(current))
            current = [line]
        elif current is not None:
            current.append(line)
    if current is not None:
        bodies.append("\n".join(current))
    return bodies


def cargo_commands(job_text):
    logical = []
    folded_parts = []
    folded_indent = None
    continuation = ""
    for raw in job_text.splitlines() + [""]:
        stripped = raw.strip()
        indent = len(raw) - len(raw.lstrip())
        if folded_indent is not None:
            if stripped and indent <= folded_indent:
                logical.append(" ".join(folded_parts))
                folded_parts = []
                folded_indent = None
            else:
                if stripped and not stripped.startswith("#"):
                    folded_parts.append(stripped)
                continue
        if not stripped or stripped.startswith("#"):
            continue
        if re.fullmatch(r"(?:- )?run:\s*>[+-]?", stripped):
            folded_indent = indent
            folded_parts = []
            continue
        if re.fullmatch(r"(?:- )?run:\s*\|[+-]?", stripped):
            continue
        if continuation:
            stripped = continuation + " " + stripped
            continuation = ""
        if stripped.endswith("\\"):
            continuation = stripped[:-1].rstrip()
            continue
        logical.append(stripped)
    if folded_indent is not None:
        logical.append(" ".join(folded_parts))
    if continuation:
        logical.append(continuation)

    commands = []
    for stripped in logical:
        if stripped.startswith("- run:"):
            stripped = stripped.removeprefix("- ")
        if stripped.startswith("run:"):
            stripped = stripped.removeprefix("run:").strip()
        if len(stripped) >= 2 and stripped[0] == stripped[-1] and stripped[0] in "'\"":
            stripped = stripped[1:-1]
        stripped = re.sub(r"^env\s+", "", stripped)
        while re.match(
            r"^[A-Za-z_][A-Za-z0-9_]*=(?:'[^']*'|\"[^\"]*\"|\S+)\s+",
            stripped,
        ):
            stripped = re.sub(
                r"^[A-Za-z_][A-Za-z0-9_]*=(?:'[^']*'|\"[^\"]*\"|\S+)\s+",
                "",
                stripped,
                count=1,
            )
        if stripped.startswith("run_smt_row "):
            stripped = stripped.split(None, 2)[2]
        lexer = shlex.shlex(stripped, punctuation_chars=";&|")
        lexer.whitespace_split = True
        tokens = list(lexer)
        segment = []
        for token in tokens + [";"]:
            if token in {";", "&&", "||", "|", "&"}:
                if any(
                    token == "cargo" or token.strip("'\"").endswith("/cargo")
                    for token in segment
                ):
                    normalized = [
                        token[1:-1]
                        if len(token) >= 2
                        and token[0] == token[-1]
                        and token[0] in "'\""
                        else token
                        for token in segment
                    ]
                    commands.append(re.sub(r"\s+", " ", shlex.join(normalized)))
                segment = []
            else:
                segment.append(token)
    return commands


def has_function_scoped_cargo(step):
    depth = 0
    for raw in step.splitlines():
        stripped = raw.strip()
        if re.search(r"\(\)\s*\{\s*$", stripped):
            depth += 1
            continue
        if "cargo" in stripped and depth > 0:
            return True
        if stripped == "}" and depth > 0:
            depth -= 1
    return False


def has_conditional_cargo(step):
    depth = 0
    for raw in step.splitlines():
        stripped = raw.strip()
        if re.match(r"(?:if|for|while|until|case)\b", stripped):
            depth += 1
        if "cargo" in stripped and depth > 0:
            return True
        if re.match(r"(?:fi|done|esac)\b", stripped):
            depth = max(0, depth - 1)
    return False


def rewrite_commands(job_text):
    return [
        command
        for command in cargo_commands(job_text)
        if command.startswith("cargo test -p amari-rewrite")
    ]


def feature_set(command):
    features = set()
    tokens = shlex.split(command)
    index = 0
    while index < len(tokens):
        token = tokens[index]
        value = None
        if token in {"-F", "--features"} and index + 1 < len(tokens):
            index += 1
            value = tokens[index]
        elif token.startswith("--features="):
            value = token.split("=", 1)[1]
        elif token.startswith("-F="):
            value = token[3:]
        elif token.startswith("-F") and token != "-F":
            value = token[2:]
        if value is not None:
            for feature in re.split(r"[,\s]+", value):
                if feature:
                    features.add(feature.rsplit("/", 1)[-1])
        index += 1
    return features


def is_smt_command(command):
    if "amari-z3" in command or "vendor/z3" in command:
        return True
    return "--all-features" in command or "smt" in feature_set(command)


def validate_ci(text):
    errors = []
    if "pip install --user" in text:
        errors.append("ci.yml must use an isolated validation venv, not pip --user")
    if '--target "$RUNNER_TEMP/amari-verify-python"' not in text:
        errors.append("ci.yml must provision an isolated validation target directory")
    if "PYTHONPATH=$RUNNER_TEMP/amari-verify-python" not in text:
        errors.append("ci.yml must expose the isolated validation target through PYTHONPATH")
    if 'rm -rf "$RUNNER_TEMP/amari-verify-python"' not in text:
        errors.append("ci.yml must remove stale validation targets before provisioning")
    if 'sys.exit(0 if yaml.__version__ == "6.0.3" else 1)' not in text:
        errors.append("ci.yml must exit nonzero for an incorrect PyYAML version")
    if "PyYAML==6.0.3" not in text:
        errors.append("ci.yml must pin PyYAML 6.0.3")
    jobs = job_bodies(text)

    if yaml is None:
        errors.append("PyYAML 6.0.3 is required for CI field validation")
        parsed_jobs = {}
        parsed_defaults = {}
    else:
        try:
            document = parse_yaml(text)
            parsed_jobs = document["jobs"]
            parsed_defaults = document.get("defaults", {})
        except Exception as error:  # noqa: BLE001 - YAML diagnostics vary
            errors.append(f"ci.yml is not a parseable job mapping: {error}")
            parsed_jobs = {}
            parsed_defaults = {}
    native = parsed_jobs.get("test-native", {})
    native_steps = native.get("steps", [])
    install = next(
        (step for step in native_steps if step.get("name") == "Install YAML validation dependency"),
        None,
    )
    verify = next(
        (step for step in native_steps if step.get("name") == "Verify rewrite release gates"),
        None,
    )
    if not isinstance(install, dict) or not isinstance(verify, dict):
        errors.append("test-native must provision YAML before the release verifier")
    else:
        if install.get("if") != "matrix.rust == 'stable'":
            errors.append("YAML provisioning must run only on the stable matrix leg")
        provisioning_run = install.get("run", "")
        if (
            "<<" in provisioning_run
            or "python3 -m pip install" not in provisioning_run
            or "PYTHONPATH=$RUNNER_TEMP/amari-verify-python" not in provisioning_run
            or not re.search(
                r'(?m)^\s*echo "PYTHONPATH=\$RUNNER_TEMP/amari-verify-python" >> "\$GITHUB_ENV"\s*$',
                provisioning_run,
            )
            or 'if ! PYTHONPATH="$RUNNER_TEMP/amari-verify-python" python3 -c' not in provisioning_run
            or provisioning_run.find("sys.exit(0 if") < 0 or provisioning_run.index("sys.exit(0 if") > provisioning_run.index('echo "PYTHONPATH=')
        ):
            errors.append("YAML provisioning must execute installation and export PYTHONPATH")
        if verify.get("if") != "matrix.rust == 'stable'":
            errors.append("release verification must run only on the stable matrix leg")
        if verify.get("run") != "python3 scripts/verify-rewrite-release.py":
            errors.append("release verification must run the exact verifier command")
        if verify.get("env", {}).get("PYTHONPATH") != "${{ runner.temp }}/amari-verify-python":
            errors.append("release verification must use the provisioned PYTHONPATH")
        for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
            if verify.get("env", {}).get(variable) != "":
                errors.append(f"release verification {variable} must be explicitly empty")
        for gate_step in (install, verify):
            if "continue-on-error" in gate_step:
                errors.append("YAML provisioning/verification must not use continue-on-error")
            for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                if gate_step.get("env", {}).get(variable) != "":
                    errors.append(f"provisioning {variable} must be explicitly empty")
            effective_shell = (
                gate_step.get("shell")
                or native.get("defaults", {}).get("run", {}).get("shell")
                or document.get("defaults", {}).get("run", {}).get("shell")
            )
            if effective_shell is not None and effective_shell != "bash":
                errors.append("YAML provisioning/verification must use bash")
        if native_steps.index(install) > native_steps.index(verify):
            errors.append("YAML provisioning must precede the release verifier")

    for name in EXPECTED_COMMANDS:
        if name not in parsed_jobs:
            errors.append(f"ci.yml is missing the `{name}` job")
        job = parsed_jobs.get(name)
        if not isinstance(job, dict):
            continue
        if "if" in job or "continue-on-error" in job:
            errors.append(f"{name}: required rewrite job must be unconditional and hard-failing")
        for step in job.get("steps", []):
            if isinstance(step, dict) and ("if" in step or "continue-on-error" in step):
                errors.append(f"{name}: required rewrite steps must be unconditional and hard-failing")
            if isinstance(step, dict):
                effective_shell = (
                    step.get("shell")
                    or job.get("defaults", {}).get("run", {}).get("shell")
                    or document.get("defaults", {}).get("run", {}).get("shell")
                )
                if effective_shell is not None and effective_shell != "bash":
                    errors.append(f"{name}: rewrite steps must use bash, not {effective_shell!r}")
                environment = step.get("env", {})
                for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                    if variable in environment and environment[variable] not in ("", None):
                        errors.append(
                            f"{name}: step-level {variable} must be empty, not {environment[variable]!r}"
                        )

    for job, expected in EXPECTED_COMMANDS.items():
        if job not in jobs and job not in parsed_jobs:
            continue
        body = jobs.get(job, "")
        if any(
            re.match(r'^    ["\']?if["\']?\s*:', line) for line in body.splitlines()
        ):
            errors.append(f"{job}: required rewrite job must be unconditional")
        if any(
            re.match(r'^    ["\']?continue-on-error["\']?\s*:', line)
            for line in body.splitlines()
        ):
            errors.append(f"{job}: required rewrite job must not use continue-on-error")
        if "set -euo pipefail" not in body:
            errors.append(f"{job}: required rewrite script must use `set -euo pipefail`")
        for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
            if f'{variable}: ""' not in body:
                errors.append(f"{job}: must clear execution-altering `{variable}`")
        if job == Z3_JOB:
            if 'if "$@"; then' not in body:
                errors.append("SMT row helper must execute the unguarded Cargo row")
            if body.count("status=$?") != 1:
                errors.append("SMT row helper must capture the row status exactly once")
            if not re.search(r"else\s+status=\$\?\s+fi", body):
                errors.append("SMT row helper must capture status immediately in else")
            if 'return "$status"' not in body or "status=$?" not in body:
                errors.append("SMT row helper must capture and return the row status")
            if re.search(r"return\s+(?:0|\"0\"|'0')(?:\s|$)", body):
                errors.append("SMT row helper must not mask failures with return 0")
        for line in body.splitlines():
            stripped = line.strip()
            if re.match(r"set(?:\s|$)", stripped) and stripped != "set -euo pipefail":
                errors.append(
                    f"{job}: rewrite script may only use `set -euo pipefail`, "
                    f"found `{stripped}`"
                )
        actual = rewrite_commands(body)
        run_values = [
            step["run"]
            for step in parsed_jobs.get(job, {}).get("steps", [])
            if isinstance(step, dict) and isinstance(step.get("run"), str)
        ]
        if run_values:
            actual = rewrite_commands("\n".join(run_values))
        for command in expected:
            count = actual.count(command)
            if count != 1:
                errors.append(
                    f"{job}: expected exactly one `{command}` (found {count})"
                )
            for step in step_bodies(body):
                if command not in cargo_commands(step):
                    continue
                if has_function_scoped_cargo(step):
                    errors.append(
                        f"{job}: required Cargo command must not be function-scoped: `{command}`"
                    )
                if has_conditional_cargo(step):
                    errors.append(
                        f"{job}: required Cargo command must be top-level: `{command}`"
                    )
                if re.search(r"\bcargo\b.*(?:\|\||&&|;|&)", step):
                    errors.append(
                        f"{job}: required Cargo command must not be guarded: `{command}`"
                    )
                if any(
                    re.match(
                        r'^(?:- )?["\']?(?:if|continue-on-error)["\']?\s*:',
                        line.strip(),
                    )
                    for line in step.splitlines()
                ):
                    errors.append(
                        f"{job}: required command must be unconditional and "
                        f"failure-propagating: `{command}`"
                    )
        for command in actual:
            if command not in expected:
                errors.append(f"{job}: unexpected rewrite command `{command}`")

    for job in sorted(set(jobs) | set(parsed_jobs)):
        body = jobs.get(job, "")
        commands = set(cargo_commands(body))
        job_document = parsed_jobs.get(job, {})
        for step in job_document.get("steps", []):
            if isinstance(step, dict) and isinstance(step.get("run"), str):
                commands.update(cargo_commands(step["run"]))
        if job != Z3_JOB and commands:
            workdirs = [
                parsed_defaults.get("run", {}).get("working-directory"),
                job_document.get("working-directory"),
                job_document.get("defaults", {}).get("run", {}).get("working-directory"),
            ]
            workdirs.extend(
                step.get("working-directory")
                for step in job_document.get("steps", [])
                if isinstance(step, dict)
            )
            for workdir in workdirs:
                if not isinstance(workdir, str):
                    continue
                normalized = workdir.replace("\\", "/").removeprefix("./")
                if normalized.startswith("vendor/z3") or "amari-z3" in normalized:
                    errors.append(f"{job}: solver provider working-directory is not allowed")
                    break
        for command in commands:
            if is_smt_command(command) and job != Z3_JOB:
                errors.append(
                    f"{job}: SMT/all-features command must only run in "
                    f"`{Z3_JOB}`: `{command}`"
                )

    return errors


# ---------------------------------------------------------------------------
# Publish tiers
# ---------------------------------------------------------------------------
def parse_tiers(text=None):
    workflow = text or PUBLISH.read_text()
    assignments = re.findall(r'(?m)^\s*TIERS(?:\[[^\]]+\])?\s*(\+?=)', workflow)
    if re.search(r'(?m)^\s*declare\b[^#\n]*\bTIERS\b', workflow):
        raise AssertionError("publish TIERS must not be mutated through declare")
    if assignments != ["="]:
        raise AssertionError("publish TIERS must have exactly one initializer")
    match = re.search(r"TIERS=\(\n(?P<body>.*?)\n\s*\)", workflow, re.DOTALL)
    if match is None:
        raise AssertionError("publish workflow TIERS array not found")
    lines = []
    for line in match.group("body").splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        tier = re.fullmatch(r'\s*"([^"]+)"(?:\s*#.*)?', line)
        if tier is None:
            raise AssertionError(f"unparsed publish tier row {line.strip()!r}")
        lines.append(tier.group(1))
    if not lines:
        raise AssertionError("publish workflow TIERS array is empty")
    return [line.split() for line in lines]


def verify_tiers(tiers):
    errors = []
    position = {}
    for index, tier in enumerate(tiers):
        for name in tier:
            if name in position:
                errors.append(f"publish tiers contain duplicate crate {name}")
            position[name] = index

    def before(earlier, later, label):
        if earlier not in position:
            errors.append(f"{label}: `{earlier}` is missing from publish tiers")
            return
        if later not in position:
            errors.append(f"{label}: `{later}` is missing from publish tiers")
            return
        if not position[earlier] < position[later]:
            errors.append(
                f"{label}: `{earlier}` must publish in a strictly earlier tier "
                f"than `{later}`"
            )

    before("amari-z3-sys", "amari-z3", "provider order")
    before("amari-z3", "amari-rewrite", "provider before rewrite")
    for dependency in ("amari-rewrite-macros", "amari-holographic", "amari-network"):
        before(dependency, "amari-rewrite", "rewrite dependency order")
    before("amari-rewrite", "amari-discovery", "rewrite before discovery")
    before("amari-rewrite", "amari", "rewrite before aggregate")

    return errors


# ---------------------------------------------------------------------------
# Sparse index state
# ---------------------------------------------------------------------------
def sparse_index_url(name):
    length = len(name)
    if length == 1:
        return f"https://index.crates.io/1/{name}"
    if length == 2:
        return f"https://index.crates.io/2/{name}"
    if length == 3:
        return f"https://index.crates.io/3/{name[0]}/{name}"
    return f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}"


SEMVER = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)


def valid_rust_version(value):
    if not isinstance(value, str):
        return False
    value = value.strip(" \t")
    match = re.fullmatch(
        r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){0,2}", value
    )
    return match is not None and all(
        int(component) <= 18_446_744_073_709_551_615
        for component in value.split(".")
    )


def valid_semver(value):
    if SEMVER.fullmatch(value) is None:
        return False
    without_build = value.split("+", 1)[0]
    core = without_build.split("-", 1)[0]
    if any(int(component) > 18_446_744_073_709_551_615 for component in core.split(".")):
        return False
    if "-" not in without_build:
        return True
    prerelease = without_build.split("-", 1)[1]
    return all(
        not (
            identifier.isascii()
            and identifier.isdigit()
            and len(identifier) > 1
            and identifier[0] == "0"
        )
        for identifier in prerelease.split(".")
    )


def reject_json_constant(value):
    raise ValueError(f"non-JSON numeric constant {value!r}")


def unique_json_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON field {key!r}")
        result[key] = value
    return result


VERSION_REQ_PART = re.compile(
    r"(?:=|\^|~|>=|<=|>|<)?\s*"
    r"((?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){0,2})"
    r"(?:\.(?:\*|x|X))?"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)


def valid_version_req(requirement):
    if any(character.isspace() and character != " " for character in requirement):
        return False
    if len(requirement.split(",")) > 32:
        return False
    if requirement.strip(" ").lower() in {"*", "x"}:
        return True
    for part in requirement.split(","):
        match = VERSION_REQ_PART.fullmatch(part.strip())
        normalized = re.sub(r"^(?:=|\^|~|>=|<=|>|<)\s*", "", part.strip())
        if match is not None:
            core = match.group(1)
            if any(int(component) > 18_446_744_073_709_551_615 for component in core.split(".")):
                return False
        if re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:\*|x|X)){2}", normalized):
            if int(normalized.split(".", 1)[0]) > 18_446_744_073_709_551_615:
                return False
            continue
        if match is None:
            return False
        core = match.group(1)
        base = normalized.split("+", 1)[0]
        if base.endswith((".x", ".X", ".*")) and "-" not in base:
            if "+" in normalized or len(core.split(".")) > 2:
                return False
            continue
        if "+" in normalized and len(core.split(".")) < 3:
            return False
        if "-" in normalized and not valid_semver(normalized):
            return False
    return True


def parse_cfg_expression(text, position=0):
    """Parse one Cargo cfg expression and return the next position, or None."""
    length = len(text)

    def skip_spaces(index):
        while index < length and text[index] == " ":
            index += 1
        return index

    def parse_quoted(index):
        if index >= length or text[index] != '"':
            return None
        index += 1
        while index < length:
            character = text[index]
            if character == "\\":
                index += 2
                continue
            if character == '"':
                return index + 1
            index += 1
        return None

    def parse_node(index):
        index = skip_spaces(index)
        if index >= length:
            return None
        for operator in ("any", "all", "not"):
            operator_match = re.match(rf"{operator} *\(", text[index:])
            if operator_match is not None:
                index += len(operator_match.group(0))
                if operator == "not":
                    index = parse_node(index)
                    if index is None:
                        return None
                    index = skip_spaces(index)
                    if index >= length or text[index] != ")":
                        return None
                    return index + 1
                index = skip_spaces(index)
                if index < length and text[index] == ")":
                    return index + 1
                index = parse_node(index)
                if index is None:
                    return None
                while True:
                    index = skip_spaces(index)
                    if index >= length:
                        return None
                    if text[index] == ")":
                        return index + 1
                    if text[index] != ",":
                        return None
                    index = skip_spaces(index + 1)
                    if index < length and text[index] == ")":
                        return index + 1
                    index = parse_node(index)
                    if index is None:
                        return None
        start = index
        if text.startswith("r#", index):
            index += 2
            start = index
        if index >= length or not (
            ("A" <= text[index] <= "Z")
            or ("a" <= text[index] <= "z")
            or text[index] == "_"
        ):
            return None
        while index < length and (
            ("A" <= text[index] <= "Z")
            or ("a" <= text[index] <= "z")
            or ("0" <= text[index] <= "9")
            or text[index] in "_-"
        ):
            index += 1
        if index == start or "-" in text[start:index]:
            return None
        index = skip_spaces(index)
        if index < length and text[index] == "=":
            index = skip_spaces(index + 1)
            index = parse_quoted(index)
            if index is None:
                return None
        return index

    index = parse_node(position)
    if index is None:
        return None
    index = skip_spaces(index)
    return index if index == length else None


def valid_cargo_target(target):
    if target is None:
        return True
    if not isinstance(target, str) or not target.startswith("cfg("):
        return not any(character.isspace() or character in "()" for character in target)
    if not target.endswith(")") or len(target) <= len("cfg()"):
        return False
    return parse_cfg_expression(target[4:-1]) is not None


def valid_registry_url(registry):
    if registry is None:
        return True
    if not isinstance(registry, str):
        return False
    match = re.fullmatch(
        r"(?:https?|sparse\+https?|registry\+https?|file|sparse\+file|git\+https|git\+file)://(\S+)",
        registry,
    )
    if match is None or match.group(1).startswith((":", "?", "#")):
        return False
    if any(ord(character) < 32 or ord(character) == 127 for character in registry):
        return False
    if re.search(r"%0[0-9a-fA-F]", registry):
        return False
    try:
        parts = urllib.parse.urlsplit(registry)
        if parts.username is not None:
            return False
        if re.search(r"%20", parts.hostname or "", re.IGNORECASE):
            return False
        if parts.scheme == "file":
            return parts.path.startswith("/") and parts.port is None
        if not parts.netloc or not parts.hostname:
            return False
        hostname = parts.hostname.rstrip(".")
        if re.fullmatch(r"0[xX][0-9a-fA-F]+", hostname):
            if int(hostname, 16) > 0xFFFFFFFF:
                return False
        elif re.fullmatch(r"0[xX][0-9a-fA-F]+(?:\.(?:0[xX])?[0-9a-fA-F]+){1,3}", hostname):
            if any(int(octet, 16) > 255 for octet in hostname.split(".")):
                return False
        elif re.search(r"[xX]", hostname) and re.fullmatch(r"[0-9a-fA-FxX.]+", hostname):
            return False
        if re.fullmatch(r"[0-9.]+", hostname):
            octets = hostname.split(".")
            terminal_port = (
                len(octets) == 3
                and octets[2] == "65535"
                and all(int(octet) <= 255 for octet in octets[:2])
            )
            if not terminal_port and (
                len(octets) not in {1, 2, 3, 4} or any(
                    not octet
                    or (len(octet) > 1 and octet.startswith("0"))
                    or int(octet) > (65535 if len(octets) == 2 else 255)
                    for octet in octets
                )
            ):
                return False
        _ = parts.port
    except ValueError:
        return False
    if re.search(r"\.[0-9]+$", parts.hostname) and not re.fullmatch(
        r"[0-9.]+", parts.hostname
    ) and not parts.hostname.lower().startswith("0x"):
        return False
    return True


def validate_index_dependency(dependency):
    if not isinstance(dependency, dict):
        raise ValueError("index dependency must be an object")
    for key in ("name", "req"):
        if not isinstance(dependency.get(key), str) or not dependency[key]:
            raise ValueError(f"index dependency requires a non-empty string {key}")
    if not valid_version_req(dependency["req"]):
        raise ValueError(f"invalid Cargo version requirement {dependency['req']!r}")
    if not isinstance(dependency.get("features"), list) or any(
        not isinstance(feature, str) for feature in dependency["features"]
    ):
        raise ValueError("index dependency features must be a string array")
    for key in ("optional", "default_features"):
        if not isinstance(dependency.get(key), bool):
            raise ValueError(f"index dependency requires boolean {key}")
    for key in ("target", "registry", "package"):
        if dependency.get(key) is not None and not isinstance(dependency[key], str):
            raise ValueError(f"index dependency {key} must be a string or null")
    if not valid_cargo_target(dependency.get("target")):
        raise ValueError(f"invalid Cargo target {dependency.get('target')!r}")
    if not valid_registry_url(dependency.get("registry")):
        raise ValueError(f"invalid Cargo registry {dependency.get('registry')!r}")
    if dependency.get("kind") not in {"normal", "dev", "build", None}:
        raise ValueError("index dependency kind must be normal, dev, build, or null")


def index_state(body, version, crate_name=None):
    """Consume a full sparse-index response and classify one exact version."""
    if not valid_semver(version):
        raise ValueError(f"invalid requested semantic version {version!r}")
    states = []
    seen_versions = set()
    records = 0
    for line in body.split("\n"):
        if not line.strip(" \t\r"):
            continue
        row = json.loads(
            line,
            parse_constant=reject_json_constant,
            object_pairs_hook=unique_json_object,
        )
        if not isinstance(row, dict):
            raise ValueError("sparse-index row must be a JSON object")
        if not isinstance(row.get("vers"), str) or not row["vers"]:
            raise ValueError("sparse-index row requires a non-empty string `vers`")
        if not valid_semver(row["vers"]):
            raise ValueError(f"sparse-index row has invalid `vers` {row['vers']!r}")
        if not isinstance(row.get("yanked"), bool):
            raise ValueError("sparse-index row requires a boolean `yanked`")
        if crate_name is not None and row.get("name") != crate_name:
            raise ValueError(
                f"sparse-index row name {row.get('name')!r} != {crate_name!r}"
            )
        if crate_name is not None and (
            not isinstance(row.get("cksum"), str)
            or re.fullmatch(r"[0-9a-f]{64}", row["cksum"]) is None
        ):
            raise ValueError("sparse-index row requires a 64-hex `cksum`")
        if crate_name is not None and not isinstance(row.get("deps"), list):
            raise ValueError("sparse-index row requires a `deps` array")
        if crate_name is not None:
            for dependency in row["deps"]:
                validate_index_dependency(dependency)
            if not isinstance(row.get("features"), dict) or any(
                not isinstance(values, list)
                or any(not isinstance(feature, str) for feature in values)
                for values in row["features"].values()
            ):
                raise ValueError("sparse-index features must map to string arrays")
            if "v" in row and (
                isinstance(row["v"], bool)
                or not isinstance(row["v"], int)
                or row["v"] not in {1, 2}
            ):
                raise ValueError("sparse-index `v` must be 1 or 2")
            if "features2" in row and (
                not isinstance(row["features2"], dict)
                or any(
                    not isinstance(values, list)
                    or any(not isinstance(feature, str) for feature in values)
                    for values in row["features2"].values()
                )
            ):
                raise ValueError("sparse-index features2 must map to string arrays")
            if row.get("links") is not None and (
                not isinstance(row["links"], str) or not row["links"]
            ):
                raise ValueError("sparse-index links must be a non-empty string or null")
            if row.get("rust_version") is not None and not valid_rust_version(
                row["rust_version"]
            ):
                raise ValueError("sparse-index rust_version is not a valid Rust version")
        if row["vers"] in seen_versions:
            raise ValueError(f"duplicate sparse-index version {row['vers']!r}")
        seen_versions.add(row["vers"])
        records += 1
        if row["vers"] == version:
            states.append(row["yanked"])
    if records == 0:
        raise ValueError("sparse-index HTTP 200 response contains no records")
    if not states:
        return "missing"
    if any(not yanked for yanked in states):
        return "active"
    return "yanked"


class NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def fetch_index(name, timeout=30):
    url = sparse_index_url(name)
    try:
        opener = urllib.request.build_opener(NoRedirectHandler)
        with opener.open(url, timeout=timeout) as response:
            if response.status != 200:
                raise AssertionError(
                    f"sparse index query for {name} returned HTTP {response.status}"
                )
            return response.read().decode("utf-8")
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise AssertionError(
            f"sparse index query for {name} failed with HTTP {error.code}"
        ) from error


# ---------------------------------------------------------------------------
# Publication preflight
# ---------------------------------------------------------------------------
def external_blocker_errors(metadata, fetch=None):
    """Strict preflight failures for external Git/version dependencies."""
    fetch = fetch or fetch_index
    errors = []
    rewrite = rewrite_package(metadata)
    for dependency in rewrite["dependencies"]:
        if dependency.get("kind") is not None:
            continue
        source = dependency.get("source") or ""
        if not source.startswith("git+"):
            continue
        if dependency["name"] == "katakuri" and dependency["req"] != "*":
            errors.append(
                "katakuri: no optimizer-capable registry release is verified; "
                f"the unversioned Git rev {KATAKURI_REV} is mandatory"
            )
            continue
        if dependency["req"] == "*":
            errors.append(
                f"{dependency['name']}: unversioned external Git dependency "
                "(Git sources cannot be published)"
            )
            continue
        version = dependency["req"].lstrip("=^~")
        try:
            body = fetch(dependency["name"])
            state = (
                "missing" if body is None else index_state(body, version, dependency["name"])
            )
        except Exception as error:  # noqa: BLE001 - surface the index failure
            errors.append(
                f"{dependency['name']} {version}: sparse index query/parse failed: {error}"
            )
            continue
        if state != "active":
            errors.append(
                f"{dependency['name']} {version}: required registry version is "
                f"{state} (external version requirement unavailable)"
            )
    return errors


def publish_plan(metadata, text=None):
    local = local_packages(metadata)
    mapped_dirs = workflow_manifest_dirs(text)
    entries = []
    for tier_index, tier in enumerate(parse_tiers(), start=1):
        for name in tier:
            package = local.get(name)
            if package is None:
                raise AssertionError(f"scheduled crate {name} is not a local package")
            mapped_manifest = (
                ROOT / mapped_dirs.get(name, name) / "Cargo.toml"
            ).resolve()
            actual_manifest = pathlib.Path(package["manifest_path"]).resolve()
            if actual_manifest != mapped_manifest:
                raise AssertionError(
                    f"{name} metadata manifest {actual_manifest} does not match "
                    f"the publish mapping {mapped_manifest}"
                )
            entries.append(
                {
                    "tier": tier_index,
                    "name": name,
                    "version": package["version"],
                    "manifest": str(actual_manifest),
                    "local": True,
                }
            )
    return entries


def verify_publish_plan_bindings(metadata, text=None):
    try:
        publish_plan(metadata, text)
    except AssertionError as error:
        return [str(error)]
    return []


def emit_plan(metadata):
    for entry in publish_plan(metadata):
        directory = pathlib.Path(entry["manifest"]).parent.relative_to(ROOT)
        print(
            f"{entry['tier']}\t{entry['name']}\t{entry['version']}\t{directory}"
        )


def evaluate_plan(entries, external_errors=()):
    """Return (errors, write_list); a failing plan must produce no writes."""
    errors = list(external_errors)
    writes = []
    for entry in entries:
        state = entry["state"]
        if state == "yanked":
            errors.append(
                f"{entry['name']} {entry['version']}: scheduled version is yanked "
                "(occupied and unusable)"
            )
        elif state == "missing":
            # A missing local provider is exempt from current registry
            # availability because it is published by an earlier tier; a
            # missing workspace crate is the ordinary publish case.
            writes.append(entry)
        elif state != "active":
            errors.append(
                f"{entry['name']} {entry['version']}: unknown index state {state!r}"
            )
    if errors:
        writes = []
    return errors, writes


def read_plan_file_with_digest(metadata, path):
    expected = publish_plan(metadata)
    data = pathlib.Path(path).read_bytes()
    if not data.endswith(b"\n") or b"\r" in data or b"\x00" in data:
        raise AssertionError("plan file must be canonical LF-terminated UTF-8")
    entries = []
    lines = data.decode("utf-8").split("\n")
    for index, line in enumerate(lines):
        if not line and index == len(lines) - 1:
            continue
        if not line:
            raise AssertionError("empty plan record")
        fields = line.split("\t")
        if len(fields) != 4:
            raise AssertionError(f"malformed plan record {line!r}")
        tier, name, version, directory = fields
        if not tier.isascii() or not tier.isdigit() or str(int(tier)) != tier:
            raise AssertionError(f"non-canonical plan tier {tier!r}")
        if not directory:
            raise AssertionError("plan record directory must not be empty")
        if directory != "." and (
            directory.startswith("/")
            or directory.endswith("/")
            or any(part in {".", "..", ""} for part in directory.split("/"))
        ):
            raise AssertionError(f"non-canonical plan directory {directory!r}")
        manifest = (ROOT / directory / "Cargo.toml").resolve()
        entries.append(
            {
                "tier": int(tier),
                "name": name,
                "version": version,
                "directory": directory,
                "manifest": str(manifest),
                "local": True,
            }
        )
    expected_records = [
        (
            entry["tier"],
            entry["name"],
            entry["version"],
            pathlib.Path(entry["manifest"]).parent.relative_to(ROOT).as_posix(),
        )
        for entry in expected
    ]
    actual_records = [
        (entry["tier"], entry["name"], entry["version"], entry["directory"])
        for entry in entries
    ]
    if actual_records != expected_records:
        raise AssertionError("plan file does not match the validated Cargo plan")
    return entries, hashlib.sha256(data).hexdigest()


def read_plan_file(metadata, path):
    entries, _ = read_plan_file_with_digest(metadata, path)
    return entries


def run_publish_preflight(metadata, plan_file=None):
    errors = external_blocker_errors(metadata)
    if plan_file:
        entries, digest = read_plan_file_with_digest(metadata, plan_file)
        print(f"plan_sha256={digest}")
    else:
        entries = publish_plan(metadata)
    for entry in entries:
        try:
            body = fetch_index(entry["name"])
            entry["state"] = (
                "missing"
                if body is None
                else index_state(body, entry["version"], entry["name"])
            )
        except Exception as error:  # noqa: BLE001 - surface the index failure
            errors.append(
                f"{entry['name']}: sparse index query/parse failed: {error}"
            )
            entry["state"] = "error"

    plan_errors, writes = evaluate_plan(entries, external_errors=errors)

    print("Scheduled publication state (crate, version, index state):")
    for entry in entries:
        print(
            f"  tier {entry['tier']}: {entry['name']} {entry['version']} "
            f"-> {entry['state']}"
        )

    if plan_errors:
        print("\nPublication preflight failed before any registry write:")
        for error in plan_errors:
            print(f"  - {error}")
        return 1

    print("\nPublication preflight passed; write list:")
    for entry in writes:
        print(f"  tier {entry['tier']}: {entry['name']} {entry['version']}")
    return 0


def crates_publish_requested(publish_crates_input, ref):
    """Match the workflow's crates.io condition for dispatch and tag runs."""
    return publish_crates_input or ref.startswith("refs/tags/v")


def step_lines(job_text, step_name):
    for body in step_bodies(job_text):
        if f"- name: {step_name}" in body:
            return body.splitlines()
    return None


def step_condition(job_text, step_name):
    body = step_lines(job_text, step_name)
    if body is None:
        return None
    for candidate in body:
        if re.match(r'^        ["\']?if["\']?\s*:', candidate):
            return candidate.strip()
        if re.match(r'^      - ["\']?if["\']?\s*:', candidate):
            return candidate.strip().removeprefix("- ")
    return None


def job_condition(job_text):
    for line in job_text.splitlines():
        if re.match(r'^    ["\']?if["\']?\s*:', line):
            return line.strip()
    return None


def step_run_values(step):
    values = []
    for line in step:
        first_field = re.match(r'^      - ["\']?run["\']?\s*:', line)
        if not re.match(r'^        ["\']?run["\']?\s*:', line) and not first_field:
            continue
        stripped = line.strip()
        if first_field:
            stripped = stripped.removeprefix("- ")
        value = re.sub(r'^(?:- )?["\']?run["\']?\s*:', "", stripped).strip()
        if value in {"|", "|-", "|+", ">", ">-", ">+"}:
            continue
        if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
            value = value[1:-1]
        values.append(value)
    return values


def publish_condition_errors(text):
    errors = []
    if "pip install --user" in text:
        errors.append("publish.yml must use an isolated validation venv, not pip --user")
    if '--target "$RUNNER_TEMP/amari-verify-python"' not in text:
        errors.append("publish.yml must provision an isolated validation target directory")
    if "PYTHONPATH=$RUNNER_TEMP/amari-verify-python" not in text:
        errors.append("publish.yml must expose the isolated validation target through PYTHONPATH")
    if 'rm -rf "$RUNNER_TEMP/amari-verify-python"' not in text:
        errors.append("publish.yml must remove stale validation targets before provisioning")
    if 'sys.exit(0 if yaml.__version__ == "6.0.3" else 1)' not in text:
        errors.append("publish.yml must exit nonzero for an incorrect PyYAML version")
    if "PyYAML==6.0.3" not in text:
        errors.append("publish.yml must pin PyYAML 6.0.3")
    if "--max-time \"$max_time\"" not in text:
        errors.append("sparse-index curl must bound each request by max_time")
    if 'index_state "$crate" "$version" "$remaining"' not in text:
        errors.append("index polling must pass the remaining deadline to curl")
    if text.count("remaining=$((deadline - SECONDS))") < 3:
        errors.append("index polling must recheck the deadline after lookup")
    if 'sleep "$remaining"' not in text:
        errors.append("index polling must cap sleep to the remaining deadline")
    if 'if ! test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"; then' not in text:
        errors.append("publication must reject a digest mismatch with an explicit branch")
    if "Plan digest mismatch" not in text:
        errors.append("publication must exit nonzero on digest mismatch")
    if not re.search(r"Plan digest mismatch.*\n\s*exit 1", text):
        errors.append("digest mismatch must terminate with exit 1")
    digest_check = 'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"'
    plan_loop = "while IFS=$'\\t' read -r tier crate version dir; do"
    if digest_check in text and plan_loop in text and (
        text.index(digest_check) > text.index(plan_loop)
    ):
        errors.append("digest verification must precede index and Cargo calls")
    if 'plan_sha256: ${{ steps.plan.outputs.plan_sha256 }}' not in text:
        errors.append("validate must expose the preflighted plan SHA-256")
    if 'EXPECTED_PLAN_SHA256="${{ needs.validate.outputs.plan_sha256 }}"' not in text:
        errors.append("publish-crates must consume the validate plan SHA-256")
    if "rewrite_plan_sha256" in text:
        errors.append("publication output key must be exactly plan_sha256")
    if 'ACTUAL_PLAN_SHA256=$(sha256sum "$PLAN_FILE" | awk \'{print $1}\')' not in text:
        errors.append("publish-crates must hash the downloaded plan bytes")
    if re.search(r"EXPECTED_PLAN_SHA256=\"\$ACTUAL_PLAN_SHA256\"", text):
        errors.append("publication must not assign the actual digest to the expected digest")
    if 'id: plan' not in text:
        errors.append("preflight step must identify its plan output")
    if "python3 scripts/verify-rewrite-release.py --emit-plan" not in text:
        errors.append("publication must consume the emitted Cargo plan")
    if "while IFS=$'\\t' read -r tier crate version dir; do" not in text:
        errors.append("publication must iterate the emitted plan records")
    if not re.search(r'(?m)^\s*done < "\$PLAN_FILE"\s*$', text):
        errors.append("publication must read only the validated plan file")
    if "actions/download-artifact@v7" not in text:
        errors.append("publish-crates must download the validated plan artifact")
    if 'PLAN_FILE="$RUNNER_TEMP/rewrite-plan.tsv"' not in text or 'test -s "$PLAN_FILE"' not in text:
        errors.append("publish-crates must require the downloaded plan artifact")
    if 'STATE=$(index_state "$crate" "$version")' not in text:
        errors.append("index polling must use the plan crate and version")
    if '(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish' not in text:
        errors.append("Cargo publication must use the plan directory")
    if not re.search(
        r'(?m)^\s*\(cd "\$\{GITHUB_WORKSPACE\}/\$dir" && cargo publish --dry-run --allow-dirty\) \|\| exit 1\s*$',
        text,
    ):
        errors.append("dry-run must be an unguarded required command ending in exit 1")
    if "GITHUB_REF_TYPE" in text:
        errors.append("dry-run must not be conditional on the ref type")
    if text.count('(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --allow-dirty)') != 1:
        errors.append("publication must write exactly the plan directory")
    dry_run = text.find('(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty)')
    write = text.find('(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --allow-dirty)')
    if dry_run >= 0 and write >= 0 and dry_run > write:
        errors.append("publication must dry-run before writing")
    for line in text.splitlines():
        match = re.search(r"\)\s*(?:\|\||&&|;|&)\s*(.+)$", line)
        if "cargo publish" in line and match and not match.group(1).strip().startswith("exit 1"):
            errors.append(f"Cargo publication must not be guarded: {line.strip()}")
    if re.search(r"(?m)^\s*(?:crate|version|dir)\s*=", text):
        errors.append("publication must not reassign plan crate/version/dir values")
    if re.search(r"(?m)^\s*tier\s*(?:\+?=)", text):
        errors.append("publication must not mutate tier contents during iteration")
    if re.search(r"(?m)^\s*read\b[^;\n]*\btier\b", text):
        errors.append("publication must not replace tier contents through read")
    if 'grep "^version"' in text:
        errors.append("publication must not resolve versions with a manifest grep")
    if "|| true" in text:
        errors.append("publication commands must not mask preflight or digest failures")
    if 'PLAN_OUTPUT=$(mktemp)' not in text or "grep '^plan_sha256='" not in text:
        errors.append("publication must use the named digest of the preflighted plan bytes")
    if 'if ! python3 scripts/verify-rewrite-release.py --publish-preflight' not in text:
        errors.append("publication must fail the step when preflight fails")
    if not re.search(
        r'cat "\$PLAN_OUTPUT" >&2\n\s*exit 1', text
    ):
        errors.append("publication must exit nonzero on preflight failure")
    if re.search(r"\|\|\s*(?::|true)(?=\s|$)", text):
        errors.append("publication commands must not mask preflight or digest failures")
    for line in text.splitlines():
        stripped = line.strip()
        if re.match(r"set(?:\s|$)", stripped) and stripped != "set -euo pipefail":
            errors.append(f"publication must not change shell failure policy: {stripped}")
    if yaml is None:
        errors.append("PyYAML 6.0.3 is required for publish-gate validation")
        return errors
    try:
        document = parse_yaml(text)
        jobs = document["jobs"]
    except Exception as error:  # noqa: BLE001 - YAML diagnostics vary
        errors.append(f"publish.yml is not a parseable job mapping: {error}")
        return errors

    crates_if = (
        "${{ github.event.inputs.publish_crates == 'true' || "
        "startsWith(github.ref, 'refs/tags/v') }}"
    )
    npm_if = (
        "${{ github.event.inputs.publish_npm == 'true' || "
        "startsWith(github.ref, 'refs/tags/v') }}"
    )
    validate = jobs.get("validate")
    if not isinstance(validate, dict):
        errors.append("publish workflow is missing validate")
    else:
        if "continue-on-error" in validate:
            errors.append("validate must not use job-level continue-on-error")
        if validate.get("outputs") != {
            "plan_sha256": "${{ steps.plan.outputs.plan_sha256 }}"
        }:
            errors.append("validate outputs must contain exactly plan_sha256")
        steps = validate.get("steps", [])
        step = next(
            (
                candidate
                for candidate in steps
                if isinstance(candidate, dict)
                and candidate.get("name") == "Verify rewrite publication readiness"
            ),
            None,
        )
        if step is None:
            errors.append("validate is missing the strict preflight step")
        else:
            install = next(
                (
                    candidate
                    for candidate in steps
                    if candidate.get("name") == "Install YAML validation dependency"
                ),
                None,
            )
            if not isinstance(install, dict):
                errors.append("validate is missing YAML provisioning")
            else:
                if "if" in install:
                    errors.append("publish YAML provisioning must be unconditional")
                provisioning_run = install.get("run", "")
                if (
                    "<<" in provisioning_run
                    or "python3 -m pip install" not in provisioning_run
                    or "PYTHONPATH=$RUNNER_TEMP/amari-verify-python" not in provisioning_run
                    or not re.search(
                        r'(?m)^\s*echo "PYTHONPATH=\$RUNNER_TEMP/amari-verify-python" >> "\$GITHUB_ENV"\s*$',
                        provisioning_run,
                    )
                    or 'if ! PYTHONPATH="$RUNNER_TEMP/amari-verify-python" python3 -c' not in provisioning_run
            or provisioning_run.find("sys.exit(0 if") < 0 or provisioning_run.index("sys.exit(0 if") > provisioning_run.index('echo "PYTHONPATH=')
                ):
                    errors.append("publish YAML provisioning must execute installation and export PYTHONPATH")
                if "continue-on-error" in install:
                    errors.append("publish YAML provisioning must not use continue-on-error")
                for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                    if install.get("env", {}).get(variable) != "":
                        errors.append(f"publish provisioning {variable} must be explicitly empty")
                install_shell = (
                    install.get("shell")
                    or validate.get("defaults", {}).get("run", {}).get("shell")
                    or document.get("defaults", {}).get("run", {}).get("shell")
                )
                if install_shell is not None and install_shell != "bash":
                    errors.append("publish YAML provisioning must use bash")
                if steps.index(install) > steps.index(step):
                    errors.append("publish YAML provisioning must precede preflight")
            if step.get("if") != crates_if:
                errors.append("preflight condition does not match the crates.io predicate")
            if step.get("id") != "plan":
                errors.append("preflight step must have id `plan`")
            run = step.get("run", "")
            expected_command = (
                "python3 scripts/verify-rewrite-release.py --publish-preflight "
                '--plan-file "$RUNNER_TEMP/rewrite-plan.tsv"'
            )
            if expected_command not in run or (
                "PLAN_OUTPUT=$(mktemp)" not in run or "grep '^plan_sha256='" not in run
            ):
                errors.append("preflight must validate and hash the exact uploaded plan file")
            effective_shell = (
                step.get("shell")
                or validate.get("defaults", {}).get("run", {}).get("shell")
                or document.get("defaults", {}).get("run", {}).get("shell")
            )
            if effective_shell is not None and effective_shell != "bash":
                errors.append(f"preflight must use bash, not {effective_shell!r}")
            environment = step.get("env", {})
            if environment.get("PYTHONPATH") != "${{ runner.temp }}/amari-verify-python":
                errors.append("preflight must use the provisioned PYTHONPATH")
            for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                if environment.get(variable) not in ("", None):
                    errors.append(f"preflight {variable} must be empty")
            if "continue-on-error" in step:
                errors.append("preflight must not use continue-on-error")

        emit_step = next(
            (candidate for candidate in steps if candidate.get("name") == "Emit validated rewrite publication plan"),
            None,
        )
        upload_step = next(
            (candidate for candidate in steps if candidate.get("name") == "Upload rewrite publication plan"),
            None,
        )
        if not isinstance(emit_step, dict) or emit_step.get("run") != (
            'python3 scripts/verify-rewrite-release.py --emit-plan > "$RUNNER_TEMP/rewrite-plan.tsv"'
        ):
            errors.append("validate must emit the plan to the uploaded path")
        if isinstance(emit_step, dict):
            emit_shell = (
                emit_step.get("shell")
                or validate.get("defaults", {}).get("run", {}).get("shell")
                or document.get("defaults", {}).get("run", {}).get("shell")
            )
            if emit_shell is not None and emit_shell != "bash":
                errors.append("plan emission must use bash")
            if emit_step.get("env", {}).get("PYTHONPATH") != "${{ runner.temp }}/amari-verify-python":
                errors.append("plan emission must use the provisioned PYTHONPATH")
            emit_environment = emit_step.get("env", {})
            for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                if emit_environment.get(variable) != "":
                    errors.append(f"plan emission {variable} must be explicitly empty")
        if not isinstance(upload_step, dict):
            errors.append("validate is missing the plan upload step")
        else:
            if upload_step.get("uses") != "actions/upload-artifact@v7":
                errors.append("plan upload must use actions/upload-artifact@v7")
            upload_with = upload_step.get("with", {})
            if upload_with.get("name") != "rewrite-publication-plan":
                errors.append("plan upload name is incorrect")
            if upload_with.get("path") != "${{ runner.temp }}/rewrite-plan.tsv":
                errors.append("plan upload path is incorrect")
            if upload_with.get("if-no-files-found") != "error":
                errors.append("plan upload must fail when no plan exists")
        if isinstance(emit_step, dict) and isinstance(upload_step, dict):
            if not steps.index(emit_step) < steps.index(step) < steps.index(upload_step):
                errors.append("validate must emit, preflight, then upload the same plan")
            if isinstance(install, dict) and steps.index(install) > steps.index(emit_step):
                errors.append("YAML provisioning must precede plan emission")
        for plan_step in (emit_step, upload_step):
            if isinstance(plan_step, dict):
                if plan_step.get("if") != crates_if:
                    errors.append("plan emit/upload must use the crates.io predicate")
                if "continue-on-error" in plan_step:
                    errors.append("plan emit/upload must not use continue-on-error")

    for name in ("publish-crates", "build-wasm", "publish-npm"):
        job = jobs.get(name)
        if not isinstance(job, dict):
            errors.append(f"publish workflow is missing {name}")
            continue
        if job.get("needs") != "validate":
            errors.append(f"{name} must depend on validate")
        if "continue-on-error" in job:
            errors.append(f"{name} must not use continue-on-error")
        expected = crates_if if name == "publish-crates" else npm_if
        if job.get("if") != expected:
            errors.append(f"{name} condition does not match its publication predicate")
        if name == "publish-crates":
            steps = job.get("steps", [])
            download = next(
                (
                    candidate
                    for candidate in steps
                    if candidate.get("name") == "Download validated rewrite publication plan"
                ),
                None,
            )
            if not isinstance(download, dict):
                errors.append("publish-crates is missing the plan download step")
            else:
                if download.get("uses") != "actions/download-artifact@v7":
                    errors.append("plan download must use actions/download-artifact@v7")
                download_with = download.get("with", {})
                if download_with.get("name") != "rewrite-publication-plan":
                    errors.append("plan download name is incorrect")
                if download_with.get("path") != "${{ runner.temp }}":
                    errors.append("plan download path is incorrect")
                if "continue-on-error" in download:
                    errors.append("plan download must not use continue-on-error")
                if "if" in download:
                    errors.append("plan download must inherit the job's crates.io predicate")
                publish_step = next(
                    (candidate for candidate in steps if candidate.get("name") == "Publish crates to crates.io"),
                    None,
                )
                if not isinstance(publish_step, dict) or steps.index(download) > steps.index(publish_step):
                    errors.append("plan download must precede the publish step")
                if isinstance(publish_step, dict) and "if" in publish_step:
                    errors.append("publish step must inherit the job's crates.io predicate")
                if isinstance(publish_step, dict) and "continue-on-error" in publish_step:
                    errors.append("publish step must not use continue-on-error")
                if isinstance(publish_step, dict):
                    publish_shell = (
                        publish_step.get("shell")
                        or job.get("defaults", {}).get("run", {}).get("shell")
                        or document.get("defaults", {}).get("run", {}).get("shell")
                    )
                    if publish_shell is not None and publish_shell != "bash":
                        errors.append("publication must use bash")
                    publish_environment = publish_step.get("env", {})
                    for variable in ("SHELLOPTS", "BASH_ENV", "ENV"):
                        if publish_environment.get(variable) != "":
                            errors.append(f"publication {variable} must be explicitly empty")
    return errors


def publish_condition_self_test(text=None):
    errors = publish_condition_errors(text or PUBLISH.read_text())
    if errors:
        raise AssertionError("self-test: publish conditions:\n- " + "\n- ".join(errors))
    if crates_publish_requested(False, "refs/heads/master"):
        raise AssertionError("self-test: branch npm-only recovery enables crates.io")
    if not crates_publish_requested(True, "refs/heads/master"):
        raise AssertionError("self-test: branch crates.io dispatch was skipped")
    if not crates_publish_requested(False, "refs/tags/v0.25.0"):
        raise AssertionError("self-test: tag ref did not enable crates.io")
    if crates_publish_requested(False, "refs/heads/v0.25.0"):
        raise AssertionError("self-test: branch named v0.25.0 was treated as a tag")


# ---------------------------------------------------------------------------
# Self-test
# ---------------------------------------------------------------------------
def expect_ci_rejected(text, label):
    errors = validate_ci(text)
    if not errors:
        raise AssertionError(f"self-test: {label} was accepted")


def fake_external_metadata(dependency):
    return {
        "workspace_members": ["amari-rewrite 0.25.0"],
        "packages": [
            {
                "id": "amari-rewrite 0.25.0",
                "name": "amari-rewrite",
                "version": "0.25.0",
                "source": None,
                "manifest_path": str(ROOT / "amari-rewrite/Cargo.toml"),
                "dependencies": [dependency],
            }
        ],
    }


def index_self_test():
    assert index_state('{"vers":"1.0.0","yanked":false}\n', "1.0.0") == "active"
    assert index_state('{"vers":"1.0.0","yanked":true}\n', "1.0.0") == "yanked"
    assert index_state('{"vers":"0.9.0","yanked":false}\n', "1.0.0") == "missing"
    bound = '{"name":"amari-z3","vers":"0.20.2","yanked":false,"cksum":"0000000000000000000000000000000000000000000000000000000000000000","deps":[],"features":{}}\n'
    assert index_state(bound, "0.20.2", "amari-z3") == "active"
    if valid_cargo_target("cfg(!)") or valid_registry_url("https://?query"):
        raise AssertionError("self-test: invalid target/registry was accepted")
    if not valid_cargo_target("cfg(any(unix, windows))"):
        raise AssertionError("self-test: valid cfg expression was rejected")
    if not valid_cargo_target('cfg(os = "linux")'):
        raise AssertionError("self-test: valid keyed cfg was rejected")
    if not valid_cargo_target('cfg(all(unix, target_os = "linux"))'):
        raise AssertionError("self-test: nested keyed cfg was rejected")
    if not valid_cargo_target('cfg(target_feature = "crt-static")'):
        raise AssertionError("self-test: hyphenated cfg value was rejected")
    if not valid_cargo_target('cfg(target_env = "a/b")'):
        raise AssertionError("self-test: slashed cfg value was rejected")
    if not valid_cargo_target('cfg(target_env = "a=b")'):
        raise AssertionError("self-test: equals-in-quotes cfg value was rejected")
    if not valid_cargo_target('cfg(feature = "a,b")'):
        raise AssertionError("self-test: quoted comma was rejected")
    if valid_cargo_target("cfg(all(unix, not(unix, windows)))"):
        raise AssertionError("self-test: nested not arity was accepted")
    if not valid_cargo_target("cfg(any())"):
        raise AssertionError("self-test: empty any predicate was rejected")
    if not valid_cargo_target("cfg(any(unix,))"):
        raise AssertionError("self-test: trailing-comma any predicate was rejected")
    if not valid_cargo_target("cfg(any (unix))"):
        raise AssertionError("self-test: spaced any predicate was rejected")
    if not valid_cargo_target("cfg(r#unix)"):
        raise AssertionError("self-test: raw cfg identifier was rejected")
    if valid_cargo_target("cfg(α)") or valid_cargo_target("cfg(a١)") or valid_cargo_target("cfg(a²"):
        raise AssertionError("self-test: non-ASCII cfg input was accepted")
    if not valid_registry_url("http://0x7f.0x0.0x0.0x1"):
        raise AssertionError("self-test: valid hexadecimal octets were rejected")
    if not valid_registry_url("https://127.0.65535"):
        raise AssertionError("self-test: valid port was rejected")
    if valid_registry_url("https://repo.example.1"):
        raise AssertionError("self-test: numeric DNS TLD was accepted")
    if valid_registry_url("https://foo.1"):
        raise AssertionError("self-test: numeric DNS TLD was accepted")
    if not valid_registry_url("http://0x7f.0.0.1"):
        raise AssertionError("self-test: valid hexadecimal shorthand was rejected")
    if not valid_registry_url("http://0xffffffff"):
        raise AssertionError("self-test: valid hexadecimal IPv4 was rejected")
    if valid_registry_url("http://0x100.0.0.1"):
        raise AssertionError("self-test: out-of-range hexadecimal IPv4 was accepted")
    if valid_cargo_target("cfg(123)"):
        raise AssertionError("self-test: numeric cfg identifier was accepted")
    if not valid_registry_url("https://index.example/a%20b"):
        raise AssertionError("self-test: encoded-space path was rejected")
    if valid_registry_url("file://user@localhost/tmp/registry"):
        raise AssertionError("self-test: file userinfo was accepted")
    if not valid_cargo_target("cfg(not(any(unix, windows)))"):
        raise AssertionError("self-test: valid nested any was rejected")
    if valid_registry_url("https://foo%20bar/x"):
        raise AssertionError("self-test: encoded-space host was accepted")
    if not valid_registry_url("file://localhost/tmp/registry"):
        raise AssertionError("self-test: file authority was rejected")
    if not valid_registry_url("https://127.0.0.1./x"):
        raise AssertionError("self-test: trailing-dot IPv4 was rejected")
    if valid_cargo_target("cfg(not(unix, windows))"):
        raise AssertionError("self-test: multi-argument not predicate was accepted")
    if valid_registry_url("file://localhost:123/tmp/registry"):
        raise AssertionError("self-test: file URL authority was accepted")
    if not valid_registry_url("https://127.1/x"):
        raise AssertionError("self-test: IPv4 shorthand was rejected")
    if valid_cargo_target("cfg(unix,windows)"):
        raise AssertionError("self-test: top-level cfg list was accepted")
    if valid_registry_url("https://999.999.999.999"):
        raise AssertionError("self-test: invalid IPv4 registry was accepted")
    if not valid_registry_url("file:///tmp/registry"):
        raise AssertionError("self-test: valid file registry was rejected")
    if valid_cargo_target("cfg(unix-like)") or valid_cargo_target(
        "cfg(all(target_arch target_os))"
    ):
        raise AssertionError("self-test: invalid cfg token sequence was accepted")
    if valid_registry_url("https://example.com/%00"):
        raise AssertionError("self-test: encoded-NUL registry path was accepted")
    if valid_cargo_target("cfg(any(unix windows))"):
        raise AssertionError("self-test: missing-cfg-comma was accepted")
    if valid_registry_url("https://example%00.invalid"):
        raise AssertionError("self-test: encoded-NUL registry was accepted")
    if valid_registry_url("https://example.com:badport"):
        raise AssertionError("self-test: invalid registry port was accepted")
    if valid_cargo_target("cfg(os = linux)"):
        raise AssertionError("self-test: unquoted keyed cfg was accepted")
    if valid_registry_url("https://:443"):
        raise AssertionError("self-test: empty registry host was accepted")
    if not valid_rust_version("1") or not valid_rust_version(" 1.89 "):
        raise AssertionError("self-test: valid Rust version was rejected")
    for wrong in (
        ('{"name":"other","vers":"0.20.2","yanked":false}\n', "0.20.2"),
        ('{"name":"amari-z3","vers":"not-a-semver","yanked":false}\n', "0.20.2"),
        ('{"name":"amari-z3","vers":"0.20.2-01","yanked":false}\n', "0.20.2"),
        ('{"name":"amari-z3","vers":"1١.0.0","yanked":false}\n', "1.0.0"),
        ('{"name":"amari-z3","vers":"18446744073709551616.0.0","yanked":false}\n', "1.0.0"),
        (bound, "not-a-semver"),
    ):
        try:
            index_state(wrong[0], wrong[1], "amari-z3")
        except ValueError:
            pass
        else:
            raise AssertionError("crate/version binding failure was accepted")

    # A large streamed response with a yanked exact match early and a live
    # exact match far later must classify active: no early-exit grep.
    body = [json.dumps({"vers": "0.9.9", "yanked": True})]
    body.extend(json.dumps({"vers": f"0.0.{i}", "yanked": False}) for i in range(5000))
    body.append(json.dumps({"vers": "1.0.0", "yanked": False}))
    assert index_state("\n".join(body) + "\n", "1.0.0") == "active"
    duplicate_version = (
        '{"vers":"1.0.0","yanked":true}\n'
        '{"vers":"1.0.0","yanked":false}\n'
    )
    try:
        index_state(duplicate_version, "1.0.0")
    except ValueError:
        pass
    else:
        raise AssertionError("duplicate index version was accepted")
    try:
        index_state('{"vers":', "1.0.0")
    except json.JSONDecodeError:
        pass
    else:
        raise AssertionError("malformed sparse-index JSON was accepted")
    for invalid in (
        "",
        "   \n\t",
        "{}",
        '{"vers":"1.0.0"}',
        '{"vers":1,"yanked":false}',
        '{"vers":"1.0.0","yanked":null}',
        "[]",
        '{"name":"amari-z3","vers":"1.0.0","yanked":false,"features":NaN}',
        '{"name":"amari-z3","vers":"1.0.0","yanked":false}\u2028{"name":"amari-z3","vers":"1.0.0","yanked":false}',
        '\u00a0{"name":"amari-z3","vers":"1.0.0","yanked":false}',
        '\u00a0',
    ):
        try:
            index_state(invalid, "1.0.0")
        except (ValueError, json.JSONDecodeError):
            pass
        else:
            raise AssertionError(f"invalid sparse-index row was accepted: {invalid}")


def preflight_self_test():
    # Local provider that is missing from the registry is exempt (its earlier
    # tier publishes it).
    errors, writes = evaluate_plan(
        [
            {
                "tier": 1,
                "name": "amari-z3-sys",
                "version": "0.11.0",
                "local": True,
                "state": "missing",
            }
        ]
    )
    assert not errors, errors
    assert writes and writes[0]["name"] == "amari-z3-sys"

    # A yanked local provider is not exempt.
    errors, writes = evaluate_plan(
        [
            {
                "tier": 1,
                "name": "amari-z3-sys",
                "version": "0.11.0",
                "local": True,
                "state": "yanked",
            }
        ]
    )
    assert errors, "yanked local provider must be rejected"
    assert writes == []

    # Both external blocker classes: unversioned Git source and an
    # unavailable versioned registry requirement.
    unversioned = {
        "name": "katakuri",
        "req": "*",
        "kind": None,
        "source": f"git+https://example.invalid/Katakuri.git?rev={KATAKURI_REV}",
    }
    errors = external_blocker_errors(fake_external_metadata(unversioned))
    assert errors and "unversioned external Git dependency" in errors[0], errors

    unavailable = {
        "name": "borsalino-tensor",
        "req": "^0.1.0",
        "kind": None,
        "source": "git+https://example.invalid/Borsalino.git?branch=develop",
    }
    errors = external_blocker_errors(
        fake_external_metadata(unavailable), fetch=lambda name: None
    )
    assert errors and "missing" in errors[0], errors

    errors = external_blocker_errors(
        fake_external_metadata(unavailable), fetch=lambda name: ""
    )
    assert errors and "no records" in errors[0], errors

    # Versioned Katakuri metadata is not a way around the missing optimizer.
    versioned = copy.deepcopy(unversioned)
    versioned["req"] = "^0.2.0"
    errors = external_blocker_errors(
        fake_external_metadata(versioned),
        fetch=lambda name: '{"vers":"0.2.0","yanked":false}\n',
    )
    assert errors and "optimizer-capable" in errors[0], errors

    # A tier-1 missing/tier-2 yanked plan must produce errors and no writes.
    errors, writes = evaluate_plan(
        [
            {
                "tier": 1,
                "name": "amari-core",
                "version": "0.25.0",
                "local": True,
                "state": "missing",
            },
            {
                "tier": 2,
                "name": "amari-tropical",
                "version": "0.25.0",
                "local": True,
                "state": "yanked",
            },
        ]
    )
    assert errors, "tier-2 yanked crate must be rejected"
    assert writes == [], "a failing preflight must leave the write list empty"


def version_failure_self_test():
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary)
        bin_dir = root / "bin"
        bin_dir.mkdir()
        launcher = bin_dir / "python3"
        launcher.write_text(
            "#!/bin/sh\n"
            "if [ \"$1\" = \"-m\" ]; then\n"
            "  target=\"$RUNNER_TEMP/amari-verify-python\"\n"
            "  while [ \"$#\" -gt 0 ]; do\n"
            "    if [ \"$1\" = \"--target\" ]; then target=\"$2\"; shift 2; continue; fi\n"
            "    shift\n"
            "  done\n"
            "  mkdir -p \"$target/yaml\" \"$RUNNER_TEMP/amari-verify-python/yaml\"\n"            "  requested=\"$*\"\n"
            "  case \"$requested\" in\n"
            "    *PyYAML==*) pin=\"${requested#*PyYAML==}\"; pin=\"${pin%% *}\" ;;\n"
            "    *) pin=\"$AMARI_FAKE_YAML_VERSION\" ;;\n"
            "  esac\n"
            "  if [ \"$AMARI_FAKE_YAML_VERSION\" = \"6.0.2\" ]; then\n"
            "    pin=\"$AMARI_FAKE_YAML_VERSION\"\n"
            "  fi\n"
            "  echo \"__version__ = '$pin'\" > \"$target/yaml/__init__.py\"\n"
            "  echo \"__version__ = '$pin'\" > \"$RUNNER_TEMP/amari-verify-python/yaml/__init__.py\"\n"
            "  exit 0\n"
            "fi\n"
            f"exec {sys.executable} \"$@\"\n"
        )
        launcher.chmod(0o755)

        for workflow in (CI, PUBLISH):
            document = parse_yaml(workflow.read_text())
            jobs = document["jobs"]
            job = jobs["test-native"] if workflow == CI else jobs["validate"]
            install = next(
                step for step in job["steps"] if step.get("name") == "Install YAML validation dependency"
            )
            run = install["run"]
            for version in ("6.0.2", "6.0.3"):
                env_file = root / f"{workflow.stem}-{version}-github-env"
                env = dict(
                    os.environ,
                    RUNNER_TEMP=temporary,
                    GITHUB_ENV=str(env_file),
                    AMARI_FAKE_YAML_VERSION=version,
                    PATH=f"{bin_dir}:{os.environ['PATH']}",
                )
                result = subprocess.run(["bash", "-c", run], env=env, check=False)
                contents = env_file.read_text() if env_file.exists() else ""
                if version == "6.0.2":
                    if result.returncode == 0 or "PYTHONPATH=" in contents:
                        raise AssertionError(
                            f"self-test: {workflow.name} allowed a wrong-version export"
                        )
                elif result.returncode != 0 or "PYTHONPATH=" not in contents:
                    raise AssertionError(
                        f"self-test: {workflow.name} did not export the correct version"
                    )
            changed_run = run.replace("PyYAML==6.0.3", "PyYAML==6.0.2")
            env["AMARI_FAKE_YAML_VERSION"] = "6.0.2"
            env_file.write_text("")
            changed = subprocess.run(["bash", "-c", changed_run], env=env, check=False)
            contents = env_file.read_text() if env_file.exists() else ""
            if changed.returncode == 0 or "PYTHONPATH=" in contents:
                raise AssertionError(
                    f"self-test: {workflow.name} accepted an incorrect pin"
                )
            changed_target = run.replace(
                '--target "$RUNNER_TEMP/amari-verify-python"', "--target /tmp/other"
            )
            env_file.write_text("")
            changed = subprocess.run(["bash", "-c", changed_target], env=env, check=False)
            contents = env_file.read_text() if env_file.exists() else ""
            if changed.returncode == 0 or "PYTHONPATH=" in contents:
                raise AssertionError(
                    f"self-test: {workflow.name} accepted an overriding pip target"
                )


def run_self_test():
    if not __debug__:
        raise SystemExit("self-test must run without PYTHONOPTIMIZE")
    yaml_errors = validate_yaml_documents()
    if yaml_errors:
        raise AssertionError("self-test: invalid real YAML:\n- " + "\n- ".join(yaml_errors))
    real = CI.read_text()
    errors = validate_ci(real)
    if errors:
        raise AssertionError(
            "self-test: the real ci.yml is invalid:\n- " + "\n- ".join(errors)
        )

    omitted = real.replace(
        "          run_smt_row no-default-smt cargo test -p amari-rewrite --no-default-features --features smt\n",
        "",
    )
    expect_ci_rejected(omitted, "an omitted no-default SMT row")

    injected_smt = real.replace(
        "          cargo test -p amari-rewrite --features completion\n",
        "          cargo test -p amari-rewrite --features completion\n"
        "          cargo test -p amari-rewrite --features smt\n",
    )
    expect_ci_rejected(injected_smt, "an SMT command injected into rewrite-features")

    injected_third_job = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: |\n"
        "          cargo test --workspace --exclude amari-discovery --features high-precision\n"
        "          cargo test -p amari-rewrite --all-features\n",
    )
    expect_ci_rejected(
        injected_third_job, "an aggregate Z3 command injected into a third CI job"
    )

    injected_scalar = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n"
        "        run: cargo test -p amari-rewrite --all-features\n",
    )
    expect_ci_rejected(injected_scalar, "a scalar-run third-job Z3 command")

    injected_workspace = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo check --workspace --all-features\n",
    )
    expect_ci_rejected(injected_workspace, "a third-job workspace all-features check")

    injected_quoted = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: 'cargo check --workspace --all-features'\n",
    )
    expect_ci_rejected(injected_quoted, "a quoted third-job workspace check")

    injected_continued = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: |\n"
        "          cargo check --workspace \\\n"
        "            --all-features\n",
    )
    expect_ci_rejected(injected_continued, "a continued third-job workspace check")

    injected_folded = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: >\n"
        "          cargo check --workspace\n"
        "          --all-features\n",
    )
    expect_ci_rejected(injected_folded, "a folded third-job workspace check")

    injected_package_feature = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo test -p amari-rewrite --features amari-rewrite/smt\n",
    )
    expect_ci_rejected(injected_package_feature, "a package-qualified SMT feature")

    injected_short_feature = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo test -p amari-rewrite -F smt\n",
    )
    expect_ci_rejected(injected_short_feature, "a short SMT feature flag")

    injected_space_features = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: 'cargo test -p amari-rewrite --features \"std smt\"'\n",
    )
    expect_ci_rejected(injected_space_features, "space-separated SMT features")

    injected_repeated_features = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo test -p amari-rewrite --features std --features smt\n",
    )
    expect_ci_rejected(injected_repeated_features, "repeated feature flags")

    injected_equals_short = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cargo test -p amari-rewrite -F=smt\n",
    )
    expect_ci_rejected(injected_equals_short, "an equals-form short SMT flag")

    injected_env_prefix = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: CARGO_TARGET_DIR=target cargo test -p amari-rewrite --features smt\n",
    )
    expect_ci_rejected(injected_env_prefix, "an environment-prefixed SMT command")

    injected_chained = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: cd amari-rewrite && cargo test --features smt\n",
    )
    expect_ci_rejected(injected_chained, "a chained SMT command")

    guarded_row = real.replace(
        "          cargo test -p amari-rewrite --features completion\n",
        "          cargo test -p amari-rewrite --features completion || true\n",
        1,
    )
    expect_ci_rejected(guarded_row, "a guarded required Cargo row")

    and_guarded_row = real.replace(
        "          cargo test -p amari-rewrite --features completion\n",
        "          cargo test -p amari-rewrite --features completion && echo passed\n",
        1,
    )
    expect_ci_rejected(and_guarded_row, "an AND-guarded required Cargo row")

    background_row = real.replace(
        "          cargo test -p amari-rewrite --features completion\n",
        "          cargo test -p amari-rewrite --features completion &\n          wait\n",
        1,
    )
    expect_ci_rejected(background_row, "a background required Cargo row")

    conditional_row = real.replace(
        "          cargo test -p amari-rewrite --features completion\n",
        "          if\n"
        "            cargo test -p amari-rewrite --features completion\n"
        "          then\n"
        "            echo conditional\n"
        "          fi\n",
        1,
    )
    expect_ci_rejected(conditional_row, "a conditional required Cargo row")

    uncalled_function = real.replace(
        "      - name: Run rewrite feature matrix\n        run: |\n",
        "      - name: Run rewrite feature matrix\n        run: |\n"
        "          matrix() {\n",
        1,
    ).replace(
        "          cargo test -p amari-rewrite --features completion,neural,network,holographic-guidance\n",
        "          cargo test -p amari-rewrite --features completion,neural,network,holographic-guidance\n"
        "          }\n",
        1,
    )
    expect_ci_rejected(uncalled_function, "an uncalled function containing required rows")

    path_cargo = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: \"$HOME/.cargo/bin/cargo\" test -p amari-rewrite --features smt\n",
    )
    expect_ci_rejected(path_cargo, "a path-qualified SMT Cargo command")

    job_soft_failure = real.replace(
        "  rewrite-features:\n", "  rewrite-features:\n    continue-on-error: true\n", 1
    )
    expect_ci_rejected(job_soft_failure, "a rewrite job with soft failure")

    extra_job = real.replace(
        "  msrv:\n",
        "  smt-smoke: # independent smoke test\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
        "      - run: cargo check -p amari-rewrite --features smt\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(extra_job, "a commented third SMT job")

    folded_third = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: >-\n"
        "          cargo test -p amari-rewrite --features smt\n",
        1,
    )
    expect_ci_rejected(folded_third, "a folded third-job SMT command")

    quoted_folded = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        - \"run\": >-\n"
        "          cargo test -p amari-rewrite --features smt\n",
        1,
    )
    expect_ci_rejected(quoted_folded, "a quoted folded run key")

    indented_folded = real.replace(
        "        run: cargo test --workspace --exclude amari-discovery --features high-precision\n",
        "        run: >2-\n"
        "          cargo test -p amari-rewrite --features smt\n",
        1,
    )
    expect_ci_rejected(indented_folded, "an indentation-indicator folded run")

    quoted_job = real.replace(
        "  msrv:\n",
        "  \"smt-smoke\":\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
        "      - run: cargo check -p amari-rewrite --features smt\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(quoted_job, "a quoted third SMT job")

    provider_build = real.replace(
        "  msrv:\n",
        "  provider-build:\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
        "      - run: cargo build --manifest-path vendor/z3-sys/Cargo.toml --features vendored\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(provider_build, "a direct provider build job")

    provider_workdir = real.replace(
        "  msrv:\n",
        "  provider-workdir:\n"
        "    runs-on: ubuntu-latest\n"
        "    steps:\n"
        "      - working-directory: ./vendor/z3\n"
        "        run: cargo test --features vendored\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(provider_workdir, "a provider working-directory job")

    provider_defaults = real.replace(
        "  msrv:\n",
        "  provider-defaults:\n"
        "    defaults:\n"
        "      run:\n"
        "        working-directory: vendor/z3\n"
        "    steps:\n"
        "      - run: cargo test --features vendored\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(provider_defaults, "a provider defaults working-directory job")

    flow_job = real.replace(
        "  msrv:\n",
        "  smt-flow: {runs-on: ubuntu-latest, steps: [{run: \"cargo build -p amari-rewrite --features smt\"}]}\n\n"
        "  msrv:\n",
        1,
    )
    expect_ci_rejected(flow_job, "a flow-style SMT job")

    flow_start = real.index("  rewrite-features:\n")
    flow_end = real.index("  msrv:\n", flow_start)
    empty_flow = (
        real[:flow_start]
        + "  rewrite-features: {runs-on: ubuntu-latest, steps: []}\n\n"
        + real[flow_end:]
    )
    expect_ci_rejected(empty_flow, "a flow rewrite job with no required rows")

    disabled_errexit = real.replace(
        "          set -euo pipefail\n          cargo test -p amari-rewrite\n",
        "          set -euo pipefail\n          set +e\n"
        "          cargo test -p amari-rewrite\n",
        1,
    )
    expect_ci_rejected(disabled_errexit, "disabled fail-fast behavior")

    disabled_errexit_long = real.replace(
        "          set -euo pipefail\n          cargo test -p amari-rewrite\n",
        "          set -euo pipefail\n          set +o errexit\n"
        "          cargo test -p amari-rewrite\n",
        1,
    )
    expect_ci_rejected(disabled_errexit_long, "long-form disabled errexit")

    masked_helper = real.replace('return "$status"', "return 0", 1)
    expect_ci_rejected(masked_helper, "a helper that masks row failures")

    guarded_helper = real.replace('if "$@"; then', 'if "$@" || true; then', 1)
    expect_ci_rejected(guarded_helper, "a helper with a guarded Cargo call")

    duplicate_status = real.replace("status=$?", "status=$?\n            status=$?", 1)
    expect_ci_rejected(duplicate_status, "a duplicated status capture")

    logged_status = real.replace(
        "status=$?", "echo logging\n            status=$?", 1
    )
    expect_ci_rejected(logged_status, "logging before status capture")

    disabled_step = real.replace(
        "      - name: Run rewrite feature matrix\n        run: |\n",
        "      - name: Run rewrite feature matrix\n"
        "        if: ${{ false }}\n"
        "        run: |\n",
        1,
    )
    expect_ci_rejected(disabled_step, "a disabled required rewrite step")

    disabled_step_first = real.replace(
        "      - name: Run rewrite feature matrix\n",
        "      - if: ${{ false }}\n        name: Run rewrite feature matrix\n",
        1,
    )
    expect_ci_rejected(disabled_step_first, "a step with a leading false condition")

    no_exec_shell = real.replace(
        "      - name: Run rewrite feature matrix\n",
        "      - name: Run rewrite feature matrix\n        shell: bash -n {0}\n",
        1,
    )
    expect_ci_rejected(no_exec_shell, "a no-execute matrix shell")

    missing_shellopts = real.replace('SHELLOPTS: ""\n', "", 1)
    expect_ci_rejected(missing_shellopts, "an uncleared SHELLOPTS override")

    step_override = real.replace(
        "      - name: Run rewrite feature matrix\n",
        "      - name: Run rewrite feature matrix\n"
        "        env:\n"
        "          SHELLOPTS: noexec\n",
        1,
    )
    expect_ci_rejected(step_override, "a step-level noexec override")

    escaped_if = real.replace(
        "      - name: Run rewrite feature matrix\n",
        "      - \"\\u0069f\": false\n        name: Run rewrite feature matrix\n",
        1,
    )
    expect_ci_rejected(escaped_if, "a Unicode-escaped step condition")

    publish = PUBLISH.read_text()
    ci_user_pip = real.replace(
        '--target "$RUNNER_TEMP/amari-verify-python"',
        "python3 -m pip install --user PyYAML==6.0.3",
        1,
    )
    expect_ci_rejected(ci_user_pip, "a user-level pip install")
    publish_user_pip = publish.replace(
        '--target "$RUNNER_TEMP/amari-verify-python"',
        "python3 -m pip install --user PyYAML==6.0.3",
        1,
    )
    if not publish_condition_errors(publish_user_pip):
        raise AssertionError("self-test: publish user-level pip install was accepted")

    disabled_provisioning = real.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        if: ${{ false }}\n",
        1,
    )
    expect_ci_rejected(disabled_provisioning, "disabled YAML provisioning")

    no_exec_provisioning = real.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        shell: bash -n {0}\n",
        1,
    )
    expect_ci_rejected(no_exec_provisioning, "no-execute YAML provisioning")

    echo_verifier = real.replace(
        "        run: python3 scripts/verify-rewrite-release.py\n",
        "        run: echo python3 scripts/verify-rewrite-release.py\n",
        1,
    )
    expect_ci_rejected(echo_verifier, "an echo-only stable verifier")

    soft_provisioning = real.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        continue-on-error: true\n",
        1,
    )
    expect_ci_rejected(soft_provisioning, "continue-on-error YAML provisioning")

    advisory_version = real.replace(
        'sys.exit(0 if yaml.__version__ == "6.0.3" else 1)', "true", 1
    )
    expect_ci_rejected(advisory_version, "an advisory version probe")
    inert_provisioning = real.replace(
        '          rm -rf "$RUNNER_TEMP/amari-verify-python"',
        "          : <<'EOF'",
        1,
    )
    expect_ci_rejected(inert_provisioning, "an inert provisioning heredoc")

    redirected_export = real.replace('>> "$GITHUB_ENV"', ">> /dev/null", 1)
    expect_ci_rejected(redirected_export, "a provisioning export to /dev/null")

    wrong_export = real.replace('echo "PYTHONPATH=', 'echo "NOT_PYTHONPATH=', 1)
    expect_ci_rejected(wrong_export, "a NOT_PYTHONPATH export")

    appended_redirect = real.replace('>> "$GITHUB_ENV"', '>> "$GITHUB_ENV" >/dev/null', 1)
    expect_ci_rejected(appended_redirect, "an appended export redirect")

    empty_verifier_path = real.replace(
        "PYTHONPATH: ${{ runner.temp }}/amari-verify-python", 'PYTHONPATH: ""', 1
    )
    expect_ci_rejected(empty_verifier_path, "an empty verifier PYTHONPATH")
    soft_verifier = real.replace(
        "      - name: Verify rewrite release gates\n",
        "      - name: Verify rewrite release gates\n"
        "        continue-on-error: true\n",
        1,
    )
    expect_ci_rejected(soft_verifier, "continue-on-error release verification")

    noexec_verifier = real.replace(
        "PYTHONPATH: ${{ runner.temp }}/amari-verify-python",
        "SHELLOPTS: noexec\n"
        "          PYTHONPATH: ${{ runner.temp }}/amari-verify-python",
        1,
    )
    expect_ci_rejected(noexec_verifier, "a noexec stable verifier")

    install_noexec = real.replace('SHELLOPTS: ""', "SHELLOPTS: noexec", 1)
    expect_ci_rejected(install_noexec, "a noexec provisioning step")
    missing_verifier_clear = real.replace('SHELLOPTS: ""\n', "", 1)
    expect_ci_rejected(missing_verifier_clear, "an omitted verifier shell clear")
    nightly_verifier = real.replace(
        "      - name: Verify rewrite release gates\n",
        "      - name: Verify rewrite release gates\n"
        "        if: matrix.rust == 'nightly'\n",
        1,
    )
    expect_ci_rejected(nightly_verifier, "a nightly-only release verifier")
    publish_disabled_provisioning = publish.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        if: ${{ false }}\n",
        1,
    )
    if not publish_condition_errors(publish_disabled_provisioning):
        raise AssertionError("self-test: disabled publish YAML provisioning was accepted")
    publish_no_exec = publish.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        shell: bash -n {0}\n",
        1,
    )
    if not publish_condition_errors(publish_no_exec):
        raise AssertionError("self-test: no-execute publish provisioning was accepted")
    publish_soft_provisioning = publish.replace(
        "      - name: Install YAML validation dependency\n",
        "      - name: Install YAML validation dependency\n"
        "        continue-on-error: true\n",
        1,
    )
    if not publish_condition_errors(publish_soft_provisioning):
        raise AssertionError("self-test: continue-on-error publish provisioning was accepted")
    publish_inert = publish.replace(
        '          rm -rf "$RUNNER_TEMP/amari-verify-python"',
        "          : <<'EOF'",
        1,
    )
    if not publish_condition_errors(publish_inert):
        raise AssertionError("self-test: inert publish provisioning was accepted")
    publish_advisory = publish.replace(
        'sys.exit(0 if yaml.__version__ == "6.0.3" else 1)', "true", 1
    )
    if not publish_condition_errors(publish_advisory):
        raise AssertionError("self-test: publish advisory version probe was accepted")
    publish_redirect = publish.replace('>> "$GITHUB_ENV"', ">> /dev/null", 1)
    if not publish_condition_errors(publish_redirect):
        raise AssertionError("self-test: publish export to /dev/null was accepted")
    publish_wrong_export = publish.replace(
        'echo "PYTHONPATH=', 'echo "NOT_PYTHONPATH=', 1
    )
    if not publish_condition_errors(publish_wrong_export):
        raise AssertionError("self-test: publish NOT_PYTHONPATH export was accepted")
    publish_appended_redirect = publish.replace(
        '>> "$GITHUB_ENV"', '>> "$GITHUB_ENV" >/dev/null', 1
    )
    if not publish_condition_errors(publish_appended_redirect):
        raise AssertionError("self-test: publish appended export redirect was accepted")
    publish_step_override = publish.replace(
        "      - name: Verify rewrite publication readiness\n",
        "      - name: Verify rewrite publication readiness\n"
        "        env:\n"
        "          SHELLOPTS: noexec\n",
        1,
    )
    if not publish_condition_errors(publish_step_override):
        raise AssertionError("self-test: publish step noexec override was accepted")

    stale_target = publish.replace('rm -rf "$RUNNER_TEMP/amari-verify-python"\n', "", 1)
    if not publish_condition_errors(stale_target):
        raise AssertionError("self-test: stale validation target was accepted")
    unchecked_version = publish.replace(
        'sys.exit(0 if yaml.__version__ == "6.0.3" else 1)',
        'sys.exit(0)',
        1,
    )
    if not publish_condition_errors(unchecked_version):
        raise AssertionError("self-test: unchecked PyYAML version was accepted")

    outer_loop = publish.replace(
        "while IFS=$'\\t' read -r tier crate version dir; do",
        "while IFS=$'\\t' read -r tier crate version dir extra; do",
        1,
    )
    if not publish_condition_errors(outer_loop):
        raise AssertionError("self-test: outer-loop schedule mutation was accepted")

    null_plan = publish.replace('done < "$PLAN_FILE"', "done < /dev/null", 1)
    if not publish_condition_errors(null_plan):
        raise AssertionError("self-test: empty plan input was accepted")

    extra_redirect = publish.replace(
        'done < "$PLAN_FILE"', 'done < "$PLAN_FILE" < /dev/null', 1
    )
    if not publish_condition_errors(extra_redirect):
        raise AssertionError("self-test: additional plan redirection was accepted")

    reassigned_dir = publish.replace(
        'STATE=$(index_state "$crate" "$version")',
        'dir="vendor/z3"\n            STATE=$(index_state "$crate" "$version")',
        1,
    )
    if not publish_condition_errors(reassigned_dir):
        raise AssertionError("self-test: reassigned publish directory was accepted")
    wrong_write = publish.replace(
        '(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --allow-dirty)',
        '(cd vendor/z3 && cargo publish --allow-dirty)',
        1,
    )
    if not publish_condition_errors(wrong_write):
        raise AssertionError("self-test: wrong publish directory was accepted")
    guarded_dry_run = publish.replace(
        '(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty)',
        '(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty) || echo failed',
        1,
    )
    if not publish_condition_errors(guarded_dry_run):
        raise AssertionError("self-test: guarded dry-run was accepted")
    if_dry_run = publish.replace(
        '(cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty) || exit 1',
        'if (cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty); then\n'
        '          fi',
        1,
    )
    if not publish_condition_errors(if_dry_run):
        raise AssertionError("self-test: dry-run without failure branch was accepted")
    tag_only_dry_run = publish.replace(
        '            (cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty) || exit 1',
        '            if [ "$GITHUB_REF_TYPE" = tag ]; then\n'
        '              (cd "${GITHUB_WORKSPACE}/$dir" && cargo publish --dry-run --allow-dirty) || exit 1\n'
        '            fi',
        1,
    )
    if not publish_condition_errors(tag_only_dry_run):
        raise AssertionError("self-test: tag-only dry-run was accepted")
    missing_download = publish.replace("actions/download-artifact@v7", "", 1)
    if not publish_condition_errors(missing_download):
        raise AssertionError("self-test: missing plan download was accepted")
    disabled_download = publish.replace(
        "      - name: Download validated rewrite publication plan\n",
        "      - name: Download validated rewrite publication plan\n"
        "        if: ${{ false }}\n",
        1,
    )
    if not publish_condition_errors(disabled_download):
        raise AssertionError("self-test: disabled plan download was accepted")
    missing_digest = publish.replace(
        'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"',
        'test -n "$EXPECTED_PLAN_SHA256"',
        1,
    )
    if not publish_condition_errors(missing_digest):
        raise AssertionError("self-test: missing plan digest check was accepted")
    assigned_digest = publish.replace(
        'EXPECTED_PLAN_SHA256="${{ needs.validate.outputs.plan_sha256 }}"',
        'EXPECTED_PLAN_SHA256="$ACTUAL_PLAN_SHA256"',
        1,
    )
    if not publish_condition_errors(assigned_digest):
        raise AssertionError("self-test: assigned expected digest was accepted")
    renamed_output = publish.replace(
        "plan_sha256: ${{ steps.plan.outputs.plan_sha256 }}",
        "rewrite_plan_sha256: ${{ steps.plan.outputs.plan_sha256 }}",
        1,
    )
    if not publish_condition_errors(renamed_output):
        raise AssertionError("self-test: renamed plan output key was accepted")
    checked_output = publish.replace(
        "plan_sha256: ${{ steps.plan.outputs.plan_sha256 }}",
        "checked_plan_sha256: ${{ steps.plan.outputs.plan_sha256 }}",
        1,
    )
    if not publish_condition_errors(checked_output):
        raise AssertionError("self-test: checked plan output key was accepted")
    changed_id = publish.replace("        id: plan\n", "        id: plan_v2\n", 1)
    if not publish_condition_errors(changed_id):
        raise AssertionError("self-test: changed readiness id was accepted")
    unbranched_digest = publish.replace(
        '          if ! test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"; then\n'
        '            echo "Plan digest mismatch" >&2\n'
        '            exit 1\n'
        '          fi',
        '          if test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"; then\n'
        '          fi',
        1,
    )
    if not publish_condition_errors(unbranched_digest):
        raise AssertionError("self-test: digest check without failure branch was accepted")
    late_digest = publish.replace(
        '          if ! test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"; then\n'
        '            echo "Plan digest mismatch" >&2\n'
        '            exit 1\n'
        '          fi\n',
        "",
        1,
    ) + '          test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"\n'
    if not any(
        "digest verification must precede index and Cargo calls" in error
        for error in publish_condition_errors(late_digest)
    ):
        raise AssertionError("self-test: late digest comparison was accepted")
    unfatal_preflight = publish.replace(
        "if ! python3 scripts/verify-rewrite-release.py --publish-preflight",
        "if python3 scripts/verify-rewrite-release.py --publish-preflight",
        1,
    )
    if not publish_condition_errors(unfatal_preflight):
        raise AssertionError("self-test: nonfatal preflight was accepted")
    masked_exit = publish.replace(
        'cat "$PLAN_OUTPUT" >&2\n            exit 1',
        'cat "$PLAN_OUTPUT" >&2\n            :',
        1,
    )
    if not publish_condition_errors(masked_exit):
        raise AssertionError("self-test: masked preflight exit was accepted")
    masked_digest_exit = publish.replace(
        'Plan digest mismatch" >&2\n            exit 1',
        'Plan digest mismatch" >&2\n            :',
        1,
    )
    if not publish_condition_errors(masked_digest_exit):
        raise AssertionError("self-test: masked digest exit was accepted")
    soft_digest = publish.replace("set -euo pipefail", "set +e", 1)
    if not publish_condition_errors(soft_digest):
        raise AssertionError("self-test: disabled digest failure policy was accepted")
    uppercase_output = publish.replace("plan_sha256=", "PLAN_SHA256=", 1)
    if not publish_condition_errors(uppercase_output):
        raise AssertionError("self-test: incorrectly named plan output was accepted")
    masked_preflight = publish.replace(
        "python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\"",
        "python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\" || true",
        1,
    )
    if not publish_condition_errors(masked_preflight):
        raise AssertionError("self-test: masked preflight was accepted")
    masked_digest = publish.replace(
        'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"',
        'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256" || true',
        1,
    )
    if not publish_condition_errors(masked_digest):
        raise AssertionError("self-test: masked digest comparison was accepted")
    colon_digest = publish.replace(
        'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256"',
        'test "$ACTUAL_PLAN_SHA256" = "$EXPECTED_PLAN_SHA256" || :',
        1,
    )
    if not publish_condition_errors(colon_digest):
        raise AssertionError("self-test: colon-masked digest comparison was accepted")
    disabled_publish = publish.replace(
        "      - name: Publish crates to crates.io\n",
        "      - name: Publish crates to crates.io\n"
        "        if: ${{ false }}\n",
        1,
    )
    if not publish_condition_errors(disabled_publish):
        raise AssertionError("self-test: disabled publish step was accepted")
    missing_upload = publish.replace(
        "      - name: Upload rewrite publication plan",
        "      - name: Skip rewrite publication plan",
        1,
    )
    if not publish_condition_errors(missing_upload):
        raise AssertionError("self-test: missing plan upload was accepted")
    install_start = publish.index("      - name: Install YAML validation dependency")
    emit_start = publish.index("      - name: Emit validated rewrite publication plan")
    preflight_start = publish.index("      - name: Verify rewrite publication readiness")
    late_provisioning = (
        publish[:install_start]
        + publish[emit_start:preflight_start]
        + publish[install_start:emit_start]
        + publish[preflight_start:]
    )
    if not any(
        "YAML provisioning must precede plan emission" in error
        for error in publish_condition_errors(late_provisioning)
    ):
        raise AssertionError("self-test: provisioning after plan emission was accepted")
    wrong_artifact = publish.replace("rewrite-publication-plan", "wrong-plan", 1)
    if not publish_condition_errors(wrong_artifact):
        raise AssertionError("self-test: wrong artifact name was accepted")
    wrong_emit_path = publish.replace("rewrite-plan.tsv", "other-plan.tsv", 1)
    if not publish_condition_errors(wrong_emit_path):
        raise AssertionError("self-test: wrong plan output path was accepted")

    tier_mutation = publish.replace(
        "while IFS=$'\\t' read -r tier crate version dir; do",
        'tier+=" amari-wasm"\n'
        "            while IFS=$'\\t' read -r tier crate version dir; do",
        1,
    )
    if not publish_condition_errors(tier_mutation):
        raise AssertionError("self-test: tier+= schedule mutation was accepted")

    read_tier = publish.replace(
        "while IFS=$'\\t' read -r tier crate version dir; do",
        'read -r tier <<< "$tier amari-wasm"\n'
        "            while IFS=$'\\t' read -r tier crate version dir; do",
        1,
    )
    if not publish_condition_errors(read_tier):
        raise AssertionError("self-test: read-based tier mutation was accepted")

    invalid_yaml = publish.replace(
        '          PLAN_FILE="$RUNNER_TEMP/rewrite-plan.tsv"\n',
        'PLAN_FILE="$RUNNER_TEMP/rewrite-plan.tsv"\n',
        1,
    )
    try:
        parse_yaml(invalid_yaml)
    except yaml.YAMLError:
        pass
    else:
        raise AssertionError("self-test: unindented heredoc YAML was accepted")

    for bad_schema in (
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[],"features":{},"v":999}',
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[],"features":{},"v":2,"features2":[]}',
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[],"features":{},"links":false}',
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[],"features":{},"rust_version":"banana"}',
    ):
        try:
            index_state(bad_schema, "0.20.2", "amari-z3")
        except ValueError:
            pass
        else:
            raise AssertionError("self-test: invalid v/features2 schema was accepted")

    duplicate_yanked = (
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"yanked":true,"cksum":"0000000000000000000000000000000000000000000000000000000000000000"}'
    )
    try:
        index_state(duplicate_yanked, "0.20.2", "amari-z3")
    except ValueError:
        pass
    else:
        raise AssertionError("self-test: duplicate yanked fields were accepted")
    missing_checksum = '{"name":"amari-z3","vers":"0.20.2","yanked":false}'
    try:
        index_state(missing_checksum, "0.20.2", "amari-z3")
    except ValueError:
        pass
    else:
        raise AssertionError("self-test: missing checksum was accepted")
    missing_deps = (
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000"}'
    )
    try:
        index_state(missing_deps, "0.20.2", "amari-z3")
    except ValueError:
        pass
    else:
        raise AssertionError("self-test: missing deps array was accepted")
    null_dependency = (
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[null],"features":{}}'
    )
    try:
        index_state(null_dependency, "0.20.2", "amari-z3")
    except ValueError:
        pass
    else:
        raise AssertionError("self-test: null dependency was accepted")
    invalid_req = (
        '{"name":"amari-z3","vers":"0.20.2","yanked":false,'
        '"cksum":"0000000000000000000000000000000000000000000000000000000000000000",'
        '"deps":[{"name":"dep","req":"not-a-cargo-req","features":[],'
        '"optional":false,"default_features":true,"target":null,'
        '"kind":"normal","registry":null,"package":null}],"features":{}}'
    )
    try:
        index_state(invalid_req, "0.20.2", "amari-z3")
    except ValueError:
        pass
    else:
        raise AssertionError("self-test: invalid Cargo requirement was accepted")
    for field, value in (("target", "cfg("), ("registry", "not-a-url")):
        invalid = invalid_req.replace(f'"{field}":null', f'"{field}":"{value}"')
        try:
            index_state(invalid, "0.20.2", "amari-z3")
        except ValueError:
            pass
        else:
            raise AssertionError(f"self-test: invalid Cargo {field} was accepted")
    for valid in ("*", " * ", "x", "1.x.x", "1.*.*", "1.2.3-alpha.x", "^0.20.2", "=0.20.2", "~1.2.3", "1.2.*", "1.x", ">=1.2, <2"):
        if not valid_version_req(valid):
            raise AssertionError(f"self-test: valid Cargo requirement rejected: {valid}")
    for invalid in ("1.2.3-01", "1.2.3.*", "1.2.3.*+foo", "18446744073709551616.*", "18446744073709551616.*.*", "1.2+meta", "^\t1", "^\u00a01"):
        if valid_version_req(invalid):
            raise AssertionError(f"self-test: invalid Cargo requirement accepted: {invalid}")
    if valid_version_req(", ".join([">=1"] * 33)) or not valid_version_req(
        ", ".join([">=1"] * 32)
    ):
        raise AssertionError("self-test: Cargo comparison-count limit mismatch")

    negated_preflight = publish.replace(
        "github.event.inputs.publish_crates == 'true'",
        "github.event.inputs.publish_crates != 'true'",
        1,
    )
    if not publish_condition_errors(negated_preflight):
        raise AssertionError("self-test: a negated preflight condition was accepted")

    case_publish = publish.replace(
        '          PLAN_FILE="$RUNNER_TEMP/rewrite-plan.tsv"',
        '          case "$crate" in\n'
        '                amari) dir="." ;;\n'
        '                amari-z3) dir="vendor/z3" ;;\n'
        '                amari-z3-sys) dir="vendor/z3-sys" ;;\n'
        '                *) dir="$crate" ;;\n'
        '              esac\n\n'
        "          PLAN_FILE=$(mktemp)",
        1,
    )
    mismatched_mapping = case_publish.replace(
        'amari-z3) dir="vendor/z3" ;;',
        'amari-z3) dir="vendor/z3-sys" ;;',
        1,
    )
    if not verify_workflow_dirs(mismatched_mapping):
        raise AssertionError("self-test: mismatched workflow provider mapping was accepted")

    wildcard_mapping = case_publish.replace(
        '*) dir="$crate" ;;', '*) dir="vendor/z3" ;;', 1
    )
    if not verify_workflow_dirs(wildcard_mapping):
        raise AssertionError("self-test: wildcard directory override was accepted")

    duplicate_arm = case_publish.replace(
        'amari-z3) dir="vendor/z3" ;;',
        'amari-z3) dir="vendor/z3" ;;\n'
        '                amari-z3) dir="vendor/z3-sys" ;;',
        1,
    )
    if not verify_workflow_dirs(duplicate_arm):
        raise AssertionError("self-test: duplicate provider case arm was accepted")

    compound_arm = case_publish.replace(
        'amari-z3) dir="vendor/z3" ;;',
        'amari-z3|amari-z3-staging) dir="vendor/z3-sys" ;;',
        1,
    )
    if not verify_workflow_dirs(compound_arm):
        raise AssertionError("self-test: compound case pattern was accepted")

    unquoted_arm = case_publish.replace(
        '                *) dir="$crate" ;;',
        '                amari-rewrite) dir=vendor/z3 ;;\n'
        '                *) dir="$crate" ;;',
        1,
    )
    if not verify_workflow_dirs(unquoted_arm):
        raise AssertionError("self-test: unquoted case arm was accepted")

    without_wildcard = case_publish.replace('                *) dir="$crate" ;;\n', "", 1)
    wildcard_first = without_wildcard.replace(
        '                amari) dir="." ;;',
        '                *) dir="$crate" ;;\n'
        '                amari) dir="." ;;',
        1,
    )
    if not verify_workflow_dirs(wildcard_first):
        raise AssertionError("self-test: non-final wildcard case arm was accepted")

    moved_condition = publish.replace(
        "      - name: Verify rewrite publication readiness\n"
        "        id: plan\n"
        "        if: ${{ github.event.inputs.publish_crates == 'true' || startsWith(github.ref, 'refs/tags/v') }}\n"
        "        env:\n"
        "          SHELLOPTS: \"\"\n"
        "          BASH_ENV: \"\"\n"
        "          ENV: \"\"\n"
        "          PYTHONPATH: ${{ runner.temp }}/amari-verify-python\n"
        "        run: |\n"
        "          set -euo pipefail\n"
        "          PLAN_OUTPUT=$(mktemp)\n"
        "          if ! python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\" > \"$PLAN_OUTPUT\"; then\n"
        "            cat \"$PLAN_OUTPUT\" >&2\n"
        "            exit 1\n"
        "          fi\n"
        "          cat \"$PLAN_OUTPUT\"\n"
        "          grep '^plan_sha256=' \"$PLAN_OUTPUT\" >> \"$GITHUB_OUTPUT\"\n",
        "      - name: Verify rewrite publication readiness\n"
        "        env:\n"
        "          SHELLOPTS: \"\"\n"
        "          BASH_ENV: \"\"\n"
        "          ENV: \"\"\n"
        "          PYTHONPATH: ${{ runner.temp }}/amari-verify-python\n"
        "        run: python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\"\n"
        "      - run: echo unrelated\n"
        "        if: ${{ github.event.inputs.publish_crates == 'true' || startsWith(github.ref, 'refs/tags/v') }}\n",
        1,
    )
    if not publish_condition_errors(moved_condition):
        raise AssertionError("self-test: a displaced preflight condition was accepted")

    bad_shell = publish.replace(
        "      - name: Verify rewrite publication readiness\n",
        "      - name: Verify rewrite publication readiness\n"
        "        shell: echo {0}\n",
        1,
    )
    if not publish_condition_errors(bad_shell):
        raise AssertionError("self-test: unsupported preflight shell was accepted")

    emitter_shell = publish.replace(
        "      - name: Emit validated rewrite publication plan\n",
        "      - name: Emit validated rewrite publication plan\n"
        "        shell: bash -n {0}\n",
        1,
    )
    if not publish_condition_errors(emitter_shell):
        raise AssertionError("self-test: no-execute plan emitter was accepted")
    emitter_noexec = publish.replace('SHELLOPTS: ""', "SHELLOPTS: noexec", 1)
    if not publish_condition_errors(emitter_noexec):
        raise AssertionError("self-test: emitter noexec override was accepted")
    publisher_noexec = publish.replace('SHELLOPTS: ""', "SHELLOPTS: noexec", 1)
    if not publish_condition_errors(publisher_noexec):
        raise AssertionError("self-test: publisher noexec override was accepted")
    missing_emit_clear = publish.replace('SHELLOPTS: ""\n', "", 1)
    if not publish_condition_errors(missing_emit_clear):
        raise AssertionError("self-test: missing emitter shell clear was accepted")
    missing_publish_clear = publish.replace('SHELLOPTS: ""\n', "", 1)
    if not publish_condition_errors(missing_publish_clear):
        raise AssertionError("self-test: missing publisher shell clear was accepted")
    publish_install_noexec = publish.replace('SHELLOPTS: ""', "SHELLOPTS: noexec", 1)
    if not publish_condition_errors(publish_install_noexec):
        raise AssertionError("self-test: publish provisioning noexec was accepted")
    publisher_soft = publish.replace(
        "      - name: Publish crates to crates.io\n",
        "      - name: Publish crates to crates.io\n"
        "        continue-on-error: true\n",
        1,
    )
    if not publish_condition_errors(publisher_soft):
        raise AssertionError("self-test: continue-on-error publisher was accepted")
    empty_emit_path = publish.replace(
        "PYTHONPATH: ${{ runner.temp }}/amari-verify-python", 'PYTHONPATH: ""', 1
    )
    if not publish_condition_errors(empty_emit_path):
        raise AssertionError("self-test: empty emitter PYTHONPATH was accepted")
    publisher_shell = publish.replace(
        "      - name: Publish crates to crates.io\n",
        "      - name: Publish crates to crates.io\n"
        "        shell: bash -n {0}\n",
        1,
    )
    if not publish_condition_errors(publisher_shell):
        raise AssertionError("self-test: no-execute publisher was accepted")
    missing_needs = publish.replace("    needs: validate\n", "", 1)
    if not publish_condition_errors(missing_needs):
        raise AssertionError("self-test: publish-crates without needs: validate was accepted")

    continued_preflight = publish.replace(
        "      - name: Verify rewrite publication readiness\n",
        "      - name: Verify rewrite publication readiness\n"
        "        continue-on-error: true\n",
        1,
    )
    if not publish_condition_errors(continued_preflight):
        raise AssertionError("self-test: continue-on-error preflight was accepted")

    echo_preflight = publish.replace(
        "python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\"",
        "echo python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\"",
        1,
    )
    if not publish_condition_errors(echo_preflight):
        raise AssertionError("self-test: echo-only preflight was accepted")

    expression_continue = publish.replace(
        "      - name: Verify rewrite publication readiness\n",
        "      - name: Verify rewrite publication readiness\n"
        "        continue-on-error: ${{ true }}\n",
        1,
    )
    if not publish_condition_errors(expression_continue):
        raise AssertionError("self-test: expression continue-on-error was accepted")

    validate_continue = publish.replace(
        "  validate:\n", "  validate:\n    continue-on-error: true\n", 1
    )
    if not publish_condition_errors(validate_continue):
        raise AssertionError("self-test: validate job continue-on-error was accepted")

    quoted_validate_continue = publish.replace(
        "  validate:\n", "  validate:\n    \"continue-on-error\": true\n", 1
    )
    if not publish_condition_errors(quoted_validate_continue):
        raise AssertionError("self-test: quoted validate continue-on-error was accepted")

    spaced_validate_continue = publish.replace(
        "  validate:\n", "  validate:\n    continue-on-error : true\n", 1
    )
    if not publish_condition_errors(spaced_validate_continue):
        raise AssertionError("self-test: whitespace-colon continue-on-error was accepted")

    escaped_validate_continue = publish.replace(
        "  validate:\n", "  validate:\n    \"\\u0063ontinue-on-error\": true\n", 1
    )
    if not publish_condition_errors(escaped_validate_continue):
        raise AssertionError("self-test: Unicode-escaped continue-on-error was accepted")

    unbounded_curl = publish.replace(' --max-time "$max_time"', "", 1)
    if not publish_condition_errors(unbounded_curl):
        raise AssertionError("self-test: unbounded sparse-index curl was accepted")

    uncapped_sleep = publish.replace('sleep "$remaining"', "sleep 10", 1)
    if not publish_condition_errors(uncapped_sleep):
        raise AssertionError("self-test: uncapped index sleep was accepted")

    grep_version = publish.replace(
        '          PLAN_FILE="$RUNNER_TEMP/rewrite-plan.tsv"\n',
        "          PACKAGE_METADATA=$(mktemp)\n"
        "          grep \"^version\" amari-rewrite/Cargo.toml\n",
        1,
    )
    if not publish_condition_errors(grep_version):
        raise AssertionError("self-test: manifest-grep version resolution was accepted")

    unparsed_tier = publish.replace(
        'amari-z3-sys"', 'amari-z3-sys"\n                amari-z3', 1
    )
    try:
        parse_tiers(unparsed_tier)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: unparsed publish tier row was accepted")

    appended_tiers = publish.replace(
        "          )\n\n          sparse_index_url()",
        "          )\n          TIERS+=(\"amari-wasm\")\n\n          sparse_index_url()",
        1,
    )
    try:
        parse_tiers(appended_tiers)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: appended TIERS assignment was accepted")

    indexed_tiers = publish.replace(
        "          )\n\n          sparse_index_url()",
        "          )\n          TIERS[10]=\"amari-wasm\"\n\n          sparse_index_url()",
        1,
    )
    try:
        parse_tiers(indexed_tiers)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: indexed TIERS assignment was accepted")

    declared_tiers = publish.replace(
        "          )\n\n          sparse_index_url()",
        "          )\n          declare -a 'TIERS[9]=amari-wasm'\n\n          sparse_index_url()",
        1,
    )
    try:
        parse_tiers(declared_tiers)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: declared TIERS mutation was accepted")

    nested_run = publish.replace(
        "        run: |\n"
        "          set -euo pipefail\n"
        "          PLAN_OUTPUT=$(mktemp)\n"
        "          if ! python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\" > \"$PLAN_OUTPUT\"; then\n",
        "        env:\n"
        "          run: python3 scripts/verify-rewrite-release.py --publish-preflight --plan-file \"$RUNNER_TEMP/rewrite-plan.tsv\"\n",
        1,
    )
    if not publish_condition_errors(nested_run):
        raise AssertionError("self-test: env-nested preflight run was accepted")

    nested_needs = publish.replace(
        "    needs: validate\n", "    env:\n      needs: validate\n", 1
    )
    if not publish_condition_errors(nested_needs):
        raise AssertionError("self-test: env-nested needs was accepted")

    metadata = cargo_metadata()
    plan_output = io.StringIO()
    with contextlib.redirect_stdout(plan_output):
        emit_plan(metadata)
    plan_path = pathlib.Path("/tmp/t55-self-plan.tsv")
    plan_path.write_text(plan_output.getvalue())
    if len(read_plan_file(metadata, plan_path)) != 30:
        raise AssertionError("self-test: emitted plan does not round-trip")
    plan_path.write_bytes(plan_output.getvalue().rstrip("\n").encode())
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: unterminated plan file was accepted")
    plan_path.write_bytes(plan_output.getvalue().replace("\n", "\r\n").encode())
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: CRLF plan file was accepted")
    plan_path.write_bytes(plan_output.getvalue().replace("\n", "\u2028", 1).encode())
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: U+2028 plan file was accepted")
    plan_path.write_bytes((plan_output.getvalue() + "\n").encode())
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: blank plan record was accepted")
    plan_path.write_text(
        plan_output.getvalue().replace("9\tamari\t0.24.1\t.", "9\tamari\t0.24.1\t")
    )
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: empty plan directory was accepted")
    plan_path.write_text(
        plan_output.getvalue().replace(
            "1\tamari-rewrite-macros\t0.24.1\tamari-rewrite-macros",
            "1\tamari-rewrite-macros\t0.24.1\tamari-rewrite-macros/Cargo.toml/..",
        )
    )
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: non-canonical plan directory was accepted")
    plan_path.write_text(plan_output.getvalue().replace("1\tamari-core", "01\tamari-core", 1))
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: non-canonical plan tier was accepted")
    plan_path.write_text(plan_output.getvalue().replace("vendor/z3-sys", "vendor/./z3-sys", 1))
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: dotted plan directory was accepted")
    plan_path.write_text(plan_output.getvalue().replace("vendor/z3-sys", "z3-alias", 1))
    try:
        read_plan_file(metadata, plan_path)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: aliased plan directory was accepted")
    plan_path.unlink()

    smoke_features = copy.deepcopy(metadata)
    rewrite = rewrite_package(smoke_features)
    rewrite["features"]["default"] = ["std", "smoke"]
    rewrite["features"]["smoke"] = ["smt"]
    if not any("default features" in error for error in verify_manifest(smoke_features)):
        raise AssertionError("self-test: default→smoke→smt feature chain was accepted")
    missing_vendored = copy.deepcopy(metadata)
    for dependency in rewrite_package(missing_vendored)["dependencies"]:
        if dependency["name"] == "amari-z3-sys":
            dependency["features"] = []
    if not any("vendored" in error for error in verify_manifest(missing_vendored)):
        raise AssertionError("self-test: missing vendored feature was accepted")
    default_provider = copy.deepcopy(metadata)
    rewrite_package(default_provider)["features"]["default"] = [
        "std",
        "amari-z3-sys/vendored",
    ]
    if not any("default feature graph" in error for error in verify_manifest(default_provider)):
        raise AssertionError("self-test: default provider feature was accepted")
    nonoptional_backend = copy.deepcopy(metadata)
    for dependency in rewrite_package(nonoptional_backend)["dependencies"]:
        if dependency["name"] == "amari-network":
            dependency["optional"] = False
    if not any("must be optional" in error for error in verify_manifest(nonoptional_backend)):
        raise AssertionError("self-test: nonoptional backend dependency was accepted")
    alias_metadata = copy.deepcopy(metadata)
    rewrite = rewrite_package(alias_metadata)
    rewrite["features"]["default"] = ["std", "dep:mesh"]
    rewrite["dependencies"].append(
        {
            "name": "amari-network",
            "rename": "mesh",
            "kind": None,
            "source": None,
            "req": "=0.24.1",
            "path": str(ROOT / "amari-network"),
            "features": [],
        }
    )
    if not any("default feature graph" in error for error in verify_manifest(alias_metadata)):
        raise AssertionError("self-test: aliased default backend was accepted")
    bare_feature = copy.deepcopy(alias_metadata)
    rewrite = rewrite_package(bare_feature)
    rewrite["features"]["default"] = ["std", "bridge"]
    rewrite["features"]["bridge"] = ["mesh"]
    rewrite["features"]["mesh"] = ["dep:mesh"]
    if not any("default feature graph" in error for error in verify_manifest(bare_feature)):
        raise AssertionError("self-test: bare local feature alias was accepted")

    mismatched_rewrite = case_publish.replace(
        'amari-z3) dir="vendor/z3" ;;',
        'amari-rewrite) dir="vendor/z3" ;;\n'
        '                amari-z3) dir="vendor/z3" ;;',
        1,
    )
    if not verify_publish_plan_bindings(metadata, mismatched_rewrite):
        raise AssertionError("self-test: mismatched rewrite directory was accepted")

    multiline_rewrite = case_publish.replace(
        'amari-z3) dir="vendor/z3" ;;',
        'amari-rewrite)\n'
        '                  dir="vendor/z3" ;;\n'
        '                amari-z3) dir="vendor/z3" ;;',
        1,
    )
    if not verify_publish_plan_bindings(metadata, multiline_rewrite):
        raise AssertionError("self-test: multiline rewrite directory was accepted")

    versioned_katakuri = copy.deepcopy(metadata)
    for dependency in rewrite_package(versioned_katakuri)["dependencies"]:
        if dependency["name"] == "katakuri":
            dependency["req"] = "^0.2.0"
    if not any(
        "unversioned" in error for error in verify_manifest(versioned_katakuri)
    ):
        raise AssertionError("self-test: versioned Katakuri passed manifest verification")

    relocated = copy.deepcopy(metadata)
    provider = local_packages(relocated)["amari-z3"]
    provider["manifest_path"] = str(ROOT / "vendor/z3-alt/Cargo.toml")
    provider["version"] = "0.20.3"
    for dependency in rewrite_package(relocated)["dependencies"]:
        if dependency["name"] == "amari-z3":
            dependency["req"] = "=0.20.3"
    if not any(
        "publish mapping" in error for error in verify_manifest(relocated)
    ):
        raise AssertionError("self-test: relocated provider passed binding verification")
    try:
        publish_plan(relocated)
    except AssertionError:
        pass
    else:
        raise AssertionError("self-test: publish plan accepted a relocated provider")

    wrong_wrapper_pin = copy.deepcopy(metadata)
    wrapper = local_packages(wrong_wrapper_pin)["amari-z3"]
    for dependency in wrapper["dependencies"]:
        if dependency["name"] == "amari-z3-sys":
            dependency["req"] = "^0.11.0"
    if not any(
        "amari-z3 must pin" in error for error in verify_manifest(wrong_wrapper_pin)
    ):
        raise AssertionError("self-test: wrong wrapper-to-sys pin was accepted")

    index_self_test()
    preflight_self_test()
    publish_condition_self_test()
    version_failure_self_test()

    saved_yaml = globals()["yaml"]
    try:
        globals()["yaml"] = None
        missing_yaml_errors = validate_ci(real)
    finally:
        globals()["yaml"] = saved_yaml
    if not any("PyYAML" in error for error in missing_yaml_errors):
        raise AssertionError("self-test: missing PyYAML did not produce a diagnostic")

    print(
        "rewrite release self-test passed "
        "(real workflow valid; CI mutations and third-job Z3 rejected; "
        "branch/tag conditions, index, and preflight models verified)"
    )


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--publish-preflight", action="store_true")
    parser.add_argument("--plan-file", metavar="PATH")
    parser.add_argument("--emit-plan", action="store_true")
    parser.add_argument("--index-state", metavar="VERSION")
    parser.add_argument("--crate", metavar="NAME")
    arguments = parser.parse_args()

    if arguments.index_state is not None:
        if not arguments.crate:
            parser.error("--index-state requires --crate NAME")
        print(index_state(sys.stdin.read(), arguments.index_state, arguments.crate))
        return 0

    if arguments.self_test:
        run_self_test()
        return 0

    metadata = cargo_metadata()
    errors = []
    errors.extend(validate_yaml_documents())
    errors.extend(verify_manifest(metadata))
    errors.extend(verify_workflow_dirs(PUBLISH.read_text()))
    errors.extend(verify_publish_plan_bindings(metadata, PUBLISH.read_text()))
    errors.extend(publish_condition_errors(PUBLISH.read_text()))
    errors.extend(validate_ci(CI.read_text()))
    errors.extend(verify_tiers(parse_tiers()))

    if errors:
        print("rewrite release gates failed:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1

    if arguments.publish_preflight:
        return run_publish_preflight(metadata, arguments.plan_file)
    if arguments.emit_plan:
        emit_plan(metadata)
        return 0

    print("rewrite release gates verified:")
    print("  - feature-enabled metadata pins SMT, providers, Katakuri, Borsalino")
    print("  - CI rewrite feature inventory is exact and Z3 commands are job-scoped")
    print("  - publish tiers place providers before rewrite and rewrite before discovery")
    print("Known publication blockers (not verifier failures):")
    for blocker in publication_blockers():
        print(f"  - {blocker}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
