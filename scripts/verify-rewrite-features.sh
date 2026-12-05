#!/usr/bin/env bash
# Run the complete package-selected amari-rewrite feature test matrix.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
features=(std serialize completion macros neural network holographic-guidance smt)

print_matrix() {
    local feature
    for feature in "${features[@]}"; do
        printf '%s\n' "--features $feature"
        printf '%s\n' "--no-default-features --features $feature"
    done
    printf '%s\n' ""
    printf '%s\n' "--no-default-features"
    printf '%s\n' "--all-features"
}

if [[ ${1:-} == "--print-matrix" ]]; then
    print_matrix
    exit 0
fi
if [[ $# -ne 0 ]]; then
    printf 'usage: %s [--print-matrix]\n' "$0" >&2
    exit 2
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/rewrite-features}"
cd "$ROOT"

while IFS= read -r row; do
    args=()
    if [[ -n $row ]]; then
        read -r -a args <<< "$row"
    fi
    printf '==> cargo +stable test -p amari-rewrite %s\n' "$row"
    if [[ " ${args[*]-} " == *" smt "* || " ${args[*]-} " == *" --all-features "* ]]; then
        env -u Z3_SRC_SOURCE_DIR cargo +stable test -p amari-rewrite "${args[@]}"
    else
        cargo +stable test -p amari-rewrite "${args[@]}"
    fi
done < <(print_matrix)
