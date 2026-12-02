// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn locked_z3_src_version(manifest_dir: &Path) -> Option<String> {
    for ancestor in manifest_dir.ancestors() {
        let Ok(lock) = fs::read_to_string(ancestor.join("Cargo.lock")) else {
            continue;
        };
        for package in lock.split("[[package]]") {
            if !package.contains("name = \"z3-src\"") {
                continue;
            }
            if let Some(version) = package.lines().find_map(|line| {
                line.trim_start()
                    .strip_prefix("version = \"")
                    .and_then(|rest| rest.strip_suffix('"'))
                    .map(str::to_owned)
            }) {
                return Some(version);
            }
        }
    }
    None
}

fn package_version(source_dir: &Path) -> Option<String> {
    let manifest = fs::read_to_string(source_dir.join("Cargo.toml")).ok()?;
    if !manifest.contains("name = \"z3-src\"") {
        return None;
    }
    manifest.lines().find_map(|line| {
        line.trim_start()
            .strip_prefix("version = \"")
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned)
    })
}

fn source_in(root: PathBuf, version: Option<&str>) -> Option<PathBuf> {
    if package_version(&root).as_deref() == version && root.join("z3/src/util/gparams.h").is_file()
    {
        return Some(root.join("z3"));
    }
    if let Some(version) = version {
        let candidate = root.join(format!("z3-src-{version}")).join("z3");
        if candidate.join("src/util/gparams.h").is_file() {
            return Some(candidate);
        }
        let unversioned = root.join("z3-src").join("z3");
        if package_version(unversioned.parent()?).as_deref() == Some(version)
            && unversioned.join("src/util/gparams.h").is_file()
        {
            return Some(unversioned);
        }
        return None;
    }
    let unversioned = root.join("z3-src").join("z3");
    if unversioned.join("src/util/gparams.h").is_file() {
        return Some(unversioned);
    }
    let mut matches: Vec<PathBuf> = fs::read_dir(&root)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            name.starts_with("z3-src-").then_some(path.join("z3"))
        })
        .filter(|candidate| candidate.join("src/util/gparams.h").is_file())
        .collect();
    if matches.len() == 1 {
        matches.pop()
    } else {
        None
    }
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

fn patch_roots(manifest_dir: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for ancestor in manifest_dir.ancestors() {
        let config = ancestor.join(".cargo").join("config.toml");
        let Ok(text) = fs::read_to_string(config) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if !line.starts_with("z3-src") || !line.contains("path") {
                continue;
            }
            if let Some((_, path)) = line.split_once("path") {
                if let Some(path) = path.split('"').nth(1) {
                    roots.push(ancestor.join(path));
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
    let version = locked_z3_src_version(&manifest_dir);
    let patched = patch_roots(&manifest_dir);
    let source_dir = if let Some(override_dir) = env::var_os("Z3_SRC_SOURCE_DIR") {
        PathBuf::from(override_dir)
    } else if !patched.is_empty() {
        patched
            .into_iter()
            .find_map(|root| source_in(root, version.as_deref()))
            .expect("patched z3-src source or matching version")
    } else {
        let vendored: Vec<PathBuf> = vendor_roots(&manifest_dir)
            .into_iter()
            .filter_map(|root| source_in(root, version.as_deref()))
            .collect();
        if vendored.len() > 1 {
            panic!("ambiguous Cargo vendor z3-src sources; set Z3_SRC_SOURCE_DIR explicitly");
        }
        if vendored.len() == 1 {
            vendored.into_iter().next().expect("one vendor source")
        } else {
            let cargo_home = env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))
                .expect("Cargo home for z3-src headers");
            let matches: Vec<PathBuf> = fs::read_dir(cargo_home.join("registry").join("src"))
                .expect("read Cargo registry sources")
                .filter_map(|entry| source_in(entry.ok()?.path(), version.as_deref()))
                .collect();
            if matches.len() == 1 {
                matches.into_iter().next().expect("one registry source")
            } else {
                panic!("ambiguous or missing z3-src sources; set Z3_SRC_SOURCE_DIR explicitly")
            }
        }
    };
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
