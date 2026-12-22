# Amari Provider-First Publication Schedule Implementation Plan

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Add both Z3 providers to a verified 11-tier / 30-crate publication schedule with independent versions, vendor paths, vendored checks, and one fail-closed registry classifier shared by preflight, skip, and polling.

**Architecture:** Use Cargo metadata and the existing tiered workflow. A small exact sparse-index reader is the only registry-state authority. Combined publication is gated through `validate`; npm-only dispatch remains independent. No release framework or general registry protocol.

**Tech Stack:** Bash, Python 3 standard library, Cargo metadata/publish dry-run, GitHub Actions.

**Design:** `docs/plans/2026-12-22-amari-provider-publish-schedule-design.md`

---

### Task 1: Exact classifier and provider-aware static checks

**Files:**
- Create: `scripts/crates_index.py`
- Create: `scripts/publish-crate-dir.sh`
- Modify: `scripts/verify-publish-order.py`
- Create: `scripts/test-publish-order.py`

**Step 1: Write failing offline controls**

Require these exact tiers: `[amari-z3-sys]`, `[amari-z3]`, then the original
nine tiers with `amari` last. Load root and provider manifests through Cargo
`metadata --no-deps`; require root packages except `amari-wasm` plus both
providers and all normal/build dependency edges valid. Compare directory
mapping with Cargo `manifest_path`.

Classifier fixtures must cover:

- HTTP 404 and valid HTTP 200 JSONL without the version → `missing`;
- exact record with boolean `yanked: false` → `published`;
- exact record with `yanked: true` → error;
- existing provider without `PROVIDER_RECOVERY_APPROVED=true` → error;
- the same existing provider with explicit recovery approval → `published`;
- HTTP 403/429/500, `URLError`, malformed JSON, wrong crate name, missing
  `yanked`, and non-boolean `yanked` → error.

**Step 2: Observe RED**

Run `python3 scripts/test-publish-order.py` and
`python3 scripts/verify-publish-order.py`. The current 28-crate schedule and
missing directory mapping must fail. Also reproduce the existing
`curl -sf | grep` loop treating a curl failure as missing and a yanked record as
published; do not carry that behavior forward.

**Step 3: Implement minimal support**

`crates_index.py` uses standard `json` + `urllib`, a 10-second timeout, no
retries, and exact name/version/boolean validation. It prints only `missing` or
`published` on valid results and exits nonzero on yanked/error.

`verify-publish-order.py` loads root and provider metadata separately and
exposes `--registry-preflight` after static validation. `publish-crate-dir.sh`
maps root, ordinary crates, and both vendor directories. No live network call
is needed for the fixture GREEN.

**Step 4: Verify helper fixtures and commit**

Fixture classifier tests pass; the static schedule remains RED until Task 2.
Run `git diff --check` before committing this intermediate state.

### Task 2: Provider-first workflow and shared loop classifier

**Files:**
- Modify: `.github/workflows/publish.yml`
- Modify: `.github/workflows/ci.yml`
- Modify: `scripts/verify-workflow-crates.sh`
- Modify: `scripts/verify-publish-test-scope.py`

**Step 1: Add exact provider tiers and directory/version authority**

Prepend singleton `amari-z3-sys` and `amari-z3` tiers. Resolve directories via
`scripts/publish-crate-dir.sh`. After any workspace bump, use
`TARGET_VERSION="$ACTUAL_VERSION"`; remove input-version fallback.

Provider dry-run and publish commands use `--features vendored` and
`env -u Z3_SRC_SOURCE_DIR`. Apply the environment guard to the release compile
check and subsequent local evidence.

**Step 2: Replace the fail-open loop classifier**

Remove `curl -sf | grep`. Skip decisions and `wait_for_index` call
`crates_index.py` through one shell `version_state` function. Capture classifier
failure explicitly with `|| return`/`|| exit` so `set -e` conditions cannot
convert it into absence. Poll only `missing`, retain the 300-second bound, and
abort yanked/error immediately, including changes after preflight.

After any workspace bump and before the first dry-run/write, run
`python3 scripts/verify-publish-order.py --registry-preflight`.

**Step 3: Gate combined publication and preserve npm-only dispatch**

Use actual tag pushes, not tag-shaped manual refs, in publication conditions:

```yaml
# publish-crates
if: ${{ github.event.inputs.publish_crates == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')) }}

# validate registry preflight
if: ${{ github.event.inputs.publish_crates == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')) }}

# build-wasm
if: ${{ github.event.inputs.publish_npm == 'true' || (github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')) }}
```

In `validate`, run the preflight immediately after static tier validation.
`publish-crates` depends on `validate` and retains its second preflight.

Change `publish-npm` to `needs: [validate, publish-crates]`. Under
`!cancelled()`, require all of:

- `needs.validate.result == 'success'`;
- `needs.publish-crates.result` is `success` or `skipped`;
- `github.event.inputs.publish_npm == 'true'` or an actual tag push.

This sequences combined npm after successful crates publication, prevents npm
when the second preflight fails, and preserves npm-only dispatch when the
crates job is skipped. Include a truth table for branch/tag manual dispatches,
actual tag pushes, both inputs false, initial preflight failure, initial
success followed by second-preflight failure, and operator cancellation.

**Step 4: Make policy and CI controls provider-aware**

Update `verify-workflow-crates.sh` for expected vendor extras. Extend
`verify-publish-test-scope.py` to require exact provider-first schedule,
actual-version handling, vendored/environment guards, shared classifier,
event-aware publication conditions, and validate/needs result gating. Add `python3 scripts/test-publish-order.py` to
PR CI beside the existing shell coverage check.

**Step 5: Observe GREEN**

Run the offline fixture, static verifier, workflow coverage/policy, version
sync, release metadata, fmt, and whitespace controls. Static output must be
**11 tiers / 30 crates**. Include a bounded loop harness or exact reproduction
proving a post-preflight yank/error cannot select publish or polling success.

**Step 6: Commit**

```bash
git add scripts/crates_index.py scripts/publish-crate-dir.sh \
  scripts/verify-publish-order.py scripts/test-publish-order.py \
  .github/workflows/publish.yml .github/workflows/ci.yml \
  scripts/verify-workflow-crates.sh scripts/verify-publish-test-scope.py
git commit --no-verify -m "feat: schedule Z3 providers before workspace crates"
```

### Task 3: Gate B and release documentation

**Files:**
- Modify: `docs/development/PUBLISHING.md`
- Modify: `docs/development/VERSION_MANAGEMENT.md`
- Modify: `docs/releases/v0.25.0-rewrite-feature-gates.md`
- Modify: `CHANGELOG.md`

Document exact 11-tier / 30-crate order, independent versions, vendor paths,
vendored/environment checks, and shared classifier. Make a successful
read-only `--registry-preflight` on the exact `master` checkout mandatory
before approving the manual Thue npm bootstrap. Preserve npm-only dispatch,
event-aware tag-push conditions, combined npm-after-crates sequencing, and
post-bump checks.

Require operator confirmation of any unexpected existing provider version
against approved prior publication evidence before allowing a recovery skip;
presence alone is not provenance. Both preflight and the publish loop require
`PROVIDER_RECOVERY_APPROVED=true` for an already-present provider version.
Expose the hosted `provider_recovery_approved` dispatch input through the
workflow environment for both preflights and the loop. An actual tag push never
implies approval, including provider versions appearing after Gate B. Preserve
historical Task 55 failures,
internal `amari-rewrite-macros` ordering, and Gates A/B. Scheduling is not
publication.

Run every changed documentation Bash block through `bash -n` and run
`git diff --check`. Commit with `docs: record provider-first release gates`.

### Task 4: Read-only registry and provider package evidence

**Step 1: Live registry preflight**

Run `python3 scripts/verify-publish-order.py --registry-preflight`. Record exact
published/missing/yanked/error states. Absent providers and
`amari-rewrite-macros` are expected; any yank or lookup failure stops work.
Unexpected existing provider versions are reported for operator confirmation,
not silently accepted as compatible.

**Step 2: Required sys dry-run**

With a fresh target and environment override removed:

```bash
cd vendor/z3-sys
env -u Z3_SRC_SOURCE_DIR cargo +stable publish --dry-run --allow-dirty --features vendored
```

Require package creation and extracted vendored verification to succeed. Any
other outcome blocks the schedule PR.

**Step 3: Expected z3 resolution boundary**

Attempt the corresponding `vendor/z3` dry-run with the same environment guard.
It is expected to stop only at missing-sys registry resolution until Gate B.
Distinguish that exact expected failure from all other failures. Do not use
`--no-verify`, host solvers, archive copying, or actual `cargo publish`.

**Step 4: Provider invariants and final static audit**

Rerun default/no-default graph checks proving zero Z3/cc/CMake backend
dependencies, SMT resolution of one provider pair and `z3-src 416.0.2`, single
`links="z3"` provider behavior, root exclusion of both vendor crates, and no
host fallback. Rerun all static/workflow controls, fmt, and whitespace. Require
no Z3 source edits, workspace membership change, version bump, tag, dispatch,
or publication.

Open a PR to `develop` with the design, RED/GREEN controls, live preflight
state, required sys dry-run success, exact z3 blocker, and remaining gates.

### Task 5: Independent review and handoff

Dispatch a fresh `reviewer` on `openai-codex` / `gpt-6.3-astra`, thinking high.
Findings go inline first, summary second; convergence requires zero P1/P2 and
the breaker is 12 rounds. Remediate directly with RED→GREEN controls. After
convergence, rerun affected controls at final HEAD, require GitHub CI green,
update the PR body through `gh api`, and hand the exact PR/head to the operator.
Do not merge, tag, dispatch, or publish. Provider publication belongs only to
the later approved Thue release sequence.
