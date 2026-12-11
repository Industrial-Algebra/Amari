#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0

set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "usage: $0 <package-name> <expected-version>" >&2
  exit 2
fi

package_name=$1
expected_version=$2
: "${GITHUB_OUTPUT:?GITHUB_OUTPUT must name the workflow output file}"

npmjs=https://registry.npmjs.org

if ! default_registry=$(npm config get registry 2>&1); then
  printf '%s\n' "$default_registry" >&2
  echo "Could not determine the effective npm registry" >&2
  exit 1
fi
if ! scoped_registry=$(npm config get @industrialalgebra:registry 2>&1); then
  printf '%s\n' "$scoped_registry" >&2
  echo "Could not determine the effective @industrialalgebra registry" >&2
  exit 1
fi

default_registry=${default_registry%/}
scoped_registry=${scoped_registry%/}
if [[ "$default_registry" != "$npmjs" ]]; then
  echo "Refusing non-npmjs default registry: $default_registry" >&2
  exit 1
fi
if [[ "$scoped_registry" != "undefined" && "$scoped_registry" != "$npmjs" ]]; then
  echo "Refusing non-npmjs @industrialalgebra registry: $scoped_registry" >&2
  exit 1
fi

cache_dir=$(mktemp -d "${TMPDIR:-/tmp}/amari-npm-view.XXXXXX")
trap 'rm -rf -- "$cache_dir"' EXIT

set +e
view_output=$(npm view "$package_name@$expected_version" version \
  --registry=https://registry.npmjs.org --scope=@industrialalgebra \
  --prefer-online --no-offline --cache="$cache_dir" 2>&1)
view_status=$?
set -e
printf '%s\n' "$view_output"

if [[ $view_status -eq 0 ]]; then
  if [[ "$view_output" != "$expected_version" ]]; then
    echo "npm view returned an unexpected version for $package_name" >&2
    exit 1
  fi
  echo "version-exists=true" >> "$GITHUB_OUTPUT"
  echo "Version $expected_version already exists on npmjs.com"
elif grep -Fxq 'npm error code E404' <<< "$view_output"; then
  echo "version-exists=false" >> "$GITHUB_OUTPUT"
  echo "Version $expected_version is absent from npmjs.com"
else
  echo "npm registry lookup failed; refusing to publish" >&2
  exit "$view_status"
fi
