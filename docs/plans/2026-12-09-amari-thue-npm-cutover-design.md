# Amari 0.25.0 Thue npm cutover design

**Date:** 2026-12-09
**Status:** operator-confirmed direction; plan under independent review
**Base:** `6a2ca6dcacb8b6bffa71dc1f6f42a7d2d7d42eeb`

## Outcome

Amari 0.25.0 Thue publishes its WebAssembly package only as
`@industrialalgebra/amari-wasm@0.25.0`. The existing
`@justinelliottcobb/amari-wasm@0.24.1` package remains unchanged and is not
supported for later Amari releases. Consumers that want Thue opt into the new
package name; consumers staying on 0.24.1 need no migration.

This is a publication cutover, not a compatibility programme. There is no
old-scope Thue publication, dual publication, legacy version synchronization,
or requirement to preserve later-release dependency pins under the old scope.

## Narrow implementation

1. Set the source package name and every active `wasm-pack --scope` to
   `industrialalgebra`, including CI, release builds, and npm publication.
2. Assert generated package identity from the actual `package.json` files.
   The package name must be `@industrialalgebra/amari-wasm`, and the generated
   version must equal the source package version. The publish step must fail
   on mismatch rather than rewrite an unexpected package identity.
3. Target `https://registry.npmjs.org` explicitly for the npm existence check
   and publication, and pass `--scope=@industrialalgebra` on both commands so
   npm's alternate `scope` setting cannot redirect them. Before either
   operation, require the effective default registry to be npmjs.com and
   `@industrialalgebra:registry` to be unset or explicitly npmjs.com; failed
   config lookups and mirrors abort. Lookups also pass `--prefer-online` and
   `--no-offline` and use a newly created private npm cache, removed afterward;
   a cache-only E404 or stale-cache fallback after a connection failure is not
   live npmjs.com absence evidence. Preserve Node 24, npm >=11.5.1,
   `id-token: write`, and `npm publish --ignore-scripts --access public` for
   later OIDC releases.
4. Make `scripts/version-sync.sh` update and verify only versioned
   `@industrialalgebra/amari-wasm` requirements. Its checked-in fixture must
   prove that a new-scope requirement advances while a legacy-scope
   `^0.24.1` requirement and unrelated dependencies remain unchanged.
5. Document the manual 2FA bootstrap and subsequent trusted-publisher setup.
   Bootstrap approves an exact Git ref, resolved commit, tarball filename,
   contents, and SHA-256. Later OIDC releases approve an exact workflow ref;
   they rebuild from that ref and do not consume the bootstrap tarball.

The branch does not bump the repository to 0.25.0. Building a local
0.24.1-named artifact during engineering verification is not a release or an
approved bootstrap artifact. The release version bump remains a separate
reviewed step.

## Explicit non-goals

- No new Cargo TOML parser/editor and no Cargo version-sync changes.
- No discovery source/tests, TypeScript import parser, or catalog changes.
- No consumer manifests, imports, mocks, or lockfiles before the package
  exists on npm.
- No publication, tag, workflow dispatch, trusted-publisher configuration, or
  merge without the applicable operator gate.
- No change to the published legacy package or its existing consumers.

## Follow-up sequence

This preparation PR does not itself authorize a release. After it merges:

1. Land the separate 0.25.0 version-bump PR on `develop`, cut the release
   branch, and obtain Gate A approval for the release PR to `master`.
2. After the production merge, obtain Gate B approval for the exact `master`
   commit, the exact bootstrap tarball and digest, manual 2FA publication, and
   the subsequent tag on that same commit. Preflight must include exact E404
   absence evidence from npmjs.com after the effective registry checks.
3. Manually publish and verify the approved tarball. Require the exact
   `@industrialalgebra/amari-wasm@0.25.0` version to be visible on npmjs.com
   before any tag is pushed.
4. Push the separately authorized `v0.25.0` tag only after that presence
   check. The tag-triggered npm job must observe the exact existing version
   and skip publication rather than attempting OIDC before trusted publishing
   can be configured. Rust publication proceeds under the same approval.
5. Configure trusted publishing only after the package exists, then use OIDC
   for later approved releases. Verify all artifacts and complete the
   mandatory backmerge before calling Thue shipped.

Consumer migration follows in a separate PR after the package exists.
Discovery recognition, if still needed, is separately designed with a bounded
grammar or a real parser; it does not gate package identity.

## Acceptance evidence

- RED: the checked-in version-sync fixture fails on the baseline because the
  new scope is not advanced and the legacy scope is incorrectly advanced.
- GREEN: the new scope advances and verifies; the legacy pin and unrelated
  requirements stay byte-for-byte unchanged.
- Producer-scope control fails on the baseline and passes after the cutover.
- Registry controls distinguish an exact existing version, confirmed E404
  absence, and lookup failure; an E503 or other error never reaches publish.
  Scoped/default mirrors and failed registry-config lookups also fail closed.
  A cache-only offline E404 cannot produce `version-exists=false`; only a live
  npmjs.com lookup can establish presence or absence.
- Web, Node, and bundler artifacts have the exact generated name and matching
  source version; an actual `npm pack` report and archive contents are checked.
  The archived `package/package.json` is parsed and checked, not merely listed.
- Existing release metadata/workflow/static controls pass within their scope.
- No Cargo, discovery, or consumer file changes appear in the diff.
- Independent review reaches zero P1/P2 before PR-final handoff.
