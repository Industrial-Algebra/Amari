# Amari rewrite Task 55 publication, packaging, and CI contract (r5)

- **Unit:** Task 55 — audit publication, packaging, and CI matrices.
- **Depends on:** Tasks 50–54, merged through `1166e898`.
- **Followed by:** Task 56 acceptance; aggregate 0.25.0 release gates remain separate.
- **Branch/worktree:** `feature/rewrite-0.25-task55`, `.worktrees/amari-rewrite-task55`.

## r2 revision note
Contract review r1 refuted the Katakuri registry restoration, plain full metadata, unchanged version-sync, input-version polling, and unchanged catalog assumptions. It also identified CI-verifier and archive-evidence gaps. This revision retains the optimizer-capable Katakuri Git pin, requires `--all-features` metadata and local-path edge identity, adds version-sync/catalog scope, uses actual manifest versions for publication polling, narrows the no-duplicate-Z3 claim to `ci.yml`, and separates file listing/archive/build evidence.

## r3 revision note
Contract review r2 found that aggregate publication could write earlier tiers before hitting known rewrite blockers. R3 adds a strict publish-validate preflight that fails before any registry write while ordinary CI remains green. Sparse-index handling now consumes/parses the full response and distinguishes active, yanked, and missing versions. Archive evidence distinguishes manifest-normalization from registry-resolution failure and uses fresh output directories. CI self-test adds third-job Z3 injection.

## r4 revision note
Contract review r3 found two preflight scope defects. R4 requires a sparse-index check of every scheduled crate/version before any write: active or missing is permitted, yanked fails even for local providers. Strict crates.io preflight runs only for tag runs or dispatches requesting crates.io, preserving the documented npm-only recovery path while shared smoke validation still runs.

## r5 revision note
Contract review r4 clarified that npm-only recovery means a **branch** workflow dispatch with `publish_crates=false, publish_npm=true`. A `v*` tag ref triggers crates.io jobs regardless of the input pair and is not npm-only. The workflow-text test must pin both branch dispatch and tag-ref dispatch.

## Verified premises
- Workspace version/MSRV: 0.24.1/Rust 1.89; 0.25.0 is in flight.
- Registry `katakuri 0.2.0` lacks `optimizer`; Amari requires the Git pin `b24c31a11ce4863513262ed5f6bd7cdc28261071`. Katakuri remains a publication blocker until an optimizer-capable registry release exists.
- `borsalino-tensor` is absent from crates.io. Git-plus-`version = "0.1.0"` is valid Cargo normalization metadata, but registry publication remains blocked until that version exists.
- `cargo metadata --format-version 1` has 29 local packages and omits excluded providers; adding `--all-features` yields 31 and includes both providers.
- Provider versions are independent: `amari-z3 0.20.2`, `amari-z3-sys 0.11.0`.
- Checked-in registry artifacts include reserved `Cargo.toml.orig`; no provider source/build script references the six files slated for deletion. Cargo may generate new `Cargo.toml.orig` and `.cargo_vcs_info.json` in output archives; those generated files are expected, not stale source copies.
- Current version-sync verification rejects exact independent provider pins. Current publish manual dispatch polls the input release version instead of the providers' actual versions.

## Files (only these)
1. `amari-rewrite/Cargo.toml`.
2. `vendor/z3/Cargo.toml`.
3. Delete `vendor/z3/Cargo.toml.orig`, `vendor/z3/.cargo-ok`, `vendor/z3/.cargo_vcs_info.json`.
4. Delete `vendor/z3-sys/Cargo.toml.orig`, `vendor/z3-sys/.cargo-ok`, `vendor/z3-sys/.cargo_vcs_info.json`.
5. `.github/workflows/publish.yml`.
6. `.github/workflows/ci.yml`.
7. `scripts/verify-publish-order.py`.
8. `scripts/verify-release-metadata.py`.
9. `scripts/verify-workflow-crates.sh`.
10. `scripts/version-sync.sh`.
11. Add `scripts/verify-rewrite-release.py`.
12. Regenerate `amari-discovery/catalog/crates/amari-rewrite.json` and `amari-discovery/catalog/manifest.json` after manifest edits; commit zero-drift output.
13. Add `docs/releases/v0.25.0-rewrite-feature-gates.md`.

No implementation changes under `amari-rewrite/src`, no Task 56 verifier, no Test Status/status-badges edits, no publication/tag/workflow dispatch, and no unrelated dependency upgrades.

## Manifest contracts
- Retain Katakuri's exact Git revision and required features. Update its comment to state that registry 0.2.0 lacks `optimizer` and remains blocked; do not add a registry version requirement that would normalize to the incapable crate.
- Keep Borsalino Git source and add `version = "0.1.0"`; update its comment to distinguish development authority from blocked registry publication.
- Rewrite provider deps add exact versions: `amari-z3 = "=0.20.2"` and `amari-z3-sys = "=0.11.0"` beside their existing paths/features.
- `vendor/z3` depends on `amari-z3-sys` with `version = "=0.11.0", path = "../z3-sys"`; preserve target names/feature mappings.
- Delete the six imported registry artifacts. Do not delete any source/build file.

## Metadata and version-verifier contracts
All three metadata verifiers below use `cargo metadata --format-version 1 --all-features` and assert both provider manifest paths are present. Local packages have `source is None`. Internal dependency edges are identified by resolved local path/source identity, not package name alone, so a same-named registry/Git package cannot become internal by accident.

### `scripts/verify-publish-order.py`
- Build the package map from local packages, including excluded providers; every workflow crate must resolve locally.
- Preserve dev-dependency exclusion and strict earlier-tier checks.

### `scripts/verify-release-metadata.py`
- Require the expected release version only for IDs in `workspace_members`.
- Derive independent provider versions from local non-workspace packages; do not hardcode expected provider versions.
- For local path dependency edges, require `*`, exact, or caret requirements matching the target package's workspace/independent version. Ignore external registry/Git edges.
- Print separate workspace/independent counts and reject an incorrect provider pin.

### `scripts/verify-workflow-crates.sh`
- Use feature-enabled Cargo metadata to enumerate local packages, including providers; exclude `amari-wasm` and root `amari` exactly as before. Compare against publish tiers without the stale one-line members grep.

### `scripts/version-sync.sh`
- Workspace version set/verify ignores only `amari-z3` and `amari-z3-sys` dependency lines, whose exact independent pins must remain unchanged. All other internal path dependencies retain existing synchronized behavior.
- Add/run a regression check that a simulated workspace version change leaves all three provider declarations byte-identical (rewrite's z3/sys lines and vendor/z3's table-form sys dependency), and the metadata verifier rejects a wrong provider pin. Use temporary copies; do not mutate the real manifests during the check.

## New `scripts/verify-rewrite-release.py`
Read-only stdlib + feature-enabled Cargo metadata verifier.
- Assert `smt` enables `dep:amari-z3` and `dep:amari-z3-sys`, not `dep:z3`; default enables none of SMT/neural/network/holographic backends.
- Assert exact provider pins, the exact Katakuri Git revision, and Borsalino's explicit version requirement. Report Katakuri and Borsalino registry publication as blockers, not verifier failures.
- Define one exact, job-scoped CI command inventory: default, no-default, serialize, macros, completion, neural, network, holographic-guidance, non-SMT combined in `rewrite-features`; SMT, no-default SMT, SMT+completion, all-features only in `test-z3-vendored` within `ci.yml`.
- Assert no SMT command occurs in `rewrite-features` and every required row is present exactly once in its intended job.
- Parse publish tiers and assert sys before z3 before rewrite, macro/holographic/network before rewrite, rewrite before discovery/root. The existing publish-order script remains complete dependency authority.
- Support `--self-test`: validate the real workflow, then prove an omitted no-default-SMT row, an SMT command injected into `rewrite-features`, and an aggregate Z3 command injected into a third CI job are rejected using in-memory text. Normal CI invokes the verifier; completion runs both modes.
- Support `--publish-preflight`: fail strictly on unversioned external Git dependencies (Katakuri) and unavailable/yanked external version requirements (Borsalino). Additionally resolve every scheduled crate's mapped manifest version and query its sparse-index state before any write: `active` means already occupied and skippable, `missing` is publishable, and `yanked` fails even for a local provider. Only a missing local provider is exempt from current registry availability by virtue of its earlier tier; a yanked local provider is not. Ordinary CI remains non-failing on documented external blockers. Include in-memory tests for the local-missing exemption, local-yanked rejection, both external blocker classes, and a tier-1-missing/tier-2-yanked model whose write list must remain empty.
- Support `--index-state VERSION` on stdin: consume the entire sparse-index response, parse each JSON line, print exactly `active`, `yanked`, or `missing`, and never use early-exit `grep -q`. Exact version matches with any non-yanked row are active; matches only with yanked rows are yanked; no match is missing. Self-test active/yanked/missing and a large streamed response.

## Workflow contracts
### `publish.yml`
- Tier 1 adds `amari-z3-sys`; tier 2 adds `amari-z3`; rewrite remains after both and macro/network/holographic; discovery/root order unchanged.
- Add `python3 scripts/verify-rewrite-release.py --publish-preflight` to `validate` with condition `${{ github.event.inputs.publish_crates == 'true' || startsWith(github.ref, 'refs/tags/v') }}`. It fails current known external blockers and any scheduled yanked crate/version before `publish-crates` can write. Tag/crates.io dispatches run it. Documented npm-only recovery is specifically a **branch** workflow dispatch with `publish_crates=false, publish_npm=true`: it skips only this strict crates.io step while shared smoke validation, build-wasm, and publish-npm remain eligible. A `v*` tag ref triggers crates.io regardless of those inputs and is not npm-only. Self-test both branch dispatch and tag-ref dispatch against the workflow conditions.
- Map `amari-z3 -> vendor/z3`, `amari-z3-sys -> vendor/z3-sys`, root `amari -> .`.
- Skip checks, logs, and polling always use the mapped manifest's `ACTUAL_VERSION`. Manual input/tag release version is validated for workspace packages by the existing validate job; it never overrides independent provider versions.
- Replace `curl | grep -q` with full-response HTTP handling: network/non-200 except 404 fails, 404 is missing, and a 200 body is piped to `verify-rewrite-release.py --index-state`. `active` skips/waits successfully; `yanked` fails explicitly as an occupied, unusable version; `missing` proceeds/waits. Consume the full body so pipefail cannot turn a successful match into SIGPIPE failure. Retain per-tier checks/polling for registry changes after preflight.
- Preserve sparse-index polling, credentials, dry-run before publish, and human Gates A/B. Do not run publication.

### `ci.yml`
- Add one shared-target `rewrite-features` job with sequential default, no-default, serialize, macros, completion, neural, network, holographic-guidance, and `completion,neural,network,holographic-guidance` commands.
- Extend only `test-z3-vendored` with sequential `smt`, no-default `smt`, `smt,completion`, and `all-features` commands. No SMT in `rewrite-features` and no second CI Z3 job.
- Invoke `python3 scripts/verify-rewrite-release.py` from the stable native job. Preserve existing check names/unrelated jobs.
- The no-duplicate-Z3 claim is scoped to `ci.yml`: Test Status, status-badges, and publish smoke have separate all-features costs that the release document must name; they are not edited here.

## Release-gate document required sections
Create `docs/releases/v0.25.0-rewrite-feature-gates.md` with dated command-backed tables:
1. Dependency-derived publish order, provider independent versions, actual-version polling behavior, all-scheduled-version yanked preflight, and branch-only npm recovery versus tag-ref behavior.
2. Default/no-default graph exclusions: no Candle, Z3/cc/CMake, network, holographic, Katakuri, or Borsalino backend.
3. Every individual feature and all-features package file listing, archive creation, and extracted build verification as three separate evidence rows. Use a fresh package output directory per attempt so a stale `.crate` cannot count as evidence. Allow and label **blocked — manifest normalization** separately from **blocked — registry resolution**; extracted build is **not run — no archive** in either case. Never equate `--list` with an archive or `--no-verify` with normalization.
4. Vendored Z3 proof with `Z3_SRC_SOURCE_DIR` unset and the resolved CMake source path recorded; no `gh-release`/external solver on rewrite's selected route. Cold/warm timings name toolchain/target context. Reject compiled solver payloads, vendored solver archives, solver executables, and stale imported registry artifacts; accept Cargo-generated archive manifest/provenance files.
5. CI matrix mapping, the ci.yml-only no-duplicate rationale, and other workflow costs.
6. Workflow/binary/publish-order/sharding verifier results and discovery release-binary size.
7. **Known blockers:** optimizer-capable Katakuri registry release, Borsalino registry release, and provider availability until actual later publication under Gates A/B. Diagnostic `--no-verify` archive creation is not release acceptance.
8. Remaining Task 56 and aggregate release gates. No shipped/published claim.

## Completion / evidence
- Run modified/new verifiers, version-sync regression, workflow/sharding/scope checks, stable catalog regeneration twice with zero second-run diff, fmt/whitespace. Run strict publish preflight and record its expected current blocker; run index-state fixtures without network/credentials.
- Run rewrite default/no-default/neural/SMT/completion/all-features tests needed to prove retained Git APIs and feature behavior; use fresh shared intermediate targets under `/home/elliotthall/tmp`.
- Run graph checks, every feature package-list/archive/extracted-build inspection, provider package checks, cold/warm Z3 builds with override unset, and release-binary measurement. Record blocked stages honestly; do not weaken failures or edit unrelated source.
- Generation dispatch makes no git commits. Orchestrator audits the dirty diff/evidence, then commits `docs: add rewrite 0.25 release gates` and opens a PR.

## Out of scope
Actual crates.io/npm publication, tags, GitHub releases, Katakuri/Borsalino publication, version bumps, Task 56 acceptance, Test Status/status-badges redesign, and operator Gates A/B. A green audit is not a release.
