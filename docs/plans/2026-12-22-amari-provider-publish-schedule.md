# Amari Provider-First Publication Schedule Implementation Plan

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Add both Z3 providers to a verified 11-tier / 30-crate publication schedule with independent versions, vendor paths, vendored package checks, and a fail-closed registry preflight.

**Architecture:** Use Cargo metadata as the package/dependency authority and the existing tiered publish workflow. Keep provider manifests outside the root workspace. Add only a small exact sparse-index JSONL preflight; do not build a release framework or protocol parser.

**Tech Stack:** Bash, Python 3 standard library (`json`, `urllib`, `subprocess`), Cargo metadata/publish dry-run, GitHub Actions YAML.

**Design:** `docs/plans/2026-12-22-amari-provider-publish-schedule-design.md`

---

### Task 1: Provider-aware static verifier and preflight tests

**Files:**
- Modify: `scripts/verify-publish-order.py`
- Create: `scripts/test-publish-order.py`
- Create: `scripts/publish-crate-dir.sh`

**Step 1: Add provider-aware checks before changing the workflow**

Load these metadata sets:

```text
cargo metadata --no-deps --format-version 1
cargo metadata --no-deps --format-version 1 --manifest-path vendor/z3-sys/Cargo.toml
cargo metadata --no-deps --format-version 1 --manifest-path vendor/z3/Cargo.toml
```

Require the scheduled set to equal root packages except `amari-wasm`, plus
both providers. Check all normal/build dependency tier edges and compare each
crate's directory from `publish-crate-dir.sh` with Cargo's `manifest_path`.
Refactor the script into callable static-verification and preflight functions
with `main()` guarded by `__main__`.

**Step 2: Add the failing controls**

`scripts/test-publish-order.py` must:

- invoke the static verifier and require 11 tiers / 30 crates with sys before
  z3 before `amari-rewrite`;
- assert directory mapping for root, ordinary crate, and both vendor crates;
- use fake sparse-index responses to accept missing and non-yanked versions,
  reject yanked versions, and fail on malformed JSON or `URLError`;
- prove preflight runs only after static tier validation.

**Step 3: Observe RED**

Run `python3 scripts/test-publish-order.py` and
`python3 scripts/verify-publish-order.py`.

Expected: the current 28-crate workflow is rejected for missing providers and
missing directory mapping. This is the intended baseline failure.

**Step 4: Implement minimal static support**

Add `publish-crate-dir.sh` with exact root/ordinary/vendor outputs and make it
executable. Add sparse-index preflight using standard `json` + `urllib` with a
10-second per-record timeout, no retries, and explicit missing/published/
yanked/lookup-failure outcomes. Do not run the live preflight yet.

**Step 5: Observe the remaining RED and commit the verifier state**

The static verifier remains red until Task 2 updates the workflow. Fixture
unit tests for the preflight helper pass independently. Commit only when the
intended failure is captured and `git diff --check` passes.

### Task 2: Provider-first workflow and policy wiring

**Files:**
- Modify: `.github/workflows/publish.yml`
- Modify: `scripts/verify-workflow-crates.sh`
- Modify: `scripts/verify-publish-test-scope.py`

**Step 1: Add provider tiers and directory/version authority**

Prepend these tiers:

```bash
"amari-z3-sys"
"amari-z3"
```

Use `scripts/publish-crate-dir.sh "$crate"` for each package directory. Replace
input-version fallback with `TARGET_VERSION="$ACTUAL_VERSION"` after the
optional workspace bump. Keep the existing sparse-index polling and per-crate
dry-runs.

Add provider-specific `--features vendored` to dry-run and actual Cargo publish
arguments without changing other crates or introducing another provider.

**Step 2: Add write-blocking registry preflight**

After any workspace bump and before the publish loop, run:

```bash
python3 scripts/verify-publish-order.py --registry-preflight
```

A yanked scheduled version or lookup failure must prevent the first registry
write. Existing absent versions remain allowed.

**Step 3: Update existing policy checks**

Make `verify-workflow-crates.sh` explicitly expect providers outside the root
workspace. Make `verify-publish-test-scope.py` require provider tiers, actual
version authority, provider vendored arguments, and the preflight before the
publish loop while retaining all existing smoke/toolchain/npm policies.

**Step 4: Observe GREEN**

Run:

```bash
python3 scripts/test-publish-order.py
python3 scripts/verify-publish-order.py
scripts/verify-workflow-crates.sh
python3 scripts/verify-publish-test-scope.py
python3 scripts/verify-release-metadata.py 0.24.1
scripts/version-sync.sh verify 0.24.1
cargo +stable fmt --all -- --check
git diff --check
```

Expected: static schedule is 11 tiers / 30 crates; all controls pass.

**Step 5: Commit**

```bash
git add scripts/verify-publish-order.py scripts/test-publish-order.py \
  scripts/publish-crate-dir.sh .github/workflows/publish.yml \
  scripts/verify-workflow-crates.sh scripts/verify-publish-test-scope.py
git commit --no-verify -m "feat: schedule Z3 providers before workspace crates"
```

### Task 3: Release documentation and current evidence

**Files:**
- Modify: `docs/development/PUBLISHING.md`
- Modify: `docs/development/VERSION_MANAGEMENT.md`
- Modify: `docs/releases/v0.25.0-rewrite-feature-gates.md`
- Modify: `CHANGELOG.md`

Document 11 tiers / 30 crates, provider order and independent versions, vendor
paths, vendored dry-runs, actual-version handling, and the read-only preflight
command for Gate B. Distinguish scheduling from publication. Preserve the
unpublished provider state, internal `amari-rewrite-macros` ordering, npm
bootstrap sequence, and all Gates A/B. Do not rewrite historical Task 55
failures as if they had succeeded.

Run all documentation Bash blocks through `bash -n`, and `git diff --check`.
Commit with `docs: record provider-first publication schedule`.

### Task 4: Read-only registry and provider package evidence

**Step 1: Live registry preflight**

Run `python3 scripts/verify-publish-order.py --registry-preflight`. Record exact
published/missing/yanked/error states. Absent providers and internal
`amari-rewrite-macros` are expected; a yanked scheduled version or lookup error
is a stop, not something to bypass.

**Step 2: Provider dry-runs**

With fresh target directories under `/home/elliotthall/tmp`:

```bash
cd vendor/z3-sys
cargo +stable publish --dry-run --allow-dirty --features vendored
```

Record archive/build results exactly. Then attempt the same for `vendor/z3`.
The latter is expected to stop at registry resolution until sys is published
under Gate B. Do not use `--no-verify`, alternate providers, host solvers,
manual archive copying, or actual `cargo publish`.

**Step 3: Final scope and static audit**

Rerun Task 2's controls, provider feature/default graph invariants, fmt, and
whitespace. Require no Z3 source changes, no workspace membership change, no
version bump, no tag/dispatch/publication, and no unrelated diffs. Open a PR to
`develop` with the design, RED/GREEN controls, preflight state, provider dry-run
evidence, and explicit remaining blockers.

### Task 5: Independent review and handoff

Dispatch a fresh `reviewer` on `openai-codex` / `gpt-6.3-astra`, thinking high.
Review findings go inline first, summary second; convergence requires zero
P1/P2 and the breaker is 12 rounds. Remediate directly with RED→GREEN controls.
After convergence, rerun affected controls at final HEAD, require GitHub CI
green, update the PR body through `gh api`, and hand the exact PR/head to the
operator. Do not merge, tag, dispatch, or publish. Provider publication belongs
only to the later approved Thue release sequence.
