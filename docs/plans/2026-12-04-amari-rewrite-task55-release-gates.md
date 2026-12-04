# Amari rewrite Task 55 publication, packaging, and CI contract

- **Unit:** Task 55 — audit publication, packaging, and CI matrices.
- **Depends on:** Tasks 50–54, merged through `1166e898`.
- **Followed by:** Task 56 feature-branch acceptance; aggregate 0.25.0 release gates remain separate.
- **Branch/worktree:** `feature/rewrite-0.25-task55`, `.worktrees/amari-rewrite-task55`.

## Verified premises (do not reclassify without new evidence)
- Workspace version/MSRV are 0.24.1/Rust 1.89; 0.25.0 is in flight.
- crates.io has `katakuri 0.2.0`; `cargo info katakuri --registry crates-io` succeeds.
- crates.io has no `borsalino-tensor`; its Git dependency cannot be restored to a registry-only dependency in this task. Borsalino 0.9.0/provider publication remains a release blocker.
- `cargo metadata --no-deps` lists 29 workspace packages and omits excluded vendor providers. Full `cargo metadata` is required to see `amari-z3` and `amari-z3-sys`.
- Provider versions are independent: `amari-z3 0.20.2`, `amari-z3-sys 0.11.0`; they must not be forced to Amari's workspace version.
- Both vendor crates contain registry artifacts including reserved `Cargo.toml.orig`; these are not source and block packaging.
- Publish tiers currently assume `dir == crate`; vendor providers require explicit directory mapping.

## Files (only these)
1. Modify `amari-rewrite/Cargo.toml`.
2. Modify `vendor/z3/Cargo.toml`.
3. Delete `vendor/z3/Cargo.toml.orig`, `vendor/z3/.cargo-ok`, and `vendor/z3/.cargo_vcs_info.json`.
4. Delete `vendor/z3-sys/Cargo.toml.orig`, `vendor/z3-sys/.cargo-ok`, and `vendor/z3-sys/.cargo_vcs_info.json`.
5. Modify `.github/workflows/publish.yml`.
6. Modify `.github/workflows/ci.yml`.
7. Modify `scripts/verify-publish-order.py`.
8. Modify `scripts/verify-release-metadata.py`.
9. Modify `scripts/verify-workflow-crates.sh`.
10. Add `scripts/verify-rewrite-release.py`.
11. Add `docs/releases/v0.25.0-rewrite-feature-gates.md`.
12. This plan file is committed separately; do not edit it during generation.

No implementation changes under `amari-rewrite/src`, no Task 56 `verify-rewrite-features.sh`, no release tag/publish/workflow dispatch, and no unrelated dependency upgrades.

## Required manifest changes
- Restore Katakuri to `katakuri = { version = "0.2.0", default-features = false, features = ["std", "digest"], optional = true }`; update its stale temporary-git comment. Run neural tests to prove registry 0.2.0 provides the consumed checkpoint/optimizer APIs. If it does not, stop and report rather than weakening tests.
- Keep Borsalino Git source but add `version = "0.1.0"` alongside it so Cargo has a publication requirement. Update the comment: registry publication is still blocked until Borsalino makes that version available; the Git source remains the development authority for now.
- Add exact versions to rewrite's provider path deps: `amari-z3 = { version = "=0.20.2", path = "../vendor/z3", ... }`, `amari-z3-sys = { version = "=0.11.0", path = "../vendor/z3-sys", ... }`.
- In `vendor/z3/Cargo.toml`, make `amari-z3-sys` a versioned path dependency (`version = "=0.11.0", path = "../z3-sys"`). Preserve library target names and feature mappings.
- Delete registry artifacts rather than excluding them from archives.

## Metadata/verifier contracts
### `scripts/verify-publish-order.py`
- Use full `cargo metadata --format-version 1`.
- Build the publishable package map only from local packages (`source is None`), including workspace members and excluded local providers; do not confuse registry/Git packages with local ones.
- Preserve dev-dependency exclusion and strict earlier-tier checks. Every workflow crate must resolve to a local package.

### `scripts/verify-release-metadata.py`
- Use full metadata. Require the expected release version only for package IDs in `workspace_members`.
- Treat local non-workspace providers as independently versioned; derive their actual versions from metadata rather than hardcoding expected versions.
- Internal dependency requirements must match the expected release version for workspace packages and the actual independent version for local providers (`*`, exact, or caret as documented). External registry/Git dependencies are out of this internal-version check.
- Print separate workspace/independent counts.

### `scripts/verify-workflow-crates.sh`
- Replace the one-line manifest grep with full Cargo metadata extraction of local package names, excluding `amari-wasm` and the root `amari` exactly as before. Include excluded local providers so publish/workflow comparison is metadata-derived.

### New `scripts/verify-rewrite-release.py`
Read-only verifier; use stdlib + Cargo metadata only.
- Assert rewrite `smt` enables `dep:amari-z3` and `dep:amari-z3-sys`, not `dep:z3`; default does not enable SMT/neural/network/holographic backends.
- Assert provider dependency requirements are exact and Katakuri is registry-versioned; assert Borsalino retains an explicit version requirement and report its Git source as a blocker rather than failing the audit.
- Parse the CI workflow text and assert explicit commands for default, no-default, serialize, macros, completion, neural, network, holographic-guidance, non-SMT combined, SMT, SMT+completion, and all-features. Assert these commands occur only in their intended shared-target jobs (SMT only in `test-z3-vendored`).
- Parse publish tiers and assert `amari-z3-sys` before `amari-z3` before `amari-rewrite`, macro/holographic/network before rewrite, rewrite before discovery/root. The existing publish-order script remains the complete dependency authority.
- Exit nonzero with actionable messages on violation; print a concise success summary.

## Workflow contracts
### `publish.yml`
- Add `amari-z3-sys` to tier 1 and `amari-z3` to tier 2; `amari-rewrite` stays after both and after macro/network/holographic providers; discovery/root order unchanged.
- Add package-directory mapping for `amari-z3 -> vendor/z3` and `amari-z3-sys -> vendor/z3-sys`; root `amari -> .` remains.
- Preserve tiered sparse-index polling, existing publication credentials, dry-run before actual publish, and all human release gates. Do not run the workflow.

### `ci.yml`
- Add one `rewrite-features` shared-target job running explicit sequential commands: default, no-default, serialize, macros, completion, neural, network, holographic-guidance, and combined `completion,neural,network,holographic-guidance`.
- Extend only `test-z3-vendored` with sequential commands for `smt`, no-default `smt`, `smt,completion`, and `all-features`. Do not create a second Z3 job or duplicate SMT in `rewrite-features`.
- Preserve existing required check names and unrelated jobs.

## Release-gate document required sections
Create `docs/releases/v0.25.0-rewrite-feature-gates.md` with dated, command-backed tables:
1. Dependency-derived publish order and provider independent versions.
2. Default/no-default dependency graph exclusions: no Candle, Z3/cc/CMake, network, holographic, Katakuri, or Borsalino backend.
3. Every individual feature and all-features package/archive inspection. Name each exact command and result; do not claim an archive exists if only `cargo package --list` succeeded.
4. Vendored Z3 source/provider proof, no `gh-release` or external solver on rewrite's selected route, cold/warm build timings with target directory/toolchain context, and archive contents (no `libz3.a`, vendored Z3 source archive, solver executable, or registry artifacts).
5. CI matrix mapping and no-duplicate-Z3 rationale.
6. Workflow/binary/publish-order/sharding verifier results and discovery release-binary size.
7. **Known blockers:** Borsalino registry publication; downstream provider registry availability until Task 55 providers are actually published under later Gates A/B; any `cargo package --no-verify` used for content inspection is explicitly diagnostic, not release acceptance. Katakuri restoration evidence must be recorded.
8. Remaining Task 56 and aggregate release gates. No shipped/published claim.

## Completion / evidence
- Run the new and modified verifiers, workflow sharding/scope checks, stable fmt/whitespace.
- Run rewrite default/no-default/neural/smt/completion/all-features tests as needed to prove dependency restoration; use shared fresh intermediate target under `/home/elliotthall/tmp`.
- Run default/no-default dependency-tree checks, all feature package-list/archive inspections, provider package checks, cold/warm Z3 builds, and release-binary measurement. Record failures honestly in the release document; do not edit unrelated source to silence pre-existing blockers.
- Generation dispatch makes no git commits. Orchestrator audits the dirty diff and evidence, then commits `docs: add rewrite 0.25 release gates` and opens a PR.

## Out of scope
Actual crates.io/npm publication, tags, GitHub releases, Borsalino publication, version bumps, Task 56 acceptance, and operator Gates A/B. A green audit is not a release.
