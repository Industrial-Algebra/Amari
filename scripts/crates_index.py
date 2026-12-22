#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Classify one exact crates.io sparse-index version record."""

import json
import sys
from urllib.error import HTTPError, URLError
from urllib.request import HTTPRedirectHandler, build_opener


class NoRedirectHandler(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class RegistryStateError(ValueError):
    pass


def index_url(name):
    length = len(name)
    if length == 1:
        return f"https://index.crates.io/1/{name}"
    if length == 2:
        return f"https://index.crates.io/2/{name}"
    if length == 3:
        return f"https://index.crates.io/3/{name[0]}/{name}"
    return f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}"


def reject_constant(value):
    raise RegistryStateError(f"invalid JSON constant: {value}")


def reject_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise RegistryStateError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def classify(name, version, opener=None):
    if not name or not version.strip():
        raise RegistryStateError("crate name and version must be non-empty")
    opener = opener or build_opener(NoRedirectHandler).open
    url = index_url(name)
    try:
        with opener(url, timeout=10) as response:
            if response.getcode() != 200:
                raise RegistryStateError(
                    f"{name}@{version}: unexpected registry HTTP {response.getcode()}"
                )
            if response.geturl() != url:
                raise RegistryStateError(f"{name}@{version}: redirected registry response")
            payload = response.read()
    except HTTPError as error:
        if error.code == 404 and error.geturl() == url:
            return "missing"
        raise RegistryStateError(f"{name}@{version}: registry HTTP {error.code}") from error
    except URLError as error:
        raise RegistryStateError(f"{name}@{version}: registry lookup failed: {error}") from error

    if not payload.strip():
        raise RegistryStateError(f"{name}@{version}: empty sparse-index response")
    try:
        records = [
            json.loads(
                line,
                parse_constant=reject_constant,
                object_pairs_hook=reject_duplicate_keys,
            )
            for line in payload.decode().splitlines()
            if line.strip()
        ]
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RegistryStateError(f"{name}@{version}: malformed sparse-index JSONL") from error
    if not records:
        raise RegistryStateError(f"{name}@{version}: no sparse-index records")

    exact_matches = []
    for record in records:
        if not isinstance(record, dict):
            raise RegistryStateError(f"{name}@{version}: sparse-index record is not an object")
        if record.get("name") != name or not isinstance(record.get("vers"), str):
            raise RegistryStateError(f"{name}@{version}: sparse-index record identity mismatch")
        if not record["vers"].strip():
            raise RegistryStateError(f"{name}@{version}: sparse-index version is empty")
        if not isinstance(record.get("yanked"), bool):
            raise RegistryStateError(f"{name}@{version}: sparse-index yanked is not boolean")
        if record["vers"] == version:
            exact_matches.append(record["yanked"])

    if not exact_matches:
        return "missing"
    if any(exact_matches):
        raise RegistryStateError(f"{name}@{version}: version is yanked")
    if len(exact_matches) != 1:
        raise RegistryStateError(f"{name}@{version}: duplicate non-yanked records")
    return "published"


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) != 2:
        raise SystemExit("usage: crates_index.py <crate-name> <version>")
    try:
        print(classify(argv[0], argv[1]))
    except RegistryStateError as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1) from error


if __name__ == "__main__":
    main()
