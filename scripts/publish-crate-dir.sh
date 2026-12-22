#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <crate-name>" >&2
  exit 2
fi

case "$1" in
  amari)
    printf '.\n'
    ;;
  amari-z3-sys)
    printf 'vendor/z3-sys\n'
    ;;
  amari-z3)
    printf 'vendor/z3\n'
    ;;
  amari-*)
    printf '%s\n' "$1"
    ;;
  *)
    echo "unknown publication crate: $1" >&2
    exit 1
    ;;
esac
