// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bounded TypeScript and generated declaration inspection (Task 9B).

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use amari_discovery::{
    inspect_npm_project, inspect_typescript_sources, Catalog, InspectionLimit, InspectionLimits,
    SnapshotState, TypeScriptExportKind, TypeScriptFileRole, TypeScriptImportKind,
    TypeScriptInspectionWarning, TypeScriptRuntimeSignal,
};

const DECLARATION_PATH: &str = "node_modules/@justinelliottcobb/amari-wasm/amari_wasm.d.ts";

fn fixture_source() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/ts-project"
    ))
}

fn materialize_fixture() -> TempDir {
    let version = Catalog::embedded().unwrap().version().to_string();
    let temp = TempDir::new().unwrap();
    copy_and_transform(fixture_source(), temp.path(), &version);
    temp
}

fn copy_and_transform(src: &Path, dst: &Path, version: &str) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        let source = entry.path();
        if source.is_dir() {
            copy_and_transform(&source, &dst.join(name), version);
        } else if name_text == "amari_wasm.d.ts.fixture" {
            let declaration = dst
                .join("node_modules")
                .join("@justinelliottcobb")
                .join("amari-wasm")
                .join("amari_wasm.d.ts");
            fs::create_dir_all(declaration.parent().unwrap()).unwrap();
            fs::copy(source, declaration).unwrap();
        } else if let Some(base) = name_text.strip_suffix(".in") {
            let content = fs::read_to_string(source).unwrap();
            fs::write(
                dst.join(base),
                content.replace("__AMARI_VERSION__", version),
            )
            .unwrap();
        } else {
            fs::copy(source, dst.join(name)).unwrap();
        }
    }
}

fn replace_legacy_scope(root: &Path) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            replace_legacy_scope(&path);
        } else if let Ok(content) = fs::read_to_string(&path) {
            let updated = content.replace(
                "@justinelliottcobb/amari-wasm",
                "@industrialalgebra/amari-wasm",
            );
            if updated != content {
                fs::write(&path, updated).unwrap();
            }
        }
    }
}

fn materialize_industrial_fixture() -> TempDir {
    let temp = materialize_fixture();
    fs::rename(
        temp.path().join("node_modules/@justinelliottcobb"),
        temp.path().join("node_modules/@industrialalgebra"),
    )
    .unwrap();
    replace_legacy_scope(temp.path());
    temp
}

fn inspect(root: &Path, limits: &InspectionLimits) -> amari_discovery::TypeScriptInspection {
    let npm = inspect_npm_project(root, limits).unwrap();
    let catalog = Catalog::embedded().unwrap();
    inspect_typescript_sources(root, &npm, &catalog, limits).unwrap()
}

#[test]
fn imports_and_aliases_are_package_scoped() {
    let temp = materialize_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("WasmMultivector300")
            && import.local_name.as_deref() == Some("Multivector")
            && import.kind == TypeScriptImportKind::Named
            && import.source.path == "src/index.ts"
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.local_name.as_deref() == Some("amari")
            && import.kind == TypeScriptImportKind::Namespace
    }));
    assert!(inspection
        .imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Dynamic));
    assert!(inspection.imports.iter().all(|import| {
        import.package_name == "@justinelliottcobb/amari-wasm"
            && !import.source.content_hash.is_empty()
    }));
}

#[test]
fn industrial_scope_imports_and_declarations_are_recognized() {
    let temp = materialize_industrial_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(!inspection.imports.is_empty());
    assert!(inspection
        .imports
        .iter()
        .all(|import| import.package_name == "@industrialalgebra/amari-wasm"));
    assert!(!inspection.declaration_exports.is_empty());
    assert!(inspection.declaration_exports.iter().all(|export| {
        export
            .source
            .path
            .starts_with("node_modules/@industrialalgebra/amari-wasm/")
    }));
}

#[test]
fn semicolonless_imports_bind_each_clause_to_its_own_scope() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/dual.ts"),
        r#"import { LegacyThing } from "@justinelliottcobb/amari-wasm"
import { NewThing } from "@industrialalgebra/amari-wasm"
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("LegacyThing")
            && import.package_name == "@justinelliottcobb/amari-wasm"
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("NewThing")
            && import.package_name == "@industrialalgebra/amari-wasm"
    }));
}

#[test]
fn semicolonless_side_effect_imports_are_all_retained() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/side-effects.ts"),
        r#"import "@justinelliottcobb/amari-wasm"
import "@industrialalgebra/amari-wasm"
import "@justinelliottcobb/amari-wasm"; import "@industrialalgebra/amari-wasm";
import
  "@justinelliottcobb/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    for (package_name, minimum) in [
        ("@justinelliottcobb/amari-wasm", 3),
        ("@industrialalgebra/amari-wasm", 2),
    ] {
        let count = inspection
            .imports
            .iter()
            .filter(|import| {
                import.package_name == package_name
                    && import.kind == TypeScriptImportKind::SideEffect
            })
            .count();
        assert!(
            count >= minimum,
            "{package_name}: expected at least {minimum}, got {count}"
        );
    }
}

#[test]
fn reexports_and_template_text_do_not_create_import_evidence() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/not-imports.ts"),
        r#"export { LegacyThing } from "@justinelliottcobb/amari-wasm";
const text = `import { NewThing } from "@industrialalgebra/amari-wasm"`;
import { GoodThing } from "@justinelliottcobb/amari-wasm"; export { BadThing } from "@industrialalgebra/amari-wasm";
const quoted = "import { FakeThing } from '@industrialalgebra/amari-wasm'";
const nested = `outer ${`import { NestedThing } from "@industrialalgebra/amari-wasm"`}`;
const nestedObject = `outer ${{ text: `import { NestedObjectThing } from "@industrialalgebra/amari-wasm"` }}`;
const commentTemplate = `outer ${{ /* } */ text: `import { CommentThing } from "@industrialalgebra/amari-wasm"` }}`;
const computed = import("@industrialalgebra/amari-wasm" + "/subpath");
member.require("@justinelliottcobb/amari-wasm");
member.import("@industrialalgebra/amari-wasm");
export * from "@justinelliottcobb/amari-wasm";
export { import as ExportedThing } from "@industrialalgebra/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    let file_imports: Vec<_> = inspection
        .imports
        .iter()
        .filter(|import| import.source.path == "src/not-imports.ts")
        .collect();
    assert_eq!(file_imports.len(), 1);
    assert_eq!(file_imports[0].imported_name.as_deref(), Some("GoodThing"));
    assert_eq!(
        file_imports[0].package_name,
        "@justinelliottcobb/amari-wasm"
    );
}

#[test]
fn multiline_imports_preserve_their_clauses() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/multiline.ts"),
        r#"import
  { NewThing }
  from "@industrialalgebra/amari-wasm";
import {
  LegacyThing,
} from "@justinelliottcobb/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("NewThing")
            && import.package_name == "@industrialalgebra/amari-wasm"
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("LegacyThing")
            && import.package_name == "@justinelliottcobb/amari-wasm"
    }));
}

#[test]
fn default_and_namespace_imports_do_not_emit_named_bindings() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/default-namespace.ts"),
        r#"import DefaultThing from "@justinelliottcobb/amari-wasm";
import * as NewThings from "@industrialalgebra/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());
    let file_imports: Vec<_> = inspection
        .imports
        .iter()
        .filter(|import| import.source.path == "src/default-namespace.ts")
        .collect();

    assert_eq!(file_imports.len(), 2);
    assert!(file_imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default
            && import.local_name.as_deref() == Some("DefaultThing")
    }));
    assert!(file_imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Namespace
            && import.local_name.as_deref() == Some("NewThings")
    }));
    assert!(!file_imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Named));
}

#[test]
fn combined_default_named_and_dynamic_options_are_preserved() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/combined.ts"),
        r#"import DefaultThing, { NamedThing } from "@justinelliottcobb/amari-wasm";
const lazy = import("@industrialalgebra/amari-wasm", { with: { type: "wasm" } });
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());
    let file_imports: Vec<_> = inspection
        .imports
        .iter()
        .filter(|import| import.source.path == "src/combined.ts")
        .collect();

    assert!(file_imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default
            && import.local_name.as_deref() == Some("DefaultThing")
    }));
    assert!(file_imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Named
            && import.imported_name.as_deref() == Some("NamedThing")
    }));
    assert!(file_imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Dynamic));
}

#[test]
fn semicolonless_reexports_do_not_hide_following_imports() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/following-import.ts"),
        r#"export { ReexportedThing } from "@justinelliottcobb/amari-wasm"
import { RealThing } from "@industrialalgebra/amari-wasm"
const required = require("@industrialalgebra/amari-wasm");
export function load() {
  return import("@industrialalgebra/amari-wasm");
}
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("RealThing")
            && import.package_name == "@industrialalgebra/amari-wasm"
    }));
    assert!(!inspection
        .imports
        .iter()
        .any(|import| import.imported_name.as_deref() == Some("ReexportedThing")));
    assert!(inspection
        .imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Require));
    assert!(inspection
        .imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Dynamic));
}

#[test]
fn semicolonless_reexport_does_not_hide_function_imports() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/function-after-reexport.ts"),
        r#"export { ReexportedThing } from "@justinelliottcobb/amari-wasm"
function load() {
  return import("@industrialalgebra/amari-wasm");
}
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection
        .imports
        .iter()
        .any(|import| import.kind == TypeScriptImportKind::Dynamic));
}

#[test]
fn contextual_keyword_default_bindings_are_preserved() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/keyword-bindings.ts"),
        r#"import type from "@justinelliottcobb/amari-wasm";
import from from "@industrialalgebra/amari-wasm";
import type, { NamedThing } from "@justinelliottcobb/amari-wasm";
import type type from "@justinelliottcobb/amari-wasm";
import type from from "@industrialalgebra/amari-wasm";
import { type InlineThing } from "@justinelliottcobb/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default && import.local_name.as_deref() == Some("type")
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default && import.local_name.as_deref() == Some("from")
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Named
            && import.imported_name.as_deref() == Some("NamedThing")
            && !import.type_only
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default
            && import.local_name.as_deref() == Some("type")
            && import.type_only
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Default
            && import.local_name.as_deref() == Some("from")
            && import.type_only
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.kind == TypeScriptImportKind::Named
            && import.imported_name.as_deref() == Some("InlineThing")
            && import.type_only
    }));
}

#[test]
fn semicolonless_local_exports_do_not_hide_following_imports() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/local-export.ts"),
        r#"export { LocalThing }
import { FollowingThing } from "@industrialalgebra/amari-wasm"
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("FollowingThing")
            && import.package_name == "@industrialalgebra/amari-wasm"
    }));
}

#[test]
fn runtime_aliases_and_quoted_names_are_not_type_only() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src/aliases.ts"),
        r#"import { type as RenamedType, "quoted-name" as quotedLocal } from "@justinelliottcobb/amari-wasm";
"#,
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("type")
            && import.local_name.as_deref() == Some("RenamedType")
            && !import.type_only
    }));
    assert!(inspection.imports.iter().any(|import| {
        import.imported_name.as_deref() == Some("quoted-name")
            && import.local_name.as_deref() == Some("quotedLocal")
            && !import.type_only
    }));
}

#[test]
fn javascript_tests_examples_and_vocabulary_are_classified() {
    let temp = materialize_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.imports.iter().any(|import| {
        import.source.path == "examples/demo.js"
            && import.imported_name.as_deref() == Some("WasmMultivector300")
    }));
    assert!(inspection.file_contexts.iter().any(|context| {
        context.source.path == "examples/demo.js" && context.role == TypeScriptFileRole::Example
    }));
    assert!(inspection.file_contexts.iter().any(|context| {
        context.source.path == "tests/amari.test.ts" && context.role == TypeScriptFileRole::Test
    }));
    assert!(inspection
        .vocabulary
        .iter()
        .any(|evidence| evidence.term == "tropical algebra"));
    assert!(inspection
        .vocabulary
        .iter()
        .any(|evidence| evidence.term == "dual number"));
}

#[test]
fn generated_declaration_exports_are_typed_and_content_addressed() {
    let temp = materialize_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    for (name, kind) in [
        ("WasmMultivector300", TypeScriptExportKind::Class),
        ("initSync", TypeScriptExportKind::Function),
        ("TropicalMode", TypeScriptExportKind::Enum),
        ("InitOutput", TypeScriptExportKind::Interface),
        ("InitInput", TypeScriptExportKind::TypeAlias),
    ] {
        assert!(inspection
            .declaration_exports
            .iter()
            .any(|export| export.name == name && export.kind == kind));
    }
    assert!(inspection
        .declaration_exports
        .iter()
        .all(|export| export.source.path == DECLARATION_PATH));
}

#[test]
fn bundler_and_runtime_signals_are_typed() {
    let temp = materialize_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());
    let signals: Vec<_> = inspection
        .runtime_signals
        .iter()
        .map(|evidence| evidence.signal)
        .collect();

    assert!(signals.contains(&TypeScriptRuntimeSignal::Vite));
    assert!(signals.contains(&TypeScriptRuntimeSignal::Browser));
    assert!(signals.contains(&TypeScriptRuntimeSignal::Node));
    assert!(signals.contains(&TypeScriptRuntimeSignal::WebAssembly));
}

#[test]
fn declarations_map_to_shared_semantic_capability_ids() {
    let temp = materialize_fixture();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    let geometric = inspection
        .capabilities
        .iter()
        .find(|evidence| evidence.wasm_path == "WasmMultivector300.geometricProduct")
        .expect("geometric-product mapping");
    assert_eq!(
        geometric.capability_id.to_string(),
        "amari:amari-core:product:geometric-product"
    );
    assert_eq!(geometric.source.path, DECLARATION_PATH);

    assert!(inspection
        .capabilities
        .iter()
        .any(|evidence| evidence.wasm_path == "WasmRotor300.apply"));
}

#[test]
fn missing_declaration_file_is_typed_and_capabilities_are_not_fabricated() {
    let temp = materialize_fixture();
    fs::remove_file(temp.path().join(DECLARATION_PATH)).unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.declaration_exports.is_empty());
    assert!(inspection.capabilities.is_empty());
    assert!(inspection.warnings.iter().any(|warning| matches!(
        warning,
        TypeScriptInspectionWarning::MissingDeclarations { path }
            if path == DECLARATION_PATH
    )));
}

#[test]
fn malformed_declarations_are_sanitized() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join(DECLARATION_PATH),
        "SECRET-DTS-SOURCE not a declaration",
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());

    assert!(inspection.warnings.iter().any(|warning| matches!(
        warning,
        TypeScriptInspectionWarning::MalformedDeclarations { path, .. }
            if path == DECLARATION_PATH
    )));
    let json = serde_json::to_string(&inspection).unwrap();
    assert!(!json.contains("SECRET-DTS-SOURCE"));
}

#[test]
fn file_count_limit_returns_deterministic_partial_evidence() {
    let temp = materialize_fixture();
    let limits = InspectionLimits {
        max_inspection_files: 1,
        ..InspectionLimits::default()
    };
    let inspection = inspect(temp.path(), &limits);

    assert_eq!(inspection.inspected_file_count, 1);
    assert!(matches!(
        inspection.state,
        SnapshotState::LimitExceeded {
            limit: InspectionLimit::FileCount {
                max: 1,
                observed: 2
            }
        }
    ));
}

#[test]
fn oversized_source_is_typed_and_does_not_leak_content() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src").join("large.ts"),
        "SECRET-LARGE-TS".repeat(100),
    )
    .unwrap();
    let limits = InspectionLimits {
        max_per_file_bytes: 512,
        ..InspectionLimits::default()
    };
    let inspection = inspect(temp.path(), &limits);

    assert!(inspection.warnings.iter().any(|warning| matches!(
        warning,
        TypeScriptInspectionWarning::OversizedFile { path, .. }
            if path == "src/large.ts"
    )));
    assert!(!serde_json::to_string(&inspection)
        .unwrap()
        .contains("SECRET-LARGE-TS"));
}

#[test]
fn unrelated_non_source_file_leaves_inspection_equal() {
    let temp = materialize_fixture();
    let before = inspect(temp.path(), &InspectionLimits::default());
    fs::write(temp.path().join("notes.txt"), "SECRET-UNRELATED-NOTE").unwrap();
    let after = inspect(temp.path(), &InspectionLimits::default());

    assert_eq!(before, after);
}

#[test]
fn input_hash_is_root_independent_and_output_has_no_source_text() {
    let first = materialize_fixture();
    let second = materialize_fixture();
    let a = inspect(first.path(), &InspectionLimits::default());
    let b = inspect(second.path(), &InspectionLimits::default());

    assert_eq!(a, b);
    let json = serde_json::to_string(&a).unwrap();
    assert!(!json.contains(first.path().to_str().unwrap()));
    assert!(!json.contains("Browser-side Amari WASM integration"));
    assert!(!json.contains("AMARI_RUNTIME"));
}

#[cfg(unix)]
#[test]
fn symlinked_typescript_source_is_not_followed() {
    use std::os::unix::fs::symlink;

    let temp = materialize_fixture();
    let outside = TempDir::new().unwrap();
    fs::write(
        outside.path().join("secret.ts"),
        "import { SECRET_EXTERNAL } from '@justinelliottcobb/amari-wasm';",
    )
    .unwrap();
    symlink(
        outside.path().join("secret.ts"),
        temp.path().join("src").join("external.ts"),
    )
    .unwrap();

    let inspection = inspect(temp.path(), &InspectionLimits::default());
    assert!(inspection.warnings.iter().any(|warning| matches!(
        warning,
        TypeScriptInspectionWarning::SymlinkedFile { path }
            if path == "src/external.ts"
    )));
    let json = serde_json::to_string(&inspection).unwrap();
    assert!(!json.contains("SECRET_EXTERNAL"));
    assert!(!json.contains(outside.path().to_str().unwrap()));
}

#[test]
fn aggregate_byte_limit_returns_typed_partial_state() {
    let temp = materialize_fixture();
    let limits = InspectionLimits {
        max_inspection_bytes: 600,
        ..InspectionLimits::default()
    };
    let inspection = inspect(temp.path(), &limits);
    assert!(matches!(
        inspection.state,
        SnapshotState::LimitExceeded {
            limit: InspectionLimit::TotalBytes {
                max: 600,
                observed: 601
            }
        }
    ));
    assert!(inspection.total_bytes <= 600);
}

#[test]
fn invalid_utf8_source_is_content_addressed_without_leaking_bytes() {
    let temp = materialize_fixture();
    fs::write(
        temp.path().join("src").join("invalid.ts"),
        [0xff, 0xfe, 0x41],
    )
    .unwrap();
    let inspection = inspect(temp.path(), &InspectionLimits::default());
    assert!(inspection.warnings.iter().any(|warning| matches!(warning,
        TypeScriptInspectionWarning::InvalidUtf8Source { path, content_hash }
            if path == "src/invalid.ts" && !content_hash.is_empty()
    )));
}

#[cfg(unix)]
#[test]
fn symlinked_declaration_package_directory_is_not_followed() {
    use std::os::unix::fs::symlink;

    let temp = materialize_fixture();
    let package_dir = temp
        .path()
        .join("node_modules/@justinelliottcobb/amari-wasm");
    fs::remove_dir_all(&package_dir).unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(
        outside.path().join("amari_wasm.d.ts"),
        "export class SECRET_EXTERNAL_DECLARATION {}",
    )
    .unwrap();
    symlink(outside.path(), &package_dir).unwrap();

    let inspection = inspect(temp.path(), &InspectionLimits::default());
    assert!(inspection.warnings.iter().any(|warning| matches!(warning,
        TypeScriptInspectionWarning::SymlinkedFile { path } if path == DECLARATION_PATH
    )));
    let json = serde_json::to_string(&inspection).unwrap();
    assert!(!json.contains("SECRET_EXTERNAL_DECLARATION"));
    assert!(!json.contains(outside.path().to_str().unwrap()));
}
