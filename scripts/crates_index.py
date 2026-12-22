#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Classify one exact crates.io sparse-index version record."""

import json
import sys
from urllib.error import HTTPError, URLError
from urllib.request import urlopen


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


def classify(name, version, opener=None):
    opener = opener or urlopen
    url = index_url(name)
    try:
        with opener(url, timeout=10) as response:
            payload = response.read()
    except HTTPError as error:
        if error.code == 404:
            return "missing"
        raise RegistryStateError(f"{name}@{version}: registry HTTP {error.code}") from error
    except URLError as error:
        raise RegistryStateError(f"{name}@{version}: registry lookup failed: {error}") from error

    try:
        records = [json.loads(line) for line in payload.decode().splitlines() if line.strip()]
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RegistryStateError(f"{name}@{version}: malformed sparse-index JSONL") from error

    for record in records:
        if not isinstance(record, dict):
            raise RegistryStateError(f"{name}@{version}: sparse-index record is not an object")
        if record.get("name") != name or not isinstance(record.get("vers"), str):
            raise RegistryStateError(f"{name}@{version}: sparse-index record identity mismatch")
        if not isinstance(record.get("yanked"), bool):
            raise RegistryStateError(f"{name}@{version}: sparse-index yanked is not boolean")
        if record["vers"] == version:
            if record["yanked"]:
                raise RegistryStateError(f"{name}@{version}: version is yanked")
            return "published"
    return "missing"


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
