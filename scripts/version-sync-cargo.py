#!/usr/bin/env python3
"""Update and verify internal Amari path dependency versions in Cargo.toml."""

import re
import sys
from pathlib import Path


def code_only(line):
    quote = None
    escaped = False
    for index, char in enumerate(line):
        if char in "\"'":
            if quote is None:
                quote = char
            elif char == quote and not escaped:
                quote = None
        if char == '#' and quote is None:
            return line[:index]
        escaped = char == '\\' and not escaped
    return line


def has_path_key(code):
    quote = None
    escaped = False
    for index, char in enumerate(code):
        if char in "\"'":
            if quote is None:
                quote = char
            elif char == quote and not escaped:
                quote = None
        elif quote is None and (index == 0 or code[index - 1] in '{,'):
            start = index
            while start < len(code) and code[start].isspace():
                start += 1
            for candidate in ('path', '"path"', "'path'"):
                if code.startswith(candidate, start):
                    tail = code[start + len(candidate):].lstrip()
                    if tail.startswith('='):
                        return True
        escaped = char == '\\' and not escaped
    return False


def dependency_name(code):
    match = re.match(r'\s*([^\s=]+)\s*=', code)
    return match.group(1).strip('"\'') if match else None


def internal_name(name):
    return name == 'amari' or name.startswith('amari-')


def independent_name(name):
    return name in {'amari-z3', 'amari-z3-sys'}


def version_match(code):
    return re.search(r'\s*(?:"version"|\'version\'|version)\s*=\s*(["\'])(.*?)\1', code)


def replace_version(code, new_version):
    return re.sub(
        r'(?:"version"|\'version\'|version)\s*=\s*(["\'])(.*?)\1',
        lambda match: f'version = {match.group(1)}{new_version}{match.group(1)}',
        code,
    )


def table_name(code):
    dependency = re.match(r'\s*\[(?:workspace\.)?dependencies(?:\.([^\]]+))?\]', code)
    if dependency:
        return dependency.group(1) or '__base_dependencies__'
    if re.match(r'\s*\[[^\]]+\]', code):
        return '__other__'
    return None


def process_manifest(path, new_version=None, expected=None):
    output = []
    stale = []
    table = None
    table_has_path = False
    table_start = 0

    def flush_table():
        nonlocal table, table_has_path, table_start
        if table and internal_name(table) and not independent_name(table) and table_has_path:
            for index in range(table_start, len(output)):
                original = output[index]
                code = code_only(original)
                if version_match(code):
                    if new_version is not None:
                        output[index] = replace_version(code, new_version) + original[len(code):]
                    elif version_match(code).group(2) != expected:
                        stale.append(f'{path}:{original.strip()}')
        table = None
        table_has_path = False
        table_start = 0

    for original in path.read_text().splitlines(keepends=True):
        code = code_only(original)
        next_table = table_name(code)
        if next_table is not None:
            flush_table()
            table = next_table
            output.append(original)
            if next_table == '__base_dependencies__':
                table = None
            else:
                table_start = len(output)
            continue
        if table is not None:
            if has_path_key(code):
                table_has_path = True
            output.append(original)
            continue
        name = dependency_name(code)
        if name and internal_name(name) and not independent_name(name) and has_path_key(code):
            if new_version is not None:
                original = replace_version(code, new_version) + original[len(code):]
            elif version_match(code) and version_match(code).group(2) != expected:
                stale.append(f'{path}:{original.strip()}')
        output.append(original)
    flush_table()
    return output, stale


def main():
    mode = sys.argv[1]
    if mode == 'update':
        version, raw_path = sys.argv[2:4]
    elif mode == 'verify':
        raw_path, version = sys.argv[2:4]
    else:
        raise SystemExit(f'unknown mode: {mode}')
    path = Path(raw_path)
    if mode == 'update':
        output, _ = process_manifest(path, new_version=version)
        path.write_text(''.join(output))
    elif mode == 'verify':
        _, stale = process_manifest(path, expected=version)
        print('\n'.join(stale))
    else:
        raise SystemExit(f'unknown mode: {mode}')


if __name__ == '__main__':
    main()
