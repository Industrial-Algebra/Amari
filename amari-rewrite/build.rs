// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn source_in(root: PathBuf) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = fs::read_dir(&root)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            name.starts_with("z3-src-").then_some(path.join("z3"))
        })
        .filter(|candidate| candidate.join("src/util/gparams.h").is_file())
        .collect();
    matches.sort();
    matches.pop()
}

fn vendor_roots(manifest_dir: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for ancestor in manifest_dir.ancestors() {
        roots.push(ancestor.join("vendor"));
        let config = ancestor.join(".cargo").join("config.toml");
        if let Ok(text) = fs::read_to_string(config) {
            for line in text.lines() {
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                if key.trim() == "directory" {
                    let directory = value.trim().trim_matches('"');
                    roots.push(ancestor.join(directory));
                }
            }
        }
    }
    roots
}

fn main() {
    println!("cargo:rerun-if-changed=src/smt/native_params.cpp");
    println!("cargo:rerun-if-env-changed=Z3_SRC_SOURCE_DIR");
    if env::var_os("CARGO_FEATURE_SMT").is_none() {
        return;
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let source_dir = env::var_os("Z3_SRC_SOURCE_DIR")
        .map(PathBuf::from)
        .or_else(|| vendor_roots(&manifest_dir).into_iter().find_map(source_in))
        .or_else(|| {
            let cargo_home = env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))?;
            fs::read_dir(cargo_home.join("registry").join("src"))
                .ok()?
                .filter_map(|entry| source_in(entry.ok()?.path()))
                .last()
        })
        .expect("dependency-managed z3-src headers");
    if !source_dir.join("src/util/gparams.h").is_file() {
        panic!(
            "z3-src headers not found at {}: missing src/util/gparams.h",
            source_dir.display()
        );
    }

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .file("src/smt/native_params.cpp")
        .include(source_dir.join("src"));
    if cfg!(target_env = "msvc") {
        build.flag_if_supported("/std:c++20");
    } else {
        build.flag_if_supported("-std=c++20");
    }
    build.compile("amari_z3_native_params");

    // z3-sys supplies the vendored static library and its search path. This
    // only names the same library; it never downloads or selects a host Z3.
    if cfg!(target_os = "windows") {
        println!("cargo:rustc-link-lib=static=libz3");
    } else {
        println!("cargo:rustc-link-lib=static=z3");
    }
}
