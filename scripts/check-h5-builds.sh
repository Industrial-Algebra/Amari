#!/usr/bin/env bash
# Certify the standalone std (not freestanding) library and an isolated client.
set -eu
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
export RUSTUP_TOOLCHAIN=1.100.0
root=$(cd "$(dirname "$0")/.." && pwd); cd "$root"
consumer=$(mktemp -d); trap 'rm -rf "$consumer"' EXIT
mkdir "$consumer/src"
# The workspace lockfile is local on fresh clones; resolve once before copying
# so the independent client checks the same dependency versions, not the wrapper graph.
if [[ ! -f Cargo.lock ]]; then cargo generate-lockfile; fi
cp Cargo.lock "$consumer/Cargo.lock"
cat > "$consumer/Cargo.toml" <<EOF
[package]
name="h5-client"
version="0.1.0"
edition="2021"
[dependencies]
amari-holographic={path="$root/amari-holographic",default-features=false}
[features]
default=["amari-holographic/default"]
EOF
cat > "$consumer/src/lib.rs" <<'EOF'
use amari_holographic::{algebra::AlgebraError,memory::HolographicError,optical::{OpticalError,PhaseSelector}};
fn error<E:std::error::Error>() {}
pub fn client() -> Result<PhaseSelector,OpticalError> {
    error::<AlgebraError>(); error::<HolographicError>(); PhaseSelector::new((1,1))
}
EOF
for target in x86_64-unknown-linux-gnu wasm32-unknown-unknown; do
    check=(cargo check -p amari-holographic --lib --target "$target")
    "${check[@]}"; "${check[@]}" --all-features; "${check[@]}" --no-default-features
    for f in std serialize parallel full; do "${check[@]}" --no-default-features --features "$f"; done
    (cd "$consumer"; cargo check --target "$target"; cargo check --target "$target" --no-default-features)
done
cargo check -p amari-wasm --target wasm32-unknown-unknown
