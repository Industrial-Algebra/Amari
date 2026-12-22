# Amari provider-first 30-crate publication schedule design

**Date:** 2026-12-22
**Status:** revised after independent plan review round 1
**Base:** `0121eea0fc25261e38529a08a884fd948a207a85`

## Outcome

Extend the existing crates.io publication workflow from **9 tiers / 28 crates**
to **11 tiers / 30 crates**, without changing provider source or publishing in
this PR:

1. exactly `amari-z3-sys` (currently 0.11.0, `vendor/z3-sys`);
2. exactly `amari-z3` (currently 0.20.2, `vendor/z3`);
3. the original nine tiers in their existing order, ending with `amari`.

The providers remain excluded from the root Cargo workspace and keep
independent versions. No workspace membership or provider source change is
allowed.

## Cargo and workflow authority

- `scripts/verify-publish-order.py` loads root `cargo metadata --no-deps` plus
  each provider manifest separately. It requires exactly root packages except
  `amari-wasm`, plus both providers, and validates all normal/build internal
  dependency edges. Regression controls pin the exact first two tiers, the
  original nine-tier suffix, and `amari` last.
- `scripts/publish-crate-dir.sh` is the single directory mapping used by the
  workflow and verifier: root for `amari`, vendor paths for providers, crate
  name otherwise. The verifier compares it with Cargo's `manifest_path`.
- After the optional workspace bump, every crate uses its **actual Cargo
  version**; the input version never overrides independent provider versions.
- Provider dry-run and publish commands use `--features vendored` and
  `env -u Z3_SRC_SOURCE_DIR`. The same environment guard applies to local
  evidence and the release compile check. No host archive, second provider, or
  alternate Z3 source is allowed.
- `scripts/verify-workflow-crates.sh` and
  `scripts/verify-publish-test-scope.py` become provider-aware while retaining
  their existing policy roles. Offline fixtures run in PR CI, not only locally.

## One exact-record classifier

`scripts/crates_index.py` is the only sparse-index state classifier used by
preflight, skip decisions, and index polling. It uses Python `json` + `urllib`
with a 10-second timeout and no retries:

- HTTP 404, or valid HTTP 200 JSONL without the exact version: `missing`;
- valid HTTP 200 JSONL with the exact name/version and `yanked: false`:
  `published`;
- exact record with `yanked: true`: hard error;
- any other HTTP/transport status, timeout, malformed JSON, wrong name, or
  missing/non-boolean `yanked`: hard error.

This is an exact-record reader, not a general registry protocol. It does not
implement mirrors, writes, or Cargo semantics.

`--registry-preflight` applies that classifier to every scheduled package after
static Cargo metadata/order checks. The publish loop calls the same classifier
again for skip decisions and boundary polling, so an error or yank after a
successful preflight also stops the job. Polling retries only `missing`, never
an error. The old `curl -sf | grep` classifier is removed.

Existing non-yanked presence proves only registry presence. At Gate B, any
unexpected existing provider version requires operator confirmation against
approved prior publication evidence before it can be treated as a recovery
skip. Both preflight and the publish loop enforce this with
`PROVIDER_RECOVERY_APPROVED=true`; without that explicit approval, an existing
provider version fails closed rather than being skipped. Only the hosted
`provider_recovery_approved` dispatch input sets that variable for both
preflights and the loop; an actual tag push never implies approval, including
versions that appear after Gate B. Presence alone is not provenance or
compatibility evidence.

## Gate every applicable registry write

- Distinguish actual tag pushes from manual dispatches that happen to select a
  tag ref. `publish-crates` uses:

  ```yaml
  if: ${{ github.event.inputs.publish_crates == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')) }}
  ```

  `build-wasm` uses the equivalent npm condition. Manual tag-ref dispatch with
  both inputs false cannot enable either publisher.
- The existing `validate` job runs `--registry-preflight` only when
  `publish_crates == 'true'` **or** the event is an actual tag push
  (`github.event_name == 'push' && startsWith(...)`). An explicitly npm-only
  dispatch, including one targeting a tag ref, skips the crates preflight.
- `publish-crates` depends on `validate` and retains a second preflight after
  any workspace bump and before its first dry-run/write.
- `publish-npm` depends on both `validate` and `publish-crates`. Under
  `!cancelled()`, it requires `validate` success and a `publish-crates` result of
  either `success` or `skipped`, plus the npm input or actual tag-push
  condition. Thus combined npm publication waits for successful crates
  publication, while npm-only dispatch runs when the crates job is skipped.
  A second-preflight failure prevents both writers.
- Gate B for the **manual Thue npm bootstrap** must include a successful
  read-only `--registry-preflight` on the exact approved `master` checkout
  before approving the npm write. It is mandatory, not optional.
- Per-crate dry-runs remain because later tiers cannot all be dry-run before
  their internal predecessors exist. Preflight does not claim future dependency
  availability or package-build success.

## Verification

- Baseline RED: provider-aware static checks reject the 28-crate schedule and
  missing directory mapping; the old loop accepts curl errors/yanked records.
- GREEN: static checks report **11 tiers / 30 crates**, exact tier suffix and
  manifest paths valid. Offline CI fixtures prove HTTP 404 vs 403/429/500,
  transport errors, malformed/wrong records, yanks, and post-preflight changes.
  A dispatch truth table covers branch/tag manual refs versus actual tag pushes,
  initial-success/second-preflight-failure blocks both writers, and operator
  cancellation stops npm publication.
- `amari-z3-sys` vendored dry-run must succeed with `Z3_SRC_SOURCE_DIR` unset.
  `amari-z3` is expected to stop only at missing-sys registry resolution; any
  other failure is a stop. No `--no-verify` bypass is allowed.
- Live preflight records actual registry state read-only. Current absence of
  providers and `amari-rewrite-macros` is allowed; unexpected existing provider
  versions require Gate B confirmation.
- Existing version-sync, release metadata, workflow policy, provider graph,
  fmt, and whitespace checks pass. Full GitHub CI is required.

## Non-goals and release boundary

- No crates.io/npm publication, tag, workflow dispatch, version bump, or
  trusted-publisher change in this PR.
- No Z3 source/build-system redesign, host fallback, second archive/provider,
  or general release protocol framework.
- No claim that scheduling is publication or that Thue is shipped. Actual
  provider publication occurs only in the later approved release sequence
  after Gates A and B.
