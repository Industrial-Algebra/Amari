# Amari rewrite Task 55 audit-only recovery plan

- **Unit:** Task 55 — audit publication, packaging, and CI matrices.
- **Base:** Task 54 merge `1166e898` on `develop`.
- **Branch/worktree:** `feature/rewrite-0.25-task55-audit`, `.worktrees/amari-rewrite-task55-audit`.
- **Supersedes:** the over-scoped implementation on PR #405. That branch is evidence, not a base.

## Mission correction

Task 55 is an audit, not a release-automation implementation. The result is an honest evidence report with PASS/BLOCKED stages. External dependency blockers are valid audit outcomes; they are not defects to engineer around.

## Scope

1. Update only dependency comments and normalization metadata in `amari-rewrite/Cargo.toml`:
   - retain the optimizer-capable Katakuri Git pin and explain why registry 0.2.0 is insufficient;
   - retain the Borsalino Git source and declare intended version `0.1.0`;
   - declare the existing independent Z3 provider versions beside their path dependencies.
2. Add the matching `amari-z3-sys` version in `vendor/z3/Cargo.toml`.
3. Remove only the six stale imported registry artifacts (`Cargo.toml.orig`, `.cargo-ok`, `.cargo_vcs_info.json`) from the two provider directories.
4. Regenerate the split discovery catalog after manifest edits.
5. Add `docs/releases/v0.25.0-rewrite-feature-gates.md` containing command-backed audit evidence and explicit blockers.

## Explicitly out of scope

- No `publish.yml`, `ci.yml`, Test Status, or status-badges changes.
- No new release verifier and no reimplementation of Cargo, URL, cfg, YAML, shell, pip, or registry protocols.
- No changes to existing publication/version scripts unless a separately reviewed defect requires it.
- No Katakuri/Borsalino/provider publication, tags, releases, workflow dispatch, version bump, or Task 56 acceptance.
- No claim that 0.25.0 is releasable while external blockers remain.

## Evidence

Re-derive on this branch:
- plain and `--all-features` Cargo metadata counts and provider identity;
- existing metadata, publish-order, workflow, scope, sharding, and version-sync checks;
- default/no-default, representative feature, SMT, and all-features rewrite tests;
- stable warning-denied Clippy for default and all-features, fmt, and whitespace;
- package file-list, archive-creation, and extracted-build stages, with fresh output directories and blocked stages named precisely;
- default/no-default dependency exclusions and one-provider Z3 resolution;
- stable catalog regeneration with zero second-run diff, generation, and integrity;
- current CI inventory as an observation only, including separate workflow costs;
- strict publication status: Katakuri registry 0.2.0 lacks `optimizer`, Borsalino 0.1.0 is absent, and both Z3 providers are unpublished.

## Completion

Open a new audit-only PR. Run one bounded independent review loop focused on evidence accuracy and scope, not on building release automation. PR-final evidence and operator merge remain required. The old PR #405 will be marked superseded; its automation will not be carried forward.
