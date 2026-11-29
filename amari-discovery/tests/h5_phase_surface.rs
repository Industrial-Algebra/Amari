// SPDX-License-Identifier: MIT OR Apache-2.0
use amari_discovery::WasmSurface;

#[test]
fn catalog_advertises_selectors_and_explicit_seed_opt_in() {
    let surface: WasmSurface =
        serde_json::from_str(include_str!("../catalog/generated-wasm.json")).unwrap();
    for (name, methods) in [
        (
            "WasmPhaseSelector",
            &[
                "minAbsPhase",
                "maxAbsPhase",
                "softMinPair",
                "meanPhaseDistance",
                "nearestCodeword",
            ][..],
        ),
        (
            "WasmOpticalCodebook",
            &["getSeed", "registerWithSeed", "enableV1Registration"][..],
        ),
    ] {
        let class = surface
            .classes
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        for method in methods {
            assert!(
                class.methods.iter().any(|m| m.name == *method),
                "missing {name}.{method}"
            );
        }
    }
    assert!(!surface
        .classes
        .iter()
        .any(|c| c.name == "WasmTropicalOpticalAlgebra"));
}
