# Publishing Guide

This document describes the gated publication process for Amari Rust crates and
WebAssembly packages. A version bump, merged PR, local build, or tag alone is
not a shipped release.

## Thue npm package identity

Amari 0.25.0 Thue publishes only
`@industrialalgebra/amari-wasm@0.25.0`. The existing
`@justinelliottcobb/amari-wasm@0.24.1` package remains unchanged and is not
supported for later Amari releases. Consumers that want Thue use the new name;
there is no old-scope Thue release or dual publication.

`build-release.sh` is an engineering build helper, not a release script. It
does not authorize commits, tags, workflow dispatches, or publication.

## Required gates

Follow `AGENTS.md` and the release-specific verification record:

1. Land the version bump on `develop` through a reviewed PR.
2. Cut the release branch, complete release verification, and open the release
   PR to `master`. Obtain explicit Gate A approval before the production merge.
3. After that merge, obtain explicit Gate B approval for the exact `master`
   commit and every requested tag/publication action. Gate A does not imply
   Gate B.
4. Publish only the approved artifacts, verify registry state and clean
   installation, and complete the required `master` to `develop` backmerge.

Never push directly to `develop` or `master`, enable release auto-merge, or
infer publication approval from a general request to continue.

## Toolchain and registry preflight

Use stable Rust with `wasm32-unknown-unknown`, `wasm-pack`, Node 24, and npm
11.5.1 or later. Release workflows run on GitHub-hosted runners with
`id-token: write` and use `npm publish --ignore-scripts --access public`.

The effective default registry must be `https://registry.npmjs.org/`. The
`@industrialalgebra:registry` setting must be unset (`undefined`) or explicitly
set to npmjs.com. Failed config lookups and mirrors abort. The shared
`scripts/check-npm-version.sh` performs these checks and pins both
`--registry=https://registry.npmjs.org` and `--scope=@industrialalgebra` on its
lookup; scoped or alternate-scope npm settings cannot redirect it. It also
passes `--prefer-online --no-offline` and gives each lookup a newly created
private `--cache` directory, removed on exit. A cache-only E404 or stale-cache
fallback after a connection failure is not live npmjs.com absence evidence.

The script distinguishes three outcomes:

- exact expected version returned: `version-exists=true`;
- exact `npm error code E404`: `version-exists=false`;
- any other failure, including E503: nonzero exit with no permission to publish.

## First npm publication: manual Thue bootstrap

npm cannot configure a trusted publisher for a package that does not exist.
The first `@industrialalgebra/amari-wasm` publication therefore uses manual
2FA. For Thue, this bootstrap publishes 0.25.0; there is no need to seed the
new scope with 0.24.1.

### Gate B evidence

After the Gate A-approved production merge, record:

- exact `master` commit and the 0.25.0 version;
- default/scoped registry settings and exact npmjs.com E404 absence evidence;
- exact tarball filename and SHA-256;
- successful `python3 scripts/verify-publish-order.py --registry-preflight`
  output on the exact `master` checkout, before the manual npm write;
- pack-report name/version/filename and actual archive contents;
- manual 2FA publication and the subsequent tag on the same approved commit.

The following illustrates evidence collection from a fresh checkout. Replace
the placeholder values during the approved release; this block is not itself
approval to execute publication.

```bash
set -euo pipefail
APPROVED_COMMIT="RECORD_EXACT_40_HEX_MASTER_COMMIT"
EXPECTED_SHA256="RECORD_EXACT_64_HEX_TARBALL_SHA256"
REPO_ROOT=$(pwd)
git switch --detach "$APPROVED_COMMIT"
test "$(git rev-parse HEAD)" = "$APPROVED_COMMIT"
python3 scripts/verify-publish-order.py --registry-preflight

cd "$REPO_ROOT/amari-wasm"
wasm-pack build --target web --out-dir pkg --scope industrialalgebra
node - <<'JS'
const fs = require('fs');
const source = JSON.parse(fs.readFileSync('./package.json', 'utf8'));
const pkg = JSON.parse(fs.readFileSync('./pkg/package.json', 'utf8'));
if (pkg.name !== '@industrialalgebra/amari-wasm' || pkg.version !== '0.25.0') {
  throw new Error(`Unexpected identity: ${pkg.name}@${pkg.version}`);
}
if (source.version !== pkg.version) throw new Error('Source version mismatch');
JS

PACK_DIR=$(mktemp -d)
PACK_REPORT="$PACK_DIR/pack-report.json"
npm pack --json --pack-destination "$PACK_DIR" ./pkg > "$PACK_REPORT"
TARBALL_NAME=$(python3 - "$PACK_REPORT" "$PACK_DIR" <<'PY'
import json
from pathlib import Path
import sys
import tarfile

report = json.loads(Path(sys.argv[1]).read_text())[0]
assert report["name"] == "@industrialalgebra/amari-wasm"
assert report["version"] == "0.25.0"
archive = Path(sys.argv[2]) / report["filename"]
with tarfile.open(archive) as bundle:
    names = set(bundle.getnames())
    required = {
        "package/package.json",
        "package/amari_wasm.js",
        "package/amari_wasm_bg.wasm",
        "package/amari_wasm.d.ts",
    }
    assert required <= names
    package = json.load(bundle.extractfile("package/package.json"))
assert package["name"] == report["name"]
assert package["version"] == report["version"]
print(report["filename"])
PY
)

GITHUB_OUTPUT="$PACK_DIR/npm-output"
export GITHUB_OUTPUT
"$REPO_ROOT/scripts/check-npm-version.sh" \
  "@industrialalgebra/amari-wasm" "0.25.0"
grep -Fxq 'version-exists=false' "$GITHUB_OUTPUT"

ACTUAL_SHA256=$(sha256sum "$PACK_DIR/$TARBALL_NAME")
ACTUAL_SHA256=${ACTUAL_SHA256%% *}
test "$ACTUAL_SHA256" = "$EXPECTED_SHA256"
```

Do not tag before the manual bootstrap. A `v*` tag triggers `publish.yml`, and
an initial OIDC attempt cannot succeed before the package exists and can be
linked to a trusted publisher.

### Approved manual publication and tag

After explicit Gate B approval of the exact commit, tarball, digest, manual
publication, and tag, recompute the digest immediately before publication:

```bash
set -euo pipefail
ACTUAL_SHA256=$(sha256sum "$PACK_DIR/$TARBALL_NAME")
ACTUAL_SHA256=${ACTUAL_SHA256%% *}
test "$ACTUAL_SHA256" = "$EXPECTED_SHA256"
npm publish "$PACK_DIR/$TARBALL_NAME" --ignore-scripts --access public \
  --registry=https://registry.npmjs.org --scope=@industrialalgebra
```

Verify the exact public version before tagging. Only after that presence check,
create the separately authorized tag on the same approved commit, verify its
target, and push it. This is one strict Bash sequence so a failed presence or
tag-target check cannot reach the push:

```bash
set -euo pipefail
: > "$GITHUB_OUTPUT"
"$REPO_ROOT/scripts/check-npm-version.sh" \
  "@industrialalgebra/amari-wasm" "0.25.0"
grep -Fxq 'version-exists=true' "$GITHUB_OUTPUT"
git tag v0.25.0 "$APPROVED_COMMIT"
test "$(git rev-parse 'v0.25.0^{commit}')" = "$APPROVED_COMMIT"
git push origin v0.25.0
```

The tag-triggered npm job rebuilds, checks the registry, observes the existing
exact version, and skips npm publication. Rust publication proceeds according
to the approved release plan. Verify every required artifact and complete the
backmerge before calling Thue shipped.

## Subsequent npm releases: trusted publishing

After the bootstrap package exists, configure npmjs.com **Settings → Trusted
Publishers → GitHub Actions**:

- Repository owner: `Industrial-Algebra`
- Repository: `Amari`
- Workflow filename: `publish.yml` (exact and case-sensitive)
- Environment: blank

Later releases use the normal Gate A/Gate B lifecycle and an authorized `v*`
tag. The workflow rebuilds from the approved ref; it does not consume the
manual bootstrap tarball. There is no `NPM_TOKEN` fallback.

## Rust registry order and external blockers

Use Cargo metadata and `scripts/verify-publish-order.py` for the current
**11-tier / 30-crate** schedule. The first two tiers are exactly
`amari-z3-sys` then `amari-z3`; the original nine tiers follow with `amari`
last. Provider directories come from `scripts/publish-crate-dir.sh`, provider
versions stay independent of the workspace bump, and provider dry-runs use
`--features vendored` with `Z3_SRC_SOURCE_DIR` unset.

`python3 scripts/verify-publish-order.py --registry-preflight` is mandatory on
the exact release checkout before any crates.io write and before approving the
manual npm bootstrap. It shares one exact sparse-index classifier with skip
and polling decisions, treats 404/valid absence as missing, and fails on
yanked versions or lookup errors. An already-present provider version also
requires explicit operator confirmation against approved prior publication
evidence; only then may `PROVIDER_RECOVERY_APPROVED=true` permit a recovery
skip. Hosted recovery uses only the explicit `provider_recovery_approved`
dispatch input, which supplies the variable to both preflights and the loop.
An actual tag push never implies approval, including provider versions that
appear after Gate B. Presence alone is not provenance.

On combined workflow runs, `validate` performs the crates preflight and npm
waits for successful crates publication. Actual tag pushes are distinguished
from manual tag-ref dispatches. Explicit npm-only dispatch skips the crates
preflight and still runs when the crates job is skipped. `!cancelled()` allows
operator cancellation to stop publication.

Katakuri 0.3.0 and `borsalino-tensor 0.1.0` are registry dependencies. Full
rewrite package verification also requires internal crates such as
`amari-rewrite-macros` in the verified dependency order. The npm cutover
removes none of these steps.

## Consumer migration

Consumer manifests, imports, mocks, and lockfiles are migrated in a separate
reviewed PR only after the new package is publicly installable. The publish
workflow does not create an examples PR or rewrite consumers automatically.
Clean registry installation and consumer tests are required for that PR.
