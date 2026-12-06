# Amari npm namespace migration — stage 1 implementation plan

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Prepare `@industrialalgebra/amari-wasm` and its trusted-publishing pipeline while preserving the existing `@justinelliottcobb/amari-wasm` consumer path until the approved manual-2FA bootstrap.

**Architecture:** Stage 1 changes only the package identity, publish workflow, publishing docs, version-sync recognition, and amari-discovery's transition handling. Discovery inspects both package names, resolves lock evidence per package identity, and emits new plans using the new namespace. Consumer manifests/imports/lockfiles remain stage 2 after the package exists on npm.

**Tech Stack:** npm/wasm-pack, GitHub Actions OIDC, Rust, Bash, existing repository verifiers.

---

### Task 1: Package and trusted-publishing identity

**Files:** `amari-wasm/package.json`, `.github/workflows/publish.yml`, `docs/development/PUBLISHING.md`.

1. Change the package name to `@industrialalgebra/amari-wasm` and wasm-pack scopes to `industrialalgebra`.
2. Update build-wasm and publish-npm generated package identity to the same scope; retain GitHub-hosted `id-token: write`, Node 24, npm ≥11.5.1, and `npm publish --ignore-scripts --access public` exactly in the Ijima pattern.
3. Document that the initial approved publication is a **manual 2FA bootstrap** because the new package does not yet exist. After it exists, link npm Trusted Publishers to `Industrial-Algebra/Amari` + `publish.yml`; subsequent releases use OIDC. Do not claim the link or publication has occurred.
4. No workflow dispatch, publication, version bump, or consumer lockfile edit.

### Task 2: Dual-scope discovery with TDD

**Files:** `amari-discovery/src/inspect/npm.rs`, `inspect/npm/typescript.rs`, `planner/plan.rs`, `commands/recommend.rs`, focused tests/fixtures.

1. **RED:** add coverage proving both scopes are recognized in package.json imports and v2/v3 lockfiles, lock resolution stays bound to the dependency's package identity, old consumers remain applicable, and generated plans use only `@industrialalgebra/amari-wasm`.
2. Iterate both names during manifest and lock inspection. Resolve each dependency against its own `node_modules/<scope>` entry; do not merge old/new versions into one ambiguous set.
3. Preserve existing legacy tests. New plans and recommendation prerequisites use the new package as migration authority; ranking/inspection accepts either installed scope during transition.
4. Run focused npm inspection/recommendation/planner tests and warning-denied discovery Clippy/rustdoc.

### Task 3: Transition-aware version sync and docs

**Files:** `scripts/version-sync.sh`, `docs/development/VERSION_MANAGEMENT.md`, `amari-wasm/README.md`, `CHANGELOG.md`.

1. Version-sync updates either scoped requirement during transition and rejects stale versions for both; the published package identity is only the new scope.
2. Document stage 1 vs stage 2: consumer manifests/imports/lockfiles migrate after the bootstrap package exists. Keep current consumer manifests untouched.
3. Add an `[Unreleased]` migration note with the two-stage sequence and no-publication boundary.

### Task 4: Verification and handoff

1. Run discovery focused tests plus default/all-features suites, warning-denied Clippy/rustdoc, fmt, whitespace, publish workflow policy/crates, version-sync, release metadata, publish order, sharding, and catalog zero drift.
2. Build wasm-pack web/node/bundler artifacts with the new scope and assert every generated `package.json` is `@industrialalgebra/amari-wasm`; do not publish.
3. Confirm no consumer manifest/import/lockfile changed in stage 1 and `@industrialalgebra/amari-wasm` remains absent until Gate B.
4. Independent `gpt-6.2-sol` review, zero P1/P2, then PR-final evidence and operator merge.

## Stage 2 (separate, after bootstrap)

Update all consumer manifests/imports/mocks/lockfiles from `@justinelliottcobb/amari-wasm` to the now-existing `@industrialalgebra/amari-wasm`, run clean registry installs and examples-suite verification, and configure/verify the trusted-publisher link for later releases. Stage 2 is not part of this PR.
