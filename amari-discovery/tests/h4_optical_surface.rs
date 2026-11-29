// SPDX-License-Identifier: MIT OR Apache-2.0
//! Prevent old amplitude/width and adjoint/inverse semantics from being advertised.
use amari_discovery::WasmSurface;

#[test]
fn optical_catalog_distinguishes_width_and_field_amplitude() {
    let surface: WasmSurface =
        serde_json::from_str(include_str!("../catalog/generated-wasm.json")).unwrap();
    for (class, required, removed) in [
        (
            "WasmGeometricLeeEncoder",
            &[
                "encodeAmplitude",
                "encodeDuty",
                "idealOrderPowerAmplitude",
                "idealOrderPowerDuty",
            ][..],
            &["encode", "theoreticalEfficiency"][..],
        ),
        (
            "WasmOpticalFieldAlgebra",
            &["checkedInverse", "conjugate"][..],
            &["inverse"][..],
        ),
    ] {
        let methods = &surface
            .classes
            .iter()
            .find(|c| c.name == class)
            .unwrap()
            .methods;
        for &name in required {
            assert!(
                methods.iter().any(|m| m.name == name),
                "missing {class}.{name}"
            );
        }
        for &name in removed {
            assert!(
                !methods.iter().any(|m| m.name == name),
                "obsolete {class}.{name}"
            );
        }
    }
}
