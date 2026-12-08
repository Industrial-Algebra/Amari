# Publishing Guide

This document describes how to publish the Amari mathematical computing library to both npm and crates.io.

## Prerequisites

### GitHub Secrets
The following secrets must be configured in the GitHub repository:

- `CARGO_REGISTRY_TOKEN` - crates.io API token for publishing Rust crates

npm publishing uses **trusted publishing (OIDC)** — no npm token secret is
required once the package is linked on npmjs.com (see below). The legacy
`NPM_TOKEN` secret (classic token) is unused; npm revoked classic tokens in
the granular-token transition.

### npm Trusted Publishing (bootstrap, then OIDC)

The release identity is `@industrialalgebra/amari-wasm`. Because that package
does not yet exist on npm, its first approved publication is a **manual 2FA
bootstrap** from the generated `amari-wasm/pkg/` artifact, not the source
manifest directory. Do not dispatch the workflow or attempt OIDC publication
before that package exists. Before Gate B, inspect the artifact and record its
hash and dry-run contents; after approval, publish that exact artifact with
public access:

```bash
set -euo pipefail
VERSION="${AMARI_VERSION:?set the release version}"
BOOTSTRAP_REF="${AMARI_BOOTSTRAP_REF:?set the exact bootstrap commit}"
BOOTSTRAP_DIR=$(mktemp -d)
TGZ="industrialalgebra-amari-wasm-${VERSION}.tgz"
git worktree add --detach "$BOOTSTRAP_DIR" "$BOOTSTRAP_REF"
BOOTSTRAP_COMMIT=$(git -C "$BOOTSTRAP_DIR" rev-parse HEAD)
[[ "$BOOTSTRAP_COMMIT" =~ ^[0-9a-f]{40}$ ]]
cd "$BOOTSTRAP_DIR/amari-wasm"
wasm-pack build --target web --out-dir pkg --scope industrialalgebra
cd pkg
npm pack --ignore-scripts --dry-run --json
PACK_REPORT=$(mktemp)
rm -f "$TGZ"
npm pack --ignore-scripts --json > "$PACK_REPORT"
node -e 'const fs=require("fs");const r=JSON.parse(fs.readFileSync(process.argv[1],"utf8"))[0];if(r.name!=="@industrialalgebra/amari-wasm"||r.version!==process.argv[2]||r.filename!==process.argv[3])throw new Error("unexpected package identity or archive");for(const suffix of [".js",".wasm",".d.ts"]){if(!r.files.some(file=>file.path.endsWith(suffix)))throw new Error(`missing ${suffix}`);}' "$PACK_REPORT" "$VERSION" "$TGZ"
node -e 'const fs=require("fs");const pkg=JSON.parse(fs.readFileSync("package.json","utf8"));if(pkg.main!=="amari_wasm.js"||pkg.types!=="amari_wasm.d.ts")throw new Error("unexpected entry points");for(const file of [pkg.main,pkg.types,"amari_wasm_bg.wasm"]){if(!fs.existsSync(file))throw new Error(`missing entry point ${file}`);}'
test -f "$TGZ"
tar -tzf "$TGZ" | grep -Fxq 'package/amari_wasm_bg.wasm'
tar -tzf "$TGZ" | grep -Fxq 'package/amari_wasm.js'
tar -tzf "$TGZ" | grep -Fxq 'package/amari_wasm.d.ts'
tar -tzf "$TGZ" | grep -Fxq 'package/package.json'
[[ "$(npm config get registry)" == "https://registry.npmjs.org/" ]]
if ! SCOPED_REGISTRY=$(npm config get @industrialalgebra:registry 2>/dev/null); then
  echo "failed to query scoped registry configuration" >&2
  exit 1
fi
[[ -z "$SCOPED_REGISTRY" || "$SCOPED_REGISTRY" == "undefined" || "$SCOPED_REGISTRY" == "https://registry.npmjs.org/" ]]
REGISTRY_ERROR=$(mktemp)
if npm view --registry=https://registry.npmjs.org @industrialalgebra/amari-wasm version --json > /dev/null 2> "$REGISTRY_ERROR"; then
  echo "registry is already occupied; bootstrap is not a missing-package publish" >&2
  exit 1
elif ! grep -q '^npm error code E404$' "$REGISTRY_ERROR"; then
  cat "$REGISTRY_ERROR" >&2
  exit 1
fi
ACTUAL_SHA256=$(sha256sum "$TGZ" | awk '{print $1}')
printf 'ref=%s archive=%s sha256=%s registry=absent(E404)\n' \
  "$BOOTSTRAP_COMMIT" "$TGZ" "$ACTUAL_SHA256"
# Record the exact ref, filename, hash, and dry-run file list for approval.
```

After Gate B approval, verify that exact artifact and publish only if the
recorded digest matches:

```bash
set -euo pipefail
VERSION="${AMARI_VERSION:?set the release version}"
APPROVED_SHA256="${AMARI_APPROVED_SHA256:?set the approved archive digest}"
APPROVED_REF="${AMARI_APPROVED_REF:?set the approved bootstrap commit}"
BOOTSTRAP_DIR="${AMARI_BOOTSTRAP_DIR:?set the fresh bootstrap checkout}"
TGZ="industrialalgebra-amari-wasm-${VERSION}.tgz"
cd "$BOOTSTRAP_DIR/amari-wasm/pkg"
[[ "$(git -C "$BOOTSTRAP_DIR" rev-parse HEAD)" == "$APPROVED_REF" ]]
[[ "$(npm config get registry)" == "https://registry.npmjs.org/" ]]
if ! SCOPED_REGISTRY=$(npm config get @industrialalgebra:registry 2>/dev/null); then
  echo "failed to query scoped registry configuration" >&2
  exit 1
fi
[[ -z "$SCOPED_REGISTRY" || "$SCOPED_REGISTRY" == "undefined" || "$SCOPED_REGISTRY" == "https://registry.npmjs.org/" ]]
ACTUAL_SHA256=$(sha256sum "$TGZ" | awk '{print $1}')
[[ "$ACTUAL_SHA256" =~ ^[0-9a-f]{64}$ ]]
[[ "$APPROVED_SHA256" == "$ACTUAL_SHA256" ]]
npm publish "$TGZ" --ignore-scripts --access public --registry=https://registry.npmjs.org
```

The approved object is the exact tarball and SHA-256, not the directory or an
unpinned future rebuild.

The dry-run must include the generated JavaScript, WASM binary, and TypeScript
declarations as well as metadata.

After the bootstrap publication, configure npmjs.com for
`@industrialalgebra/amari-wasm`: **Settings → Trusted Publishers → GitHub
Actions** with:

- Repository owner: `Industrial-Algebra`
- Repository: `Amari`
- Workflow filename: `publish.yml` (exact, case-sensitive, include `.yml`)
- Environment: leave blank

Later releases then use the same OIDC pipeline as Ijima. The bootstrap and the
trusted-publisher configuration are separate operator-gated actions; this guide
does not claim either has occurred.

Before any subsequent OIDC dispatch **or npm-enabled tag push**, the operator
must verify that the trusted-publisher link is present and exactly matches this
repository and workflow. Gate B also requires an artifact preflight: package
name/version, registry state, archive hash, and the dry-run file list
(including JavaScript, WASM, and declarations) must be reviewed **before**
approval. A configured link alone is not publication approval.

npm does not validate the configuration when saving, so double-check each
field. Trusted publishing requires GitHub-hosted runners, Node >= 22.14.0,
and npm CLI >= 11.5.1; provenance attestations are generated automatically.

Fallback if OIDC is unavailable: create a **granular access token**
(read+write on the package, 2FA-bypass enabled) and store it as the
`NPM_TOKEN` secret. Granular tokens expire after at most 90 days and must be
rotated.

### Local Setup
For manual publishing:
- Rust toolchain with `wasm32-unknown-unknown` target
- `wasm-pack` installed
- Node.js 20+ with npm

## Automated Publishing (Recommended)

### Required validation and operator gates

Before any publication decision, run the current repository checks, including:

```bash
set -euo pipefail
AMARI_VERSION="${AMARI_VERSION:?set the release version}"
scripts/version-sync.sh verify "$AMARI_VERSION"
python3 scripts/verify-release-metadata.py "$AMARI_VERSION"
python3 scripts/verify-publish-order.py
python3 scripts/verify-publish-test-scope.py
scripts/verify-workflow-crates.sh
python3 scripts/verify-amari-binary-owner.py
cargo run -p amari-discovery --example generate_catalog -- .
git diff --exit-code
```

Build and inspect the web, Node, and bundler artifacts and require every
generated package name to be `@industrialalgebra/amari-wasm`. For an OIDC
release, authorize the exact workflow ref and commit SHA and the artifact built
from that ref; do not approve a local tarball that the workflow never consumes.
The local tarball recipe above is only for the manual bootstrap. Release
merges, tags, workflow dispatch, and publication remain operator Gates A/B; a
script or green check does not grant publication approval.

### Manual Workflow Dispatch

Before dispatch or an npm-enabled tag push:

1. Verify the trusted-publisher link and complete the artifact preflight above
2. Select the exact workflow ref and record its resolved commit SHA and Gate B approval
3. Go to **Actions** → **Publish to npm and crates.io**
4. Click **Run workflow** and select that same ref explicitly
5. Enter the reviewed version and options, then verify the selected ref SHA before running it

## Publishing Process

### 1. Crates.io Publishing
The workflow publishes crates in dependency tiers derived and verified by
`python3 scripts/verify-publish-order.py`. Providers and unpublished external
dependencies must be handled before dependent crates; do not substitute an
outdated hand-written order for that check.

### 2. npm Publishing
1. Builds WASM packages for multiple targets:
   - Web (`pkg/`)
   - Node.js (`pkg-node/`)
   - Bundler (`pkg-bundler/`)
2. Publishes `@industrialalgebra/amari-wasm` to npm after the approved bootstrap

### 3. Examples Update
The migration has three stages. Stage A changes package/pipeline identity and
preserves current consumers. Stage B defines conservative discovery evidence.
After the bootstrap package exists, stage C updates consumer manifests,
imports, mocks, and lockfiles to `@industrialalgebra/amari-wasm` and verifies
clean registry installation.

## Package Information

### npm Package
- **Name**: `@industrialalgebra/amari-wasm`
- **Scope**: `@industrialalgebra`
- **Access**: Public
- **Targets**: Web, Node.js, Bundler

### Crates.io Packages
- `amari` - Main library
- `amari-core` - Core mathematical structures
- `amari-tropical` - Tropical algebra
- `amari-dual` - Automatic differentiation
- `amari-info-geom` - Information geometry
- `amari-fusion` - Fusion system
- `amari-automata` - Cellular automata
- `amari-gpu` - GPU acceleration
- `amari-wasm` - WebAssembly bindings

## Manual Publishing

If you need to publish manually:

### Crates.io
```bash
set -euo pipefail
# Publish an explicitly approved crate after its dependencies
CRATE=amari-core
cd "$CRATE"
cargo publish -p "$CRATE"
```

Do not use `scripts/publish-crates.sh` as a crates-only shortcut: it also
triggers the npm publication job.

### npm
Use the exact approved tarball recipe above: build, dry-run, pack, hash, and
review before Gate B, then verify the same filename and SHA-256 before running
`npm publish <approved.tar.gz> --ignore-scripts --access public`. Do not publish
the source directory or a different rebuild.

## Troubleshooting

### Common Issues

**Crates.io publish fails**
- Check that all dependencies are published first
- Verify `Cargo.toml` has required metadata
- Ensure version numbers are updated

**npm publish fails**
- Verify the trusted publisher configuration on npmjs.com matches the
  repository and `publish.yml` exactly (all fields case-sensitive)
- Check that the workflow job has `id-token: write` permission and runs on a
  GitHub-hosted runner (trusted publishing does not support self-hosted)
- Check that WASM build completed successfully
- Ensure package version is incremented

**Examples update fails**
- Check that `@industrialalgebra/amari-wasm` is available on npm after bootstrap
- Perform the stage-C consumer migration manually; no automatic examples PR is promised

### Version Management
- All Rust crates use workspace versioning
- WASM package version is managed separately in `package.json`
- Release script keeps everything in sync

## Next Steps

After the approved bootstrap:
1. 📦 `@industrialalgebra/amari-wasm` is available on npm
2. 🔄 Create the stage-C consumer-migration PR manually
3. ✅ Verify clean registry installs, imports, mocks, and examples
4. 🔐 Configure npm Trusted Publishers for subsequent OIDC releases

## Monitoring

- **GitHub Actions**: Monitor publishing progress
- **npm**: Check package at https://npmjs.com/package/@industrialalgebra/amari-wasm
- **crates.io**: Check crates at https://crates.io/search?q=amari