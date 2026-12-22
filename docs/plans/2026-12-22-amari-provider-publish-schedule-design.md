# Amari provider-first 30-crate publication schedule design

**Date:** 2026-12-22
**Status:** design for independent review
**Base:** `0121eea0fc25261e38529a08a884fd948a207a85`

## Outcome

Extend the existing crates.io publication workflow from **9 tiers / 28 crates**
to **11 tiers / 30 crates** without changing provider source or publishing
anything in this PR:

1. `amari-z3-sys` (currently 0.11.0, from `vendor/z3-sys`)
2. `amari-z3` (currently 0.20.2, from `vendor/z3`)
3. The existing nine tiers, ending with `amari`

The provider packages remain excluded from the root Cargo workspace and keep
independent versions. They are included in publication metadata by invoking
Cargo separately on their manifests, not by adding them to the workspace or
reimplementing Cargo parsing.

## Cargo and workflow authority

- `scripts/verify-publish-order.py` loads root `cargo metadata --no-deps` plus
  the two provider manifests separately. It requires exactly the root packages
  except `amari-wasm`, plus both providers, and checks every normal/build
  internal dependency is in a strictly earlier tier.
- `scripts/publish-crate-dir.sh` is the single directory mapping used by the
  workflow and verifier: root for `amari`, vendor paths for providers, and the
  crate name for other packages. The verifier compares this mapping with
  Cargo's `manifest_path`.
- After the optional workspace version bump, every crate is published at its
  **actual Cargo version**. The input version is not applied to providers.
- Provider dry-run and publication arguments include `--features vendored`.
  Other crates retain their existing behavior. Per-crate dry-runs remain in
  place; a full later-tier dry-run is not possible before internal predecessors
  are published.
- `scripts/verify-workflow-crates.sh` and
  `scripts/verify-publish-test-scope.py` retain their existing policy roles and
  become provider-aware rather than treating vendor packages as accidental
  extras.

## Registry preflight

`python3 scripts/verify-publish-order.py --registry-preflight` first performs
the offline metadata/order checks, then reads each scheduled crate's exact
sparse-index JSONL record with Python's standard `json` and `urllib` libraries:

- missing exact version: allowed, publication is needed;
- existing non-yanked exact version: allowed, the existing loop skips it;
- existing yanked exact version: fail before any registry write;
- HTTP error, timeout, malformed record, or other lookup failure: fail closed.

The workflow runs this preflight after any workspace bump and before the first
publish/dry-run step. Gate B can run the same read-only command on the exact
release checkout before approving a tag. The preflight does not claim future
dependency availability or package-build success; tier ordering and per-crate
dry-runs provide those separate checks.

This is deliberately a small exact-record reader, not a general registry
protocol implementation. There are no retries, mirror settings, index writes,
or custom publication protocols.

## Verification

- Baseline RED: the provider-aware verifier rejects the current 28-crate
  schedule and missing provider directory mapping.
- GREEN: static verification reports **11 tiers / 30 crates**, all manifest
  paths and dependency edges valid.
- Sparse fixtures distinguish missing, published, yanked, and lookup failure;
  a live read-only preflight records actual current registry state without
  treating absent providers or `amari-rewrite-macros` as errors.
- `amari-z3-sys` vendored dry-run is attempted and reported exactly.
  `amari-z3` remains expected to stop at registry resolution until sys is
  published under Gate B; no bypass or second Z3 provider is introduced.
- Existing version-sync, release-metadata, workflow-policy, fmt, whitespace,
  and provider-invariant checks pass. Full GitHub CI remains required.

## Non-goals and release boundary

- No crates.io/npm publication, tag, workflow dispatch, version bump, or
  trusted-publisher change.
- No Z3 source/build-system redesign, provider version change, new workspace
  membership, host solver fallback, or second Z3 archive/provider.
- No new release protocol framework or broad rewrite of the existing publish
  workflow. The current tier polling and per-crate Cargo commands remain.
- No claim that scheduling is publication or that the aggregate Thue release
  is shipped. Actual provider publication occurs only in the later approved
  release sequence after Gate A and Gate B.
