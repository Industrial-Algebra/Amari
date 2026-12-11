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

Add both requirements plus the existing unrelated control to each package
fixture and to the lockfile's `packages[""].dependencies`:

```json
"@industrialalgebra/amari-wasm": "^0.23.0",
"@justinelliottcobb/amari-wasm": "^0.24.1",
"unrelated": "^9.8.7"
```

After `version-sync.sh set 0.24.0`, assert in every manifest and lock root:

```python
assert root["dependencies"]["@industrialalgebra/amari-wasm"] == "^0.24.0"
assert root["dependencies"]["@justinelliottcobb/amari-wasm"] == "^0.24.1"
assert root["dependencies"]["unrelated"] == "^9.8.7"
```

After the later bump to 0.25.0, while Cargo and all other metadata are still
valid, make only the new-scope lock-root pin stale. Require `verify 0.25.0` to
fail with a diagnostic naming `packages[""].dependencies` and the stale pin.
Restore it and re-verify successfully before the existing stale-Cargo test.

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
- Create: `scripts/check-npm-version.sh`
- Modify: `amari-wasm/package.json`
- Modify: `.github/workflows/ci.yml`
- Modify: `.github/workflows/publish.yml`
- Modify: `build-release.sh`

**Step 1: Write the failing producer control**

Use Python `json` and exact text checks to require:

- source `package.json.name == "@industrialalgebra/amari-wasm"`;
- each known `wasm-pack build` invocation has exactly one `--scope` value,
  and that complete value is `industrialalgebra` (not a prefix such as
  `industrialalgebra-sandbox`);
- publish calls `scripts/check-npm-version.sh` and uses both
  `--registry=https://registry.npmjs.org` and `--scope=@industrialalgebra` on
  the full `npm publish --ignore-scripts --access public` command; the check
  script's actual `npm view` command carries the same explicit registry and
  scope plus `--prefer-online --no-offline` and a newly created private
  `--cache` directory cleaned on exit, and first validates effective registry
  configuration;
- generated identity checks name `pkg/package.json`,
  `pkg-node/package.json`, and `pkg-bundler/package.json` explicitly.

The control is a bounded check of known repository files, not a YAML parser.
It also executes `check-npm-version.sh` with a stubbed `npm` for exact-version
success, confirmed E404, E503, and a wrong-version success. Before any view,
the script must require `npm config get registry` to return npmjs.com and
`npm config get @industrialalgebra:registry` to return npm's literal `undefined`
or npmjs.com (accepting only the normal trailing-slash spelling). Test unset
and explicit-npmjs scoped config, scoped/default mirrors, and failed config
lookups. Mirrors and lookup failures exit nonzero without invoking `npm view`.
An alternate `scope=@other` plus `@other:registry=<mirror>` regression case
must still record `--scope=@industrialalgebra` on the actual view argv. A
cache-only offline E404 case must not produce `version-exists=false`; the
command must attempt a live lookup with `--prefer-online --no-offline` and a
fresh private cache. A real seeded-cache/closed-proxy control must produce a
network error and no `version-exists=false`, not stale-cache E404.
The tests check recorded argv and `GITHUB_OUTPUT`; E503 and wrong-version
success must exit nonzero without writing `version-exists=false`.

**Step 2: Observe RED**

Run: `python3 scripts/test-npm-package-scope.py`

Expected: FAIL on the baseline source package name and producer scopes.

**Step 3: Implement the minimal identity changes**

Rename the source package and replace active build scopes with
`industrialalgebra`. Before artifact upload, parse each of the three explicitly
named generated manifests and assert the exact new name and equality with the
source package version. In `publish-npm`, replace the package-name mutation
with the same fail-closed assertion. Add the explicit npmjs registry to
publish. Do not change Rust crate publication jobs.

Add `check-npm-version.sh` and call it from the existing workflow check. It
first validates the effective default and scoped registries as above. A
zero-status `npm view` must print exactly the expected version and append
`version-exists=true`; a nonzero result appends `version-exists=false` only
when output contains the exact line `npm error code E404` from a lookup using
`--prefer-online --no-offline`; every other result exits nonzero. Because the workflow step fails, E503 cannot reach the
conditional publish step. Remove the workflow's stale `NPM_TOKEN` fallback
comment; do not add a token fallback.

**Step 4: Observe GREEN**

Run: `python3 scripts/test-npm-package-scope.py`

Expected: exit 0 with one success line, including all stubbed registry cases.
Run `bash -n build-release.sh` and `bash -n scripts/check-npm-version.sh` as
separate commands.

**Step 5: Commit**

```bash
git add scripts/test-npm-package-scope.py scripts/check-npm-version.sh \
  amari-wasm/package.json .github/workflows/ci.yml \
  .github/workflows/publish.yml build-release.sh
git commit --no-verify -m "chore: target Thue npm package scope"
```

### Task 3: Publication and package documentation

**Files:**
- Modify: `amari-wasm/README.md`
- Modify: `docs/development/PUBLISHING.md`
- Modify: `docs/development/VERSION_MANAGEMENT.md`
- Modify: `build-release.sh`
- Modify: `CHANGELOG.md`

**Step 1: Correct the contract**

Document only `@industrialalgebra/amari-wasm` for Thue and later. State that
`@justinelliottcobb/amari-wasm@0.24.1` remains unchanged and unsupported for
later releases. Version management tracks the new scope only; it does not
advance legacy pins.

Rewrite the publishing guide around the repository's actual gated lifecycle,
not its stale direct-release recipes. Remove ungated `release.sh`, workflow
dispatch, direct `npm publish`, automatic consumer-migration, and unimplemented
`NPM_TOKEN` fallback claims. Replace `build-release.sh` tag/push advice with a
pointer to the reviewed release process. Replace old `@amari/core` references
with the actual package.

Document the same effective default/scoped registry validation for manual
bootstrap, retaining explicit npmjs.com E404 absence evidence in Gate B
preflight. `--registry` alone is not treated as sufficient because scoped
configuration can override it; both manual `npm view` and `npm publish` also
pass `--scope=@industrialalgebra` so an alternate npm `scope` cannot redirect
them. Document this exact bootstrap order: separate version bump and Gate
A-approved production merge; Gate B approval of the exact `master` commit,
tarball, digest, manual 2FA publication, and subsequent tag; manual publish
and public verification of the exact version; only then push the authorized
tag. Every publication Bash block starts `set -euo pipefail`. The tag block
verifies live presence, creates the tag, verifies its resolved commit equals
the approved commit, and only then pushes. Explain
that the tag-triggered npm job must see the existing version and skip, while
Rust publication proceeds. After the package exists, configure Trusted
Publishers for `Industrial-Algebra/Amari` + `publish.yml`, environment blank.
Later OIDC runs rebuild from an approved workflow ref and do not reuse the
bootstrap tarball. Keep Node 24/npm >=11.5.1 and ignore-scripts requirements.

**Step 2: Verify documentation syntax and scope**

Run `bash -n` on every Bash block in `PUBLISHING.md`, and run the producer and
version-sync controls. Search active instructions for stale `@amari/core`,
old-scope publication instructions, automatic consumer migration, and token
fallbacks; dated `CHANGELOG.md` entries are historical and excluded from the
mechanical sweep. Historical mentions of the legacy package are allowed only
to state that it remains at 0.24.1 and unsupported for later releases.

**Step 3: Commit**

```bash
git add amari-wasm/README.md docs/development/PUBLISHING.md \
  docs/development/VERSION_MANAGEMENT.md build-release.sh CHANGELOG.md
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
python3 scripts/verify-release-metadata.py 0.24.1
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
archive and require `package/package.json`, `package/amari_wasm.js`,
`package/amari_wasm_bg.wasm`, and `package/amari_wasm.d.ts`. Parse the archived
`package/package.json` with Python `tarfile` + `json` and assert its exact name
and version. Record SHA-256 as engineering evidence only.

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
