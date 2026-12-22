#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0

import json
import os
from pathlib import Path
import subprocess
import sys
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
    def __init__(self, payload):
        self.payload = payload

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def read(self):
        return self.payload


def response_for(records):
    return FakeResponse("\n".join(json.dumps(record) for record in records).encode())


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
workflow = (ROOT / ".github/workflows/publish.yml").read_text()
crates_condition = "github.event.inputs.publish_crates == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v'))"
npm_condition = "github.event.inputs.publish_npm == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v'))"
require(workflow.count(crates_condition) >= 2, "crates/tag-push conditions are missing")
require(npm_condition in workflow, "npm/tag-push condition is missing")
require("needs: [validate, publish-crates]" in workflow, "npm must need validate and crates")
require("!cancelled()" in workflow, "npm must stop on cancellation")
require("needs.validate.result == 'success'" in workflow, "npm must require validate success")
require("needs.publish-crates.result == 'success' || needs.publish-crates.result == 'skipped'" in workflow, "npm must allow success or npm-only skip")
require("always()" not in workflow, "always() makes publication cancellation-resistant")
require('TARGET_VERSION="$ACTUAL_VERSION"' in workflow, "independent versions are overridden")
require("env -u Z3_SRC_SOURCE_DIR cargo publish" in workflow, "provider publish must unset Z3_SRC_SOURCE_DIR")
require("--features vendored" in workflow, "provider vendored feature is missing")
require("version_published" not in workflow, "old curl/grep classifier remains")
require("version_state" in workflow, "shared classifier is not used by the publish loop")
require("--registry-preflight" in workflow, "registry preflight is missing")
print("provider publication schedule and registry fixtures passed")
