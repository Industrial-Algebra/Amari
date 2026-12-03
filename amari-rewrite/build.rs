// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "smt")]
use z3_sys as _;

#[cfg(feature = "smt")]
fn main() {
    use std::{env, fs, path::PathBuf};

    println!("cargo:rerun-if-changed=src/smt/native_params.cpp");
    println!("cargo:rerun-if-env-changed=Z3_SRC_SOURCE_DIR");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let native_out = out_dir.join("z3-native");
    // Always produce a fresh archive for the current source revision. This
    // avoids stale install prefixes and makes in-place source edits explicit
    // rather than depending on z3-sys's cache invalidation.
    let _ = fs::remove_dir_all(&native_out);
    env::set_var("OUT_DIR", &native_out);
    let artifacts = z3_src::build();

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
    println!("cargo:rerun-if-changed={}", source_dir.display());
    if !source_dir.join("src/util/gparams.h").is_file() {
        panic!(
            "z3-src headers not found at {}: missing src/util/gparams.h",
            source_dir.display()
        );
    }

    let built_library = if cfg!(target_os = "windows") {
        artifacts.lib_dir().join("z3.lib")
    } else {
        artifacts.lib_dir().join("libz3.a")
    };
    if !built_library.is_file() {
        panic!("z3-src did not produce {}", built_library.display());
    }

    // z3-sys is a build dependency, so its vendored build has completed before
    // this script. Install the exact fresh archive at that same link location;
    // z3-sys and this shim then share one native artifact and one global state.
    let build_root = out_dir.ancestors().nth(3).expect("Cargo build root");
    let mut z3_sys_outputs = Vec::new();
    for entry in fs::read_dir(build_root).expect("read Cargo build directory") {
        let entry = entry.expect("Cargo build entry");
        if entry.file_name() != "z3-sys" {
            continue;
        }
        for child in fs::read_dir(entry.path()).expect("read z3-sys build directory") {
            let out = child.expect("z3-sys build child").path().join("out");
            let lib_dir = out.join("lib");
            let library = if cfg!(target_os = "windows") {
                lib_dir.join("z3.lib")
            } else {
                lib_dir.join("libz3.a")
            };
            if library.is_file() {
                z3_sys_outputs.push(library);
            }
        }
    }
    if z3_sys_outputs.len() != 1 {
        panic!(
            "expected one z3-sys library, found {}; set a single vendored configuration",
            z3_sys_outputs.len()
        );
    }
    let z3_sys_library = z3_sys_outputs.pop().expect("one z3-sys library");
    fs::copy(&built_library, &z3_sys_library).expect("install fresh z3-sys archive");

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

    println!(
        "cargo:rustc-link-search=native={}",
        z3_sys_library.parent().unwrap().display()
    );
    if cfg!(target_os = "windows") {
        println!("cargo:rustc-link-lib=static=libz3");
    } else {
        println!("cargo:rustc-link-lib=static=z3");
    }
}

#[cfg(not(feature = "smt"))]
fn main() {}
