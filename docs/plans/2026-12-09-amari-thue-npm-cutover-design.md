# Amari 0.25.0 Thue npm cutover design

**Date:** 2026-12-09  
**Status:** operator-confirmed direction; implementation not yet reviewed  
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
   and publication. Preserve Node 24, npm >=11.5.1, `id-token: write`, and
   `npm publish --ignore-scripts --access public` for later OIDC releases.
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

After this PR merges and the operator approves Gate B, publish and verify the
new package. Only then configure trusted publishing and migrate consumers in
a separate PR. Discovery recognition, if still needed, is separately designed
with a bounded grammar or a real parser; it does not gate package identity.

## Acceptance evidence

- RED: the checked-in version-sync fixture fails on the baseline because the
  new scope is not advanced and the legacy scope is incorrectly advanced.
- GREEN: the new scope advances and verifies; the legacy pin and unrelated
  requirements stay byte-for-byte unchanged.
- Producer-scope control fails on the baseline and passes after the cutover.
- Web, Node, and bundler artifacts have the exact generated name and matching
  source version; an actual `npm pack` report and archive contents are checked.
- Existing release metadata/workflow/static controls pass within their scope.
- No Cargo, discovery, or consumer file changes appear in the diff.
- Independent review reaches zero P1/P2 before PR-final handoff.
