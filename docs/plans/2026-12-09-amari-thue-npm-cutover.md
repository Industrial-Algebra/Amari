# Amari Thue npm Cutover Implementation Plan

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Make `@industrialalgebra/amari-wasm` the sole npm publication target for Amari 0.25.0 Thue without maintaining the legacy package or introducing parser work.

**Architecture:** Change package/build identity at the existing `wasm-pack` and JSON boundaries. Verify generated artifacts with Node's JSON parser and npm/tar themselves. Keep Cargo synchronization, discovery, consumers, and release operations outside this PR.

**Tech Stack:** npm package metadata, `wasm-pack`, GitHub Actions, Bash, Python 3 standard-library JSON for fixtures, Node.js for generated artifact assertions.

**Design:** `docs/plans/2026-12-09-amari-thue-npm-cutover-design.md`

---

### Task 1: New-scope-only version synchronization

**Files:**
- Modify: `scripts/test-version-sync.sh`
- Modify: `scripts/version-sync.sh`

**Step 1: Write the failing fixture**

Add both requirements to each package fixture and to the lockfile's
`packages[""].dependencies`:

```json
"@industrialalgebra/amari-wasm": "^0.23.0",
"@justinelliottcobb/amari-wasm": "^0.24.1"
```

After `version-sync.sh set 0.24.0`, assert in every manifest and lock root:

```python
assert root["dependencies"]["@industrialalgebra/amari-wasm"] == "^0.24.0"
assert root["dependencies"]["@justinelliottcobb/amari-wasm"] == "^0.24.1"
assert root["dependencies"]["unrelated"] == "^9.8.7"
```

After the later bump to 0.25.0, make the new-scope lock-root pin stale and
require `verify 0.25.0` to fail. Restore it before the final fixture success.

**Step 2: Observe RED**

Run: `scripts/test-version-sync.sh`

Expected: FAIL because the baseline advances the legacy requirement and does
not advance the new requirement or inspect the lock-root dependency section.

**Step 3: Implement the minimal JSON change**

In the existing inline Python, process both the top-level package object and
`packages[""]`. In each object's `dependencies`, `devDependencies`,
`peerDependencies`, and `optionalDependencies`, update/verify only
`@industrialalgebra/amari-wasm`. Preserve the existing stable-version and
`latest` behavior. Do not add a Cargo helper or alter Cargo synchronization.

**Step 4: Observe GREEN**

Run: `scripts/test-version-sync.sh`

Expected: `version-sync fixture passed`, exit 0. The new requirement advances;
the legacy pin and unrelated requirements are unchanged.

**Step 5: Commit**

```bash
git add scripts/test-version-sync.sh scripts/version-sync.sh
git commit --no-verify -m "fix: synchronize only Thue npm requirements"
```

### Task 2: Producer package and workflow identity

**Files:**
- Create: `scripts/test-npm-package-scope.py`
- Modify: `amari-wasm/package.json`
- Modify: `.github/workflows/ci.yml`
- Modify: `.github/workflows/publish.yml`
- Modify: `build-release.sh`

**Step 1: Write the failing producer control**

Use Python `json` and exact text checks to require:

- source `package.json.name == "@industrialalgebra/amari-wasm"`;
- all three package build scripts contain `--scope industrialalgebra`;
- `build-release.sh`, CI, and publish contain no `--scope amari` or
  `--scope justinelliottcobb` and contain the new scope at every active build;
- publish uses `--registry=https://registry.npmjs.org` for its npm existence
  check and `npm publish --ignore-scripts --access public`.

The control is a bounded check of known repository files, not a YAML parser.

**Step 2: Observe RED**

Run: `python3 scripts/test-npm-package-scope.py`

Expected: FAIL on the baseline source package name and producer scopes.

**Step 3: Implement the minimal identity changes**

Rename the source package and replace active build scopes with
`industrialalgebra`. Before artifact upload, parse each generated
`pkg*/package.json` and assert the exact new name and equality with the source
package version. In `publish-npm`, replace the package-name mutation with the
same fail-closed assertion. Add the explicit npmjs registry to view/publish.
Do not change Rust crate publication jobs.

**Step 4: Observe GREEN**

Run: `python3 scripts/test-npm-package-scope.py`

Expected: exit 0 with one success line. Also run `bash -n build-release.sh`.

**Step 5: Commit**

```bash
git add scripts/test-npm-package-scope.py amari-wasm/package.json \
  .github/workflows/ci.yml .github/workflows/publish.yml build-release.sh
git commit --no-verify -m "chore: target Thue npm package scope"
```

### Task 3: Publication and package documentation

**Files:**
- Modify: `amari-wasm/README.md`
- Modify: `docs/development/PUBLISHING.md`
- Modify: `docs/development/VERSION_MANAGEMENT.md`
- Modify: `CHANGELOG.md`

**Step 1: Correct the contract**

Document only `@industrialalgebra/amari-wasm` for Thue and later. State that
`@justinelliottcobb/amari-wasm@0.24.1` remains unchanged and unsupported for
later releases. Version management tracks the new scope only; it does not
advance legacy pins.

Replace old `@amari/core` npm references with the actual package. Describe a
manual 2FA bootstrap from an exact approved Git ref/resolved commit, with an
exact tarball filename, SHA-256, required JS/WASM/declaration files, and
npmjs.com absence evidence. After the package exists, configure Trusted
Publishers for `Industrial-Algebra/Amari` + `publish.yml`, environment blank.
Later OIDC runs rebuild from an approved workflow ref and do not reuse the
bootstrap tarball. Keep Node 24/npm >=11.5.1 and ignore-scripts requirements.

**Step 2: Verify documentation syntax and scope**

Run `bash -n` on every Bash block in `PUBLISHING.md`, and run the producer and
version-sync controls. Search the changed files for stale `@amari/core` and
old-scope publication instructions. Historical mentions of the legacy package
are allowed only to state that it remains at 0.24.1.

**Step 3: Commit**

```bash
git add amari-wasm/README.md docs/development/PUBLISHING.md \
  docs/development/VERSION_MANAGEMENT.md CHANGELOG.md
git commit --no-verify -m "docs: record Thue npm publication cutover"
```

### Task 4: Engineering verification and scope audit

**Files:**
- No additional source changes expected.

**Step 1: Run static controls**

Run, from the worktree root:

```bash
python3 scripts/test-npm-package-scope.py
scripts/test-version-sync.sh
scripts/version-sync.sh verify 0.24.1
python3 scripts/verify-publish-test-scope.py
scripts/verify-workflow-crates.sh
python3 scripts/verify-release-metadata.py
python3 scripts/verify-publish-order.py
python3 scripts/verify-amari-binary-owner.py
python3 scripts/verify-discovery-ci-sharding.py
cargo +stable fmt --all -- --check
git diff --check origin/develop...HEAD
```

Record exact argv and status. Existing known exclusions remain explicit; do
not run `run_all_tests.sh`, `amari-gpu` runtime tests, or catalog generation.

**Step 2: Build all WASM targets**

Use a fresh target directory under `/home/elliotthall/tmp` and stable Rust.
Run web, Node, and bundler builds with the new scope. Parse all three generated
package manifests and require the exact new name and source version equality.

**Step 3: Pack and inspect**

From `amari-wasm/pkg`, run `npm pack --json --pack-destination` into a fresh
temporary directory. Require report name `@industrialalgebra/amari-wasm`,
version `0.24.1`, and the actual reported tarball filename. Inspect that exact
archive with `tar -tzf` and require `package/package.json`,
`package/amari_wasm.js`, `package/amari_wasm_bg.wasm`, and
`package/amari_wasm.d.ts`. Record SHA-256 as engineering evidence only.

Do not publish, approve a bootstrap artifact, or treat this as Thue 0.25.0.

**Step 4: Audit the diff**

Require no changes under `amari-discovery/`, no `Cargo.toml` changes, and no
consumer manifests/imports/mocks/lockfiles. Confirm the only lockfile touched
is the inline fixture inside `scripts/test-version-sync.sh`, not a real
consumer lockfile.

### Task 5: Independent review and operator handoff

Open a PR to `develop` with the design, non-goals, RED/GREEN evidence, artifact
identity, archive contents, and explicit statement that no release occurred.
Dispatch a fresh `reviewer` on `openai-codex` / `gpt-6.2-sol`, thinking high.
Review is limited to this narrow diff and bounded reproductions; findings are
inline first, summary second. Stop at the 12-round breaker if not converged.

After zero P1/P2, rerun affected controls at the final HEAD, require GitHub CI
green, update the PR body through `gh api ... -X PATCH -F body=@file`, and hand
the exact PR/head to the operator. Do not merge, tag, dispatch, configure
trusted publishing, or publish. Consumer and discovery work remain separate.
