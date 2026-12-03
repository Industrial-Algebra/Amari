// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{env, fs, path::PathBuf};

#[cfg(feature = "smt")]
fn main() {
    println!("cargo:rerun-if-changed=src/smt/native_params.cpp");
    println!("cargo:rerun-if-env-changed=Z3_SRC_SOURCE_DIR");
    if env::var_os("CARGO_FEATURE_SMT").is_none() {
        return;
    }

    // Resolve the native source through the same Cargo package z3-sys uses.
    // This honors patches, source replacement, vendoring, and Z3_SRC_SOURCE_DIR
    // without guessing from directory names or registry iteration order.
    let artifacts = z3_src::build();
    let lib_dir = artifacts.lib_dir().to_path_buf();
    let library = if cfg!(target_os = "windows") {
        lib_dir.join("z3.lib")
    } else {
        lib_dir.join("libz3.a")
    };
    std::env::set_var("Z3_LIBRARY_PATH_OVERRIDE", &library);
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    let cache = artifacts
        .lib_dir()
        .parent()
        .unwrap()
        .join("build/CMakeCache.txt");
    let cache = fs::read_to_string(&cache).expect("read resolved Z3 CMake cache");
    let source_dir = cache
        .lines()
        .find_map(|line| {
            line.strip_prefix("Z3_SOURCE_DIR:STATIC=")
                .map(PathBuf::from)
        })
        .expect("resolved Z3 source directory");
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

    // Link against the z3-sys library, not the second build used to obtain the
    // exact matching headers. The C API and the shim therefore share one Z3
    // process-global state and one C++ ABI.
    if cfg!(target_os = "windows") {
        println!("cargo:rustc-link-lib=static=libz3");
    } else {
        println!("cargo:rustc-link-lib=static=z3");
    }
}

#[cfg(not(feature = "smt"))]
fn main() {}
