#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0

import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.error import HTTPError, URLError

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


require((SCRIPTS / "crates_index.py").is_file(), "crates_index.py is missing")
require((SCRIPTS / "publish-crate-dir.sh").is_file(), "publish-crate-dir.sh is missing")
sys.path.insert(0, str(SCRIPTS))

import crates_index
import importlib.util

spec = importlib.util.spec_from_file_location(
    "verify_publish_order", SCRIPTS / "verify-publish-order.py"
)
verify_publish_order = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = verify_publish_order
spec.loader.exec_module(verify_publish_order)


class FakeResponse:
    def __init__(self, payload, status=200, url="https://index.crates.io/am/ar/amari-z3-sys"):
        self.payload = payload
        self.status = status
        self.url = url

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def read(self):
        return self.payload

    def getcode(self):
        return self.status

    def geturl(self):
        return self.url


def response_for(records, status=200, url="https://index.crates.io/am/ar/amari-z3-sys"):
    return FakeResponse("\n".join(json.dumps(record) for record in records).encode(), status=status, url=url)


def record(name="amari-z3-sys", version="0.11.0", yanked=False):
    return {"name": name, "vers": version, "yanked": yanked}


def opener_with(response):
    def open(_url, timeout):
        require(timeout == 10, "classifier must use the bounded 10-second timeout")
        return response

    return open


def expect_error(name, version, opener, label):
    try:
        crates_index.classify(name, version, opener=opener)
    except (crates_index.RegistryStateError, HTTPError, URLError, ValueError):
        return
    raise AssertionError(f"{label}: expected failure")


# HTTP 404 and valid 200-without-version are ordinary absence.
def raise_404(_url, timeout):
    raise HTTPError("https://index.crates.io/am/ar/amari-z3-sys", 404, "not found", {}, None)


require(crates_index.classify("amari-z3-sys", "0.11.0", opener=raise_404) == "missing", "404 must be missing")
def raise_redirected_404(_url, timeout):
    raise HTTPError("https://mirror.invalid/amari-z3-sys", 404, "not found", {}, None)

expect_error("amari-z3-sys", "0.11.0", raise_redirected_404, "redirected 404")
require(
    crates_index.classify(
        "amari-z3-sys",
        "0.11.0",
        opener=opener_with(response_for([record(version="0.10.0")])),
    )
    == "missing",
    "valid JSONL without the exact version must be missing",
)
require(
    crates_index.classify(
        "amari-z3-sys", "0.11.0", opener=opener_with(response_for([record()]))
    )
    == "published",
    "exact non-yanked record must be published",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(yanked=True)])),
    "yanked record",
)

for status in (403, 429, 500):
    def fail_http(_url, timeout, status=status):
        raise HTTPError("https://index.crates.io/am/ar/amari-z3-sys", status, "failure", {}, None)

    expect_error("amari-z3-sys", "0.11.0", fail_http, f"HTTP {status}")


def fail_transport(_url, timeout):
    raise URLError("offline")


expect_error("amari-z3-sys", "0.11.0", fail_transport, "transport error")
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b"not-json")),
    "malformed JSON",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b"")),
    "empty HTTP 200 response",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b"   ")),
    "blank HTTP 200 response",
)
for status in (201, 204, 206):
    expect_error(
        "amari-z3-sys",
        "0.11.0",
        opener_with(response_for([record()], status=status)),
        f"HTTP {status}",
    )
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record()], url="https://mirror.invalid/amari-z3-sys")),
    "redirected response",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(), record(yanked=True)])),
    "non-yanked match followed by yanked match",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(), record(name="other")])),
    "non-yanked match followed by invalid record",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(), record()])),
    "duplicate non-yanked matches",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b'{"name":"amari-z3-sys","vers":"0.11.0","yanked":false,"yanked":true}')),
    "duplicate JSON keys",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b'{"name":"amari-z3-sys","vers":"0.11.0","yanked":false,"extra":NaN}')),
    "non-JSON NaN constant",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(FakeResponse(b'{"name":"amari-z3-sys","vers":"0.11.0","yanked":false,"extra":Infinity}')),
    "non-JSON Infinity constant",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(version="")])),
    "empty version in sparse record",
)
expect_error(
    "amari-z3-sys",
    "",
    opener_with(response_for([record()])),
    "empty requested version",
)
require(
    crates_index.NoRedirectHandler().redirect_request(
        None, None, 302, "Found", {}, "https://index.crates.io/am/ar/amari-z3-sys"
    )
    is None,
    "redirect handler must reject every redirect, including a chain returning to the original URL",
)
require(
    "opener = opener or build_opener(NoRedirectHandler).open"
    in (SCRIPTS / "crates_index.py").read_text(),
    "default classifier opener must disable redirects",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(name="other")])),
    "wrong package name",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([{"name": "amari-z3-sys", "vers": "0.11.0"}])),
    "missing yanked field",
)
expect_error(
    "amari-z3-sys",
    "0.11.0",
    opener_with(response_for([record(yanked="false")])),
    "non-boolean yanked field",
)

# Provider presence requires explicit recovery approval, not just existence.
provider_packages = {"amari-z3-sys": {"version": "0.11.0"}}
os.environ.pop("PROVIDER_RECOVERY_APPROVED", None)
try:
    verify_publish_order.registry_preflight(
        provider_packages, opener=opener_with(response_for([record()]))
    )
except AssertionError:
    pass
else:
    raise AssertionError("existing provider without recovery approval must fail")
os.environ["PROVIDER_RECOVERY_APPROVED"] = "true"
summary = verify_publish_order.registry_preflight(
    provider_packages, opener=opener_with(response_for([record()]))
)
require(summary["published"] == 1, "approved existing provider should count as published")
os.environ.pop("PROVIDER_RECOVERY_APPROVED", None)

# Static verification must precede every network call.
called = []
original_verify = verify_publish_order.verify_schedule


def invalid_schedule():
    raise AssertionError("intentional invalid schedule")


def unexpected_network(_url, timeout):
    called.append(True)
    raise AssertionError("network called before static validation")


verify_publish_order.verify_schedule = invalid_schedule
try:
    verify_publish_order.main(["--registry-preflight"], opener=unexpected_network)
except AssertionError as error:
    require("intentional invalid schedule" in str(error), "wrong static failure")
else:
    raise AssertionError("invalid schedule must fail")
finally:
    verify_publish_order.verify_schedule = original_verify
require(not called, "network ran before static validation")

# Exact schedule and directory mapping.
expected_tiers = [
    ["amari-z3-sys"],
    ["amari-z3"],
    ["amari-core", "amari-cgt", "amari-flynn-macros", "amari-discovery-macros", "amari-rewrite-macros"],
    ["amari-tropical", "amari-dual", "amari-info-geom", "amari-relativistic", "amari-holographic", "amari-surreal", "amari-enumerative", "amari-flynn"],
    ["amari-network", "amari-fusion", "amari-automata", "amari-surcomplex", "amari-measure"],
    ["amari-calculus", "amari-probabilistic", "amari-rewrite"],
    ["amari-functional", "amari-topology"],
    ["amari-dynamics", "amari-gpu"],
    ["amari-optimization"],
    ["amari-discovery"],
    ["amari"],
]
require(verify_publish_order.load_tiers() == expected_tiers, "provider-first tier schedule drifted")
for crate, expected in (
    ("amari", "."),
    ("amari-core", "amari-core"),
    ("amari-z3-sys", "vendor/z3-sys"),
    ("amari-z3", "vendor/z3"),
):
    actual = subprocess.check_output([str(SCRIPTS / "publish-crate-dir.sh"), crate], text=True).strip()
    require(actual == expected, f"{crate}: directory {actual} != {expected}")

summary = verify_publish_order.verify_schedule()
require(len(summary["published"]) == 30, "schedule must contain 30 crates")
require(len(summary["scheduled_packages"]) == 30, "preflight must contain 30 crates")
require("amari-wasm" not in summary["scheduled_packages"], "npm-only amari-wasm leaked into crates preflight")

# Workflow event, result, cancellation, and environment guards.
workflow_path = Path(os.environ.get("PUBLISH_WORKFLOW_OVERRIDE", ROOT / ".github/workflows/publish.yml"))
workflow = workflow_path.read_text()


def job_body(name):
    match = re.search(
        rf"(?ms)^  {re.escape(name)}:\n(?P<body>.*?)(?=^  [a-zA-Z0-9_-]+:\n|\Z)",
        workflow,
    )
    require(match is not None, f"missing workflow job: {name}")
    return match.group("body")


validate = job_body("validate")
publish_crates = job_body("publish-crates")
build_wasm = job_body("build-wasm")
publish_npm = job_body("publish-npm")
crates_condition = "github.event.inputs.publish_crates == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v'))"
npm_condition = "github.event.inputs.publish_npm == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v'))"
require(f"if: ${{{{ {crates_condition} }}}}" in publish_crates, "publish-crates event guard missing")
require(f"if: ${{{{ {crates_condition} }}}}" in validate, "validate preflight event guard missing")
require(f"if: ${{{{ {npm_condition} }}}}" in build_wasm, "build-wasm event guard missing")
require(validate.index("Verify publish order and tiers") < validate.index("Verify registry preflight") < validate.index("Verify publish workflow policy"), "validate preflight is not ordered after static verification")
require("run: python3 scripts/verify-publish-order.py --registry-preflight" in validate, "validate preflight run command is missing or replaced")
require(publish_crates.index("Bump version if specified") < publish_crates.index("python3 scripts/verify-publish-order.py --registry-preflight") < publish_crates.index("for tier"), "second preflight is not before the publish loop")
require("state=$(version_state \"$crate\" \"$version\") || return $?" in publish_crates, "polling classifier failure is not returned")
require("STATE=$(version_state \"$crate\" \"$TARGET_VERSION\") || exit $?" in publish_crates, "skip classifier failure is not fatal")
require("needs: [validate, publish-crates]" in publish_npm, "npm must need validate and crates")
expected_npm_if = "if: ${{ !cancelled() && needs.validate.result == 'success' && (needs.publish-crates.result == 'success' || needs.publish-crates.result == 'skipped') && (" + npm_condition + ") }}"
require(expected_npm_if in publish_npm, "publish-npm complete event/dependency expression drifted")
require("!cancelled()" in publish_npm, "npm must stop on cancellation")
require("needs.validate.result == 'success'" in publish_npm, "npm must require validate success")
require("needs.publish-crates.result == 'success' || needs.publish-crates.result == 'skipped'" in publish_npm, "npm must allow success or npm-only skip")
require("always()" not in publish_npm, "always() makes publication cancellation-resistant")
require('TARGET_VERSION="$ACTUAL_VERSION"' in publish_crates, "independent versions are overridden")
require("env -u Z3_SRC_SOURCE_DIR cargo publish" in publish_crates, "provider publish must unset Z3_SRC_SOURCE_DIR")
require("--features vendored" in publish_crates, "provider vendored feature is missing")
require("version_published" not in workflow, "old curl/grep classifier remains")
require("version_state" in publish_crates, "shared classifier is not used by the publish loop")

preamble = workflow.split("\njobs:", 1)[0]
require("provider_recovery_approved:" in preamble, "hosted recovery-approval input is missing")
require("github.event.inputs.provider_recovery_approved == 'true'" in preamble, "hosted recovery input is not wired")
require("github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v') && 'true'" not in preamble, "tag pushes must not imply provider recovery approval")


def publication_model(event_name, ref, crates_input, npm_input, validate_result, crates_result, cancelled):
    tag_push = event_name == "push" and ref.startswith("refs/tags/v")
    preflight = crates_input or tag_push
    npm_runs = (
        not cancelled
        and validate_result == "success"
        and crates_result in ("success", "skipped")
        and (npm_input or tag_push)
    )
    return preflight, npm_runs


require(publication_model("push", "refs/tags/v0.25.0", False, False, "success", "success", False) == (True, True), "actual tag push must publish after crates success")
require(publication_model("workflow_dispatch", "refs/tags/v0.25.0", False, False, "success", "skipped", False) == (False, False), "manual tag ref with both inputs false must not publish")
require(publication_model("workflow_dispatch", "refs/tags/v0.25.0", False, True, "success", "skipped", False) == (False, True), "npm-only tag-ref dispatch must run")
require(publication_model("workflow_dispatch", "refs/heads/develop", False, False, "success", "skipped", False) == (False, False), "manual branch with both inputs false must not publish")
require(publication_model("push", "refs/tags/v0.25.0", False, False, "failure", "skipped", False)[1] is False, "initial preflight failure must block npm")
require(publication_model("push", "refs/tags/v0.25.0", False, False, "success", "failure", False)[1] is False, "second preflight failure must block npm")
require(publication_model("workflow_dispatch", "refs/tags/v0.25.0", False, True, "success", "skipped", True)[1] is False, "cancellation must stop npm")

# The exact reviewer mutations must fail closed, not merely match prose checks.
if "PUBLISH_WORKFLOW_OVERRIDE" not in os.environ:
    mutation_cases = []
    base, npm_job = workflow.split("\n  publish-npm:\n", 1)
    mutation_cases.append(
        base + "\n  publish-npm:\n" + npm_job.replace("github.event_name == 'push' && ", "")
    )
    mutation_cases.append(
        workflow.replace(
            "run: python3 scripts/verify-publish-order.py --registry-preflight",
            "run: true",
        )
    )
    for index, mutation in enumerate(mutation_cases, 1):
        with tempfile.TemporaryDirectory() as temporary:
            mutant = Path(temporary) / "publish.yml"
            mutant.write_text(mutation)
            env = os.environ.copy()
            env["PUBLISH_WORKFLOW_OVERRIDE"] = str(mutant)
            result = subprocess.run(
                [sys.executable, str(Path(__file__).resolve())],
                cwd=ROOT,
                env=env,
                capture_output=True,
                check=False,
            )
            require(result.returncode != 0, f"workflow mutation {index} was accepted")
print("provider publication schedule and registry fixtures passed")
