// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "smt")]
fn main() {
    use std::{env, fs, path::PathBuf};

    println!("cargo:rerun-if-changed=src/smt/native_params.cpp");
    println!("cargo:rerun-if-env-changed=Z3_SRC_SOURCE_DIR");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let native_out = out_dir.join("z3-native");
    if let Err(error) = fs::remove_dir_all(&native_out) {
        if error.kind() != std::io::ErrorKind::NotFound {
            panic!("cannot clear native Z3 output: {error}");
        }
    }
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

    let lib_dir = artifacts.lib_dir();
    let _library = ["libz3.a", "libz3.lib", "z3.lib"]
        .into_iter()
        .map(|name| lib_dir.join(name))
        .find(|candidate| candidate.is_file())
        .expect("producer archive in the z3-src output");
    // z3-sys uses this archive through its supported pkg-config/override path;
    // there is no second producer or host fallback. The C++ shim uses the same
    // source headers, so the C++ ABI and process-global state are shared.
    std::env::set_var("Z3_LIBRARY_PATH_OVERRIDE", lib_dir);
    std::env::set_var("PKG_CONFIG_PATH", lib_dir.join("pkgconfig"));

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

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    if cfg!(target_os = "windows") {
        println!("cargo:rustc-link-lib=static=libz3");
    } else {
        println!("cargo:rustc-link-lib=static=z3");
    }
}

#[cfg(not(feature = "smt"))]
fn main() {}
