# Version Management System

This document describes the version management system for the Amari project, which ensures all packages stay synchronized across the Rust workspace and WebAssembly packages.

## Overview

The Amari project consists of multiple components that need to stay version-synchronized:

- **Rust Workspace**: Main workspace defined in `Cargo.toml`
- **Individual Rust Crates**: Workspace versions plus every versioned internal path dependency
- **JavaScript Packages**: WASM, TypeScript, examples, and package-lock root metadata
- **Discovery Catalogs**: Semantic and probe catalog versions

## Automated Version Synchronization

### Version Sync Script

The `scripts/version-sync.sh` script provides automated version management:

```bash
# Show current version status
./scripts/version-sync.sh status

# Set all versions to a specific version
./scripts/version-sync.sh set 1.2.3

# Bump version automatically
./scripts/version-sync.sh bump patch   # 1.2.3 -> 1.2.4
./scripts/version-sync.sh bump minor   # 1.2.3 -> 1.3.0
./scripts/version-sync.sh bump major   # 1.2.3 -> 2.0.0

# Verify all versions match expected version
./scripts/version-sync.sh verify 1.2.3
```

### What Gets Updated

The script synchronizes versions across:

1. **Cargo workspace package/dependencies** - Main version and root internal references
2. **Nested Cargo manifests** - Every versioned `amari-*` path dependency
3. **JavaScript package metadata** - Published packages, examples, and package-lock root
4. **Internal WASM requirements** - Versioned `@industrialalgebra/amari-wasm` example dependencies; legacy `@justinelliottcobb/amari-wasm` pins are not advanced
5. **Discovery catalogs** - Semantic and probe `catalog_version` values

Run `./scripts/test-version-sync.sh` after changing synchronization behavior.
The legacy `scripts/bump-version.sh <version>` entry point delegates to
`version-sync.sh set <version>` so there is only one synchronization authority.

## Release Process

### For New Releases

1. **Decide on version number** following [Semantic Versioning](https://semver.org/):
   - `MAJOR.MINOR.PATCH` (e.g., 0.9.3)
   - Breaking changes → bump MAJOR
   - New features → bump MINOR
   - Bug fixes → bump PATCH

2. **Update all versions**:
   ```bash
   # Option 1: Set specific version
   ./scripts/version-sync.sh set 0.9.3

   # Option 2: Auto-bump version
   ./scripts/version-sync.sh bump minor
   ```

3. **Verify synchronization**:
   ```bash
   ./scripts/version-sync.sh verify 0.9.3
   ```

4. **Commit version changes**:
   ```bash
   git add -A
   git commit -m "chore: bump version to 0.9.3"
   ```

5. **Continue with normal release process** (PR, testing, merge, tag)

### For Development

Always check version status before starting new features:

```bash
./scripts/version-sync.sh status
```

If versions are out of sync, fix them before proceeding:

```bash
./scripts/version-sync.sh set $(./scripts/version-sync.sh status | grep "Cargo.toml workspace" | cut -d: -f2 | tr -d ' ')
```

## Manual Version Management

If you need to manually update versions (not recommended), ensure you update:

### Rust Workspace (Cargo.toml)

```toml
[workspace.package]
version = "0.9.3"

[workspace.dependencies]
amari = { path = ".", version = "0.9.3" }
amari-core = { path = "amari-core", version = "0.9.3" }
# ... all other amari-* crates
```

### WebAssembly Package (amari-wasm/package.json)

```json
{
  "name": "@industrialalgebra/amari-wasm",
  "version": "0.9.3",
  ...
}
```

## Version Validation

### Pre-commit Hooks

Consider adding this to your pre-commit hooks:

```bash
# .githooks/pre-commit
./scripts/version-sync.sh verify $(grep -E "^version = " Cargo.toml | head -1 | sed 's/version = "\(.*\)"/\1/')
if [ $? -ne 0 ]; then
    echo "❌ Version synchronization check failed!"
    echo "Run: ./scripts/version-sync.sh status"
    exit 1
fi
```

### CI/CD Integration

Add version sync verification to CI:

```yaml
# .github/workflows/ci.yml
- name: Verify version synchronization
  run: |
    WORKSPACE_VERSION=$(grep -E "^version = " Cargo.toml | head -1 | sed 's/version = "\(.*\)"/\1/')
    ./scripts/version-sync.sh verify $WORKSPACE_VERSION
```

## Troubleshooting

### Common Issues

1. **Versions out of sync**:
   ```bash
   ./scripts/version-sync.sh status
   ./scripts/version-sync.sh set <correct-version>
   ```

2. **Script reports mismatch but versions look correct**:
   - Check for hidden characters or formatting issues
   - Run `cat -A Cargo.toml` and `cat -A amari-wasm/package.json` to see hidden chars

3. **Script fails to update versions**:
   - Ensure you have write permissions
   - Check that sed is available and supports -i flag
   - Verify file paths are correct

### Version Format Requirements

- Must follow semantic versioning: `MAJOR.MINOR.PATCH`
- Examples: `1.0.0`, `0.9.3`, `2.1.5`
- Pre-release suffixes supported: `1.0.0-alpha`, `1.0.0-beta.1`
- Build metadata supported: `1.0.0+build.1`

## Publishing Order for Crates.io

The order in which crates are published to crates.io is **critical** to avoid dependency resolution failures. Crates must be published in dependency order, with dependents published after their dependencies.

### Current Publishing Order

The canonical publishing order is defined in `.github/workflows/publish.yml`:

```bash
CRATES=(
  "amari-core"            # Foundation - geometric algebra core
  "amari-tropical"        # Tropical algebra
  "amari-dual"            # Automatic differentiation
  "amari-network"         # Network analysis
  "amari-info-geom"       # Information geometry
  "amari-relativistic"    # Relativistic physics
  "amari-fusion"          # Fusion systems
  "amari-automata"        # Cellular automata
  "amari-enumerative"     # Enumerative geometry
  "amari-optimization"    # Optimization algorithms
  "amari-flynn-macros"    # Flynn macros (compile-time)
  "amari-flynn"           # Flynn probabilistic contracts
  "amari-measure"         # Measure theory (NEW in v0.10.0)
  "amari-wasm"            # WASM bindings (depends on all above)
  "amari-gpu"             # GPU acceleration (depends on all above)
  "amari"                 # Main crate (ALWAYS LAST)
)
```

### Adding New Crates

Add the crate to the workspace and to the dependency-ordered `TIERS` in
`.github/workflows/publish.yml`. Do not copy a standalone `CRATES` example or
add `amari-wasm` to the crates.io schedule: that package is published to npm,
while the workflow verifies the Rust crate schedule separately.

Run `python3 scripts/verify-publish-order.py` and
`scripts/verify-workflow-crates.sh` after changing the schedule. The `amari`
umbrella crate remains last among scheduled workspace crates.

## Best Practices

1. **Always use the script** for version updates
2. **Verify synchronization** before committing
3. **Update versions atomically** (all at once)
4. **Follow semantic versioning** guidelines
5. **Document breaking changes** in release notes
6. **Test after version updates** to ensure everything still works
7. **Use the verified workflow `TIERS`** when adding crates to the Rust publication schedule

## Integration with Release Automation

Version synchronization prepares a reviewed version-bump branch; it does not
create or push release tags. Commit the changes on the feature branch, verify
them, and open a PR to `develop`. The subsequent release branch, production
merge, tag, and publication actions follow the Gate A/Gate B process in
`docs/development/PUBLISHING.md`.

For Thue and later, only `@industrialalgebra/amari-wasm` requirements are
advanced. The legacy package remains at its existing version and is not part
of later-release synchronization.