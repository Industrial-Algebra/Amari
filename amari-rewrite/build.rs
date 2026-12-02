// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/smt/native_params.cpp");
    if env::var_os("CARGO_FEATURE_SMT").is_none() {
        return;
    }

    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))
        .expect("Cargo home for z3-src headers");
    let registry_src = cargo_home.join("registry").join("src");
    let mut source_dir = None;
    for registry in fs::read_dir(registry_src).expect("read Cargo registry sources") {
        let registry = registry.expect("registry entry");
        let candidate = registry.path().join("z3-src-416.0.2").join("z3");
        if candidate.join("src/util/gparams.h").is_file() {
            source_dir = Some(candidate);
            break;
        }
    }
    let source_dir = source_dir.expect("dependency-managed z3-src headers");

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
