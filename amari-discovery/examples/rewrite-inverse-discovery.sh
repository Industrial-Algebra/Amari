#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Executable discovery example for the 0.25 rewrite/inverse surface.
#
# This script separates two things that are easy to conflate:
#
#   * metadata/planning: `amari discover` and `amari recommend` read the
#     checked-in catalog and a bounded project inspection. They do not run Z3,
#     do not prove a rewrite obligation, and do not publish a package.
#   * bounded runtime probes: `amari probe run` executes a registered
#     in-process adapter in the restricted process worker. A successful probe
#     is evidence for exactly the typed request/response contract it names.
#
# There is deliberately no solver probe in 0.25. `smt` remains metadata-only:
# this script never claims runtime Z3 execution through discovery.
#
# Usage, from the workspace root:
#   bash amari-discovery/examples/rewrite-inverse-discovery.sh
#
# Every probe input is the checked-in `x-amari-examples` fixture, written to a
# regular temporary JSON file and removed by the trap.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"

target_dir="${CARGO_TARGET_DIR:-$root/target}"
if [[ "$target_dir" != /* ]]; then
    target_dir="$root/$target_dir"
fi
export CARGO_TARGET_DIR="$target_dir"
cargo build -p amari-discovery --features standard-probes --bin amari >/dev/null
amari="$target_dir/debug/amari"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() {
    printf 'FAIL: %s\n' "$*" >&2
    exit 1
}

# ---- catalog discovery (metadata/planning, not proof) -------------------

"$amari" discover search "symbolic predecessor" --json >"$work/search.json"
jq -e '.data.results | map(.id) | index("amari:amari-rewrite:inverse:symbolic-predecessors") != null' \
    "$work/search.json" >/dev/null || fail "discover search missed the symbolic-predecessor capability"

"$amari" discover detail amari:amari-rewrite:inverse:symbolic-predecessors --json >"$work/detail.json"
jq -e '.data.symbol_refs | index("amari_rewrite::inverse::symbolic_predecessors") != null' \
    "$work/detail.json" >/dev/null || fail "discover detail lost the symbol reference"
jq -e '.data.probe_refs | index("amari-probe:rewrite:symbolic-predecessors:v1") != null' \
    "$work/detail.json" >/dev/null || fail "discover detail lost the probe reference"

"$amari" discover graph amari:amari-rewrite:inverse:symbolic-predecessors --json >"$work/graph.json"
jq -e '.data.relations | length > 0' "$work/graph.json" >/dev/null \
    || fail "discover graph returned no relations"

"$amari" recommend "$root" \
    --goal "derive symbolic predecessors with existential holes for inverse term rewriting" \
    --json >"$work/recommend.json"
jq -e '.data.status == "recommended"' "$work/recommend.json" >/dev/null \
    || fail "recommend did not return a recommended domain outcome"
jq -e '.data.data.preferred.capability_id | startswith("amari:amari-rewrite:")' \
    "$work/recommend.json" >/dev/null || fail "recommend selected a non-rewrite capability"

printf 'discovery: search/detail/graph/recommend returned rewrite metadata\n'

# ---- bounded rewrite probes (runtime evidence, still not publication) ---

probes=(
    amari-probe:rewrite:normalize:v1
    amari-probe:rewrite:predecessors:v1
    amari-probe:rewrite:infer-rule:v1
    amari-probe:rewrite:backward-search:v1
    amari-probe:rewrite:bidirectional-search:v1
    amari-probe:rewrite:symbolic-predecessors:v1
    amari-probe:rewrite:inverse-analysis:v1
    amari-probe:rewrite:residual-replay:v1
    amari-probe:rewrite:languages:v1
    amari-probe:rewrite:preimages:v1
    amari-probe:rewrite:analysis:v1
    amari-probe:rewrite:completion:v1
    amari-probe:rewrite:specialize:v1
    amari-probe:rewrite:synthesize-inverse:v1
)

for probe in "${probes[@]}"; do
    "$amari" probe schema "$probe" --direction input --json >"$work/schema.json"
    jq -e '.data.document["x-amari-examples"][0].value' "$work/schema.json" \
        >"$work/input.json" || fail "$probe has no x-amari-examples fixture"

    "$amari" probe run "$probe" --input "$work/input.json" --json >"$work/result.json"
    # Process isolation and a typed output object are required for every run.
    jq -e '.data.isolation == "process" and (.data.result.output | type == "object")' \
        "$work/result.json" >/dev/null || fail "$probe did not run in the process worker"

    case "$probe" in
        amari-probe:rewrite:normalize:v1)
            jq -e '.data.result.output.steps == 0 and .data.result.output.normal_form != null' \
                "$work/result.json" >/dev/null || fail "$probe fixture did not normalize"
            ;;
        amari-probe:rewrite:predecessors:v1)
            jq -e '(.data.result.output.predecessors | length) >= 1' \
                "$work/result.json" >/dev/null || fail "$probe found no predecessor"
            ;;
        amari-probe:rewrite:infer-rule:v1)
            jq -e '.data.result.output.rule != null' "$work/result.json" >/dev/null \
                || fail "$probe inferred no rule"
            ;;
        amari-probe:rewrite:backward-search:v1)
            jq -e '.data.result.output.outcome == "witness"
                   and (.data.result.output.steps | length) >= 1' \
                "$work/result.json" >/dev/null || fail "$probe returned no witness steps"
            ;;
        amari-probe:rewrite:bidirectional-search:v1)
            jq -e '.data.result.output.outcome == "witness"
                   and (.data.result.output.forward_steps | length) >= 1' \
                "$work/result.json" >/dev/null || fail "$probe returned no forward witness"
            ;;
        amari-probe:rewrite:symbolic-predecessors:v1)
            jq -e '(.data.result.output.predecessors | length) == 1
                   and (.data.result.output.predecessors[0].existentials | length) == 1' \
                "$work/result.json" >/dev/null || fail "$probe lost the existential hole"
            ;;
        amari-probe:rewrite:inverse-analysis:v1)
            jq -e '(.data.result.output.rules | length) >= 1' "$work/result.json" >/dev/null \
                || fail "$probe returned no per-rule analysis"
            ;;
        amari-probe:rewrite:residual-replay:v1)
            jq -e '.data.result.output.matches_source == true' "$work/result.json" >/dev/null \
                || fail "$probe residual did not replay its source"
            ;;
        amari-probe:rewrite:languages:v1)
            jq -e '.data.result.output.outcome == "ok"
                   and .data.result.output.accepted == false' "$work/result.json" >/dev/null \
                || fail "$probe did not reject the non-member fixture"
            ;;
        amari-probe:rewrite:preimages:v1)
            jq -e '.data.result.output.outcome == "ok"
                   and .data.result.output.verdict == "proven"' \
                "$work/result.json" >/dev/null || fail "$probe did not prove fixture membership"
            ;;
        amari-probe:rewrite:analysis:v1)
            jq -e '.data.result.output.outcome == "ok"
                   and .data.result.output.operation == "critical_pairs"
                   and .data.result.output.pair_count == 1' "$work/result.json" >/dev/null \
                || fail "$probe did not return the expected critical pair"
            ;;
        amari-probe:rewrite:completion:v1)
            jq -e '.data.result.output.outcome == "complete" and .data.result.output.rule_count == 1' \
                "$work/result.json" >/dev/null || fail "$probe returned no completion evidence"
            ;;
        amari-probe:rewrite:specialize:v1)
            jq -e '.data.result.output.outcome == "refined"
                   and .data.result.output.rule_count == 1
                   and (.data.result.output.rules | length) == 1' \
                "$work/result.json" >/dev/null || fail "$probe did not refine one rule"
            ;;
        amari-probe:rewrite:synthesize-inverse:v1)
            jq -e '.data.result.output.outcome == "candidate"
                   and .data.result.output.rule_count == 1
                   and .data.result.output.evidence.forward_replays == 1
                   and .data.result.output.evidence.residual_roundtrips == 1' \
                "$work/result.json" >/dev/null || fail "$probe did not emit replayed candidate evidence"
            ;;
        *)
            fail "unhandled probe $probe"
            ;;
    esac

    printf 'probe ok: %s (isolation=process)\n' "$probe"
done

printf 'all 14 rewrite probes ran from their checked-in fixtures\n'
printf 'reminder: probe success is typed runtime evidence, not a proof or a publication claim\n'
