// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

fn locked_z3_src_version(manifest_dir: &Path) -> Option<String> {
    for ancestor in manifest_dir.ancestors() {
        let Ok(lock) = fs::read_to_string(ancestor.join("Cargo.lock")) else {
            continue;
        };
        let lock: toml::Value = toml::from_str(&lock).expect("valid Cargo.lock");
        for package in lock
            .get("package")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            if package["name"].as_str() == Some("z3-src") {
                return package["version"].as_str().map(str::to_owned);
            }
        }
    }
    None
}

fn package_version(source_dir: &Path) -> Option<String> {
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(source_dir.join("Cargo.toml")).ok()?).ok()?;
    let package = manifest["package"].as_table()?;
    if package["name"].as_str() != Some("z3-src") {
        return None;
    }
    if let Some(version) = package["version"].as_str() {
        return Some(version.to_owned());
    }
    if package
        .get("version")
        .and_then(|version| version.get("workspace"))
        .and_then(toml::Value::as_bool)
        == Some(true)
    {
        for ancestor in source_dir.ancestors() {
            let Ok(workspace) = fs::read_to_string(ancestor.join("Cargo.toml")) else {
                continue;
            };
            let workspace: toml::Value = toml::from_str(&workspace).ok()?;
            if let Some(version) = workspace
                .get("workspace")
                .and_then(|workspace| workspace.get("package"))
                .and_then(|package| package.get("version"))
                .and_then(toml::Value::as_str)
            {
                return Some(version.to_owned());
            }
        }
    }
    None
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
    let mut roots = BTreeSet::new();
    for ancestor in manifest_dir.ancestors() {
        roots.insert(
            ancestor
                .join("vendor")
                .canonicalize()
                .unwrap_or_else(|_| ancestor.join("vendor")),
        );
        let config = ancestor.join(".cargo").join("config.toml");
        if let Ok(text) = fs::read_to_string(config) {
            let config: toml::Value = toml::from_str(&text).expect("valid Cargo config");
            for (_, source) in config
                .get("source")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flatten()
            {
                for (name, definition) in source.as_table().into_iter().flatten() {
                    if name == "directory" {
                        if let Some(directory) = definition.as_str() {
                            roots.insert(
                                ancestor
                                    .join(directory)
                                    .canonicalize()
                                    .unwrap_or_else(|_| ancestor.join(directory)),
                            );
                        }
                    }
                }
            }
        }
    }
    roots.into_iter().collect()
}

fn patch_roots(manifest_dir: &Path) -> Vec<PathBuf> {
    let mut roots = BTreeSet::new();
    for ancestor in manifest_dir.ancestors() {
        for manifest in [
            ancestor.join("Cargo.toml"),
            ancestor.join(".cargo").join("config.toml"),
        ] {
            let Ok(text) = fs::read_to_string(manifest) else {
                continue;
            };
            let manifest: toml::Value = toml::from_str(&text).expect("valid Cargo manifest");
            for (_, patch) in manifest
                .get("patch")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flatten()
            {
                for (_, replacement) in patch.as_table().into_iter().flatten() {
                    if let Some(path) = replacement
                        .get("z3-src")
                        .and_then(|z3_src| z3_src.get("path"))
                        .and_then(toml::Value::as_str)
                    {
                        roots.insert(
                            ancestor
                                .join(path)
                                .canonicalize()
                                .unwrap_or_else(|_| ancestor.join(path)),
                        );
                    }
                }
            }
        }
    }
    roots.into_iter().collect()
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
