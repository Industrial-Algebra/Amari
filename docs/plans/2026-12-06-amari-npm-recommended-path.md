# Amari npm migration — recommended path design and PR A plan

**Operator approved:** 2026-12-06  
**Base:** `6a2ca6dc` (Thue docs/examples merge)  
**PR A branch:** `chore/amari-npm-package-stage1`

## Lessons from PR #409

PR #409 failed because it tried to make a custom TypeScript import recognizer
handle an open-ended grammar. Package identity and publication infrastructure
were mostly correct, but that did not make the parser sound. The work is now
split so package migration cannot be blocked by an unrelated parser rewrite.

## Three-stage path

### PR A — package and publication infrastructure (this branch)

- `@justinelliottcobb/amari-wasm` → `@industrialalgebra/amari-wasm` in the
  package manifest and every active wasm-pack build scope.
- Preserve Ijima-style OIDC: GitHub-hosted runner, `id-token: write`, Node 24,
  npm ≥11.5.1, and `npm publish --ignore-scripts --access public`.
- Verify all three generated package identities before artifact upload.
- Update publication and version-management docs, including syntax-valid,
  fail-closed preflight and exact package identity checks.
- Keep version synchronization compatible with both scopes during transition.
- **No discovery source/test changes and no consumer manifest/import/lockfile
  changes.**

### PR B — conservative discovery migration (separate)

Define a deliberately small supported grammar for import evidence. Unsupported
or ambiguous syntax produces no import evidence rather than fabricated
bindings. Use a real TypeScript parser only if full fidelity is proven
necessary. Do not carry forward PR #409's parser implementation.

### PR C — consumer migration (after bootstrap)

After the package exists on npm, update all consumer manifests, imports, mocks,
and lockfiles to `@industrialalgebra/amari-wasm` and perform clean registry
install/build/test verification.

## Publication identity contract

The manual bootstrap and subsequent OIDC releases are separate evidence paths:

1. **Manual bootstrap:** the operator approves one exact Git ref, one exact
   tarball filename, and one SHA-256 before the manual 2FA publish. The tarball
   is packed from that ref, its pack report is checked for package name,
   version, and filename, and the same digest is verified immediately before
   publication.
2. **Subsequent OIDC releases:** an approved tag/ref triggers the Ijima-style
   workflow. The workflow rebuilds from that ref; the manual tarball is not
   reused or treated as the same artifact.
3. **Gate B:** before approval, collect package name/version, registry state,
   pack-report identity, archive hash, file list, and the exact approved Git
   ref. After approval, verify the digest again. No dispatch or tag push occurs
   before these checks.
4. **Trusted publisher:** after the package exists, link it to
   `Industrial-Algebra/Amari` + `publish.yml`. Later releases use OIDC.

External Katakuri, Borsalino, and Z3-provider blockers remain independent of
this migration. No release or publication is claimed by this plan.

## PR A verification

- Package/lockfile identity is unchanged for consumers.
- `scripts/version-sync.sh verify 0.24.1` passes; a scratch dual-scope
  top-level and lock-root update/verify control passes.
- Publish workflow policy, workflow crates, release metadata, publish order,
  binary owner, sharding, fmt, and whitespace checks pass.
- All three wasm-pack artifacts have the new identity; pack-report name,
  version, and filename are checked and all Bash documentation blocks pass
  `bash -n`.
- No publication, workflow dispatch, tag, or trusted-publisher configuration
  occurs.
