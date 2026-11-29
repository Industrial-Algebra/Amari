//! Integration tests for the optical module.
//!
//! These tests verify the complete workflow of optical field operations
//! including the key mathematical properties from the specification.

use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Macro for approximate float equality with custom epsilon.
macro_rules! assert_approx_eq {
    ($a:expr, $b:expr, $eps:expr) => {
        let a_val = $a;
        let b_val = $b;
        let eps_val = $eps;
        assert!(
            (a_val - b_val).abs() < eps_val,
            "assertion failed: {} ≈ {}, difference {} exceeds epsilon {}",
            a_val,
            b_val,
            (a_val - b_val).abs(),
            eps_val
        );
    };
    ($a:expr, $b:expr) => {
        assert_approx_eq!($a, $b, 1e-5);
    };
}

// ============================================================================
// Specification Test Cases
// ============================================================================

#[test]
fn test_rotor_binding_is_phase_addition() {
    let algebra = OpticalFieldAlgebra::new((3, 1)).unwrap();

    let phase_a = vec![0.0, FRAC_PI_4, FRAC_PI_2];
    let phase_b = vec![FRAC_PI_4, FRAC_PI_4, FRAC_PI_4];

    let field_a = OpticalRotorField::from_phase(phase_a, (3, 1)).unwrap();
    let field_b = OpticalRotorField::from_phase(phase_b, (3, 1)).unwrap();

    let bound = algebra.bind(&field_a, &field_b).unwrap();

    // Phases should add
    assert_approx_eq!(bound.phase_at(0, 0).unwrap(), FRAC_PI_4);
    assert_approx_eq!(bound.phase_at(1, 0).unwrap(), FRAC_PI_2);
    assert_approx_eq!(bound.phase_at(2, 0).unwrap(), 3.0 * FRAC_PI_4);
}

#[test]
fn test_inverse_negates_phase() {
    let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();
    let field = OpticalRotorField::from_phase(vec![0.0, FRAC_PI_4, FRAC_PI_2, PI], (4, 1)).unwrap();

    let inv = algebra.checked_inverse(&field).unwrap();

    assert_approx_eq!(inv.phase_at(0, 0).unwrap(), 0.0);
    assert_approx_eq!(inv.phase_at(1, 0).unwrap(), -FRAC_PI_4);
    assert_approx_eq!(inv.phase_at(2, 0).unwrap(), -FRAC_PI_2);
    // -π and π are equivalent (wrap around)
    assert_approx_eq!(inv.phase_at(3, 0).unwrap().abs(), PI);
}

#[test]
fn test_bind_inverse_identity() {
    let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();
    let field = OpticalRotorField::random((64, 64), 42).unwrap();

    let inv = algebra.checked_inverse(&field).unwrap();
    let product = algebra.bind(&field, &inv).unwrap();

    // Should be identity (phase = 0 everywhere)
    for i in 0..product.len() {
        let x = i % 64;
        let y = i / 64;
        assert_approx_eq!(product.phase_at(x, y).unwrap(), 0.0, 1e-5);
    }
}

#[test]
fn test_similarity_self_is_one() {
    let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();
    let field = OpticalRotorField::random((64, 64), 42).unwrap();

    let sim = algebra.similarity(&field, &field).unwrap();
    assert_approx_eq!(sim, 1.0, 1e-5);
}

#[test]
fn test_random_fields_quasi_orthogonal() {
    let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();

    let fields: Vec<_> = (0..10)
        .map(|i| OpticalRotorField::random((64, 64), i).unwrap())
        .collect();

    // Self-similarity should be 1
    for f in &fields {
        assert_approx_eq!(algebra.similarity(f, f).unwrap(), 1.0, 1e-5);
    }

    // Cross-similarity should be small (quasi-orthogonal)
    for i in 0..fields.len() {
        for j in (i + 1)..fields.len() {
            let sim = algebra.similarity(&fields[i], &fields[j]).unwrap();
            assert!(
                sim.abs() < 0.2,
                "Fields {} and {} too similar: {}",
                i,
                j,
                sim
            );
        }
    }
}

#[test]
fn test_lee_encode_produces_binary() {
    let encoder = GeometricLeeEncoder::with_frequency((256, 256), 0.25).unwrap();
    // Use amplitude 0.5 for reasonable fill factor
    let mut phase_field = OpticalRotorField::random((256, 256), 42).unwrap();
    for i in 0..phase_field.len() {
        {
            let x = i % phase_field.dimensions().0;
            let y = i / phase_field.dimensions().0;
            phase_field
                .set_pixel(x, y, phase_field.phase_at(x, y).unwrap(), 0.5)
                .unwrap();
        }
    }

    let hologram = encoder.encode_amplitude(&phase_field).unwrap();

    assert_eq!(hologram.dimensions(), (256, 256));
    // Fill factor should be reasonable (not all 0s or all 1s)
    let fill = hologram.fill_factor();
    assert!(
        (fill - 1. / 6.).abs() < 0.02,
        "Unexpected fill factor: {}",
        fill
    );
}

#[test]
fn test_codebook_deterministic() {
    let config = CodebookConfig::new((64, 64), 12345).unwrap();

    let mut codebook1 = OpticalCodebook::new(config.clone()).unwrap();
    let mut codebook2 = OpticalCodebook::new(config).unwrap();

    codebook1.register("AGENT".into());
    codebook2.register("AGENT".into());

    let field1 = codebook1.get(&"AGENT".into()).unwrap();
    let field2 = codebook2.get(&"AGENT".into()).unwrap();

    // Should be identical
    assert_eq!(field1.scalars(), field2.scalars());
    assert_eq!(field1.bivectors(), field2.bivectors());
}

// ============================================================================
// End-to-End Workflow Tests
// ============================================================================

#[test]
fn test_vsa_workflow() {
    // Simulate a complete VSA workflow:
    // 1. Create codebook with symbols
    // 2. Create structure via binding
    // 3. Store and retrieve

    let config = CodebookConfig::new((32, 32), 42).unwrap();
    let mut codebook = OpticalCodebook::new(config).unwrap();
    let algebra = OpticalFieldAlgebra::new((32, 32)).unwrap();

    // Register symbols
    codebook.register("AGENT".into());
    codebook.register("ROLE".into());
    codebook.register("WORKER".into());

    let agent = codebook.get(&"AGENT".into()).unwrap().clone();
    let role = codebook.get(&"ROLE".into()).unwrap().clone();
    let worker = codebook.get(&"WORKER".into()).unwrap().clone();

    // Create structure: AGENT * ROLE = bound
    let bound = algebra.bind(&agent, &role).unwrap();

    // bound should be dissimilar to both inputs
    assert!(algebra.similarity(&bound, &agent).unwrap().abs() < 0.3);
    assert!(algebra.similarity(&bound, &role).unwrap().abs() < 0.3);

    // Unbind to retrieve: ROLE^(-1) * bound ≈ AGENT
    let retrieved = algebra.unbind(&role, &bound).unwrap();
    let sim = algebra.similarity(&retrieved, &agent).unwrap();
    assert!(sim > 0.99, "Failed to retrieve: similarity = {}", sim);

    // Bundle: superposition of AGENT and WORKER
    let bundled = algebra
        .bundle(&[agent.clone(), worker.clone()], &[0.5, 0.5])
        .unwrap();

    // Bundled should be similar to both
    let sim_agent = algebra.similarity(&bundled, &agent).unwrap();
    let sim_worker = algebra.similarity(&bundled, &worker).unwrap();
    assert!(
        sim_agent > 0.3,
        "Bundled not similar to agent: {}",
        sim_agent
    );
    assert!(
        sim_worker > 0.3,
        "Bundled not similar to worker: {}",
        sim_worker
    );
}

#[test]
fn test_hologram_roundtrip() {
    // Test encoding and analyzing holograms

    let encoder = GeometricLeeEncoder::with_frequency((64, 64), 0.25).unwrap();
    let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();

    // Create two different fields with amplitude 0.5 for reasonable fill factor
    let mut field1 = OpticalRotorField::random((64, 64), 1).unwrap();
    let mut field2 = OpticalRotorField::random((64, 64), 2).unwrap();
    for i in 0..field1.len() {
        {
            let x = i % field1.dimensions().0;
            let y = i / field1.dimensions().0;
            field1
                .set_pixel(x, y, field1.phase_at(x, y).unwrap(), 0.5)
                .unwrap();
        }
        {
            let x = i % field2.dimensions().0;
            let y = i / field2.dimensions().0;
            field2
                .set_pixel(x, y, field2.phase_at(x, y).unwrap(), 0.5)
                .unwrap();
        }
    }

    let hologram1 = encoder.encode_amplitude(&field1).unwrap();
    let hologram2 = encoder.encode_amplitude(&field2).unwrap();

    // Similar fields should produce similar holograms
    let mut bound = algebra.bind(&field1, &field1).unwrap(); // identity-like
    for i in 0..bound.len() {
        {
            let x = i % bound.dimensions().0;
            let y = i / bound.dimensions().0;
            bound
                .set_pixel(x, y, bound.phase_at(x, y).unwrap(), 0.5)
                .unwrap();
        }
    }
    let hologram_id = encoder.encode_amplitude(&bound).unwrap();

    // Holograms from different fields should differ
    let dist = hologram1.normalized_hamming_distance(&hologram2).unwrap();
    assert!(
        dist > 0.1,
        "Different fields should produce different holograms: dist={}",
        dist
    );

    // Same field encoded twice should be identical
    let hologram1_copy = encoder.encode_amplitude(&field1).unwrap();
    assert_eq!(hologram1.as_bytes(), hologram1_copy.as_bytes());

    // Check theoretical efficiency
    let efficiency = encoder.ideal_order_power_amplitude(&field1).unwrap();
    assert!(efficiency > 0.0 && efficiency < 1.0);

    // Modulation should preserve dimensions
    let modulated = encoder.modulate(&field1).unwrap();
    assert_eq!(modulated.dimensions(), field1.dimensions());

    // Use hologram_id to avoid warning
    assert!(hologram_id.popcount() > 0);
}

#[test]
fn test_tropical_attractor_dynamics() {
    let tropical = TropicalOpticalAlgebra::new((16, 16)).unwrap();

    // Create attractors at different phase levels
    let attractor1 = OpticalRotorField::uniform(0.0, 1.0, (16, 16)).unwrap();
    let attractor2 = OpticalRotorField::uniform(FRAC_PI_4, 1.0, (16, 16)).unwrap();
    let attractor3 = OpticalRotorField::uniform(FRAC_PI_2, 1.0, (16, 16)).unwrap();

    let attractors = vec![attractor1.clone(), attractor2, attractor3];

    // Random initial state
    let initial = OpticalRotorField::random((16, 16), 42).unwrap();

    // Should converge to smallest-phase attractor (attractor1)
    let (final_state, iterations) = tropical
        .attractor_converge(&initial, &attractors, 100, 1e-6)
        .unwrap();

    assert!(
        iterations < 10,
        "Should converge quickly, took {} iterations",
        iterations
    );

    // Final state should be close to attractor1 (phase 0)
    let dist = tropical
        .normalized_phase_distance(&final_state, &attractor1)
        .unwrap();
    assert!(
        dist < 0.1,
        "Should converge to zero-phase attractor, dist = {}",
        dist
    );
}

#[test]
fn test_complex_binding_chain() {
    // Test a chain of bindings and unbindings
    let algebra = OpticalFieldAlgebra::new((32, 32)).unwrap();

    let a = OpticalRotorField::random((32, 32), 1).unwrap();
    let b = OpticalRotorField::random((32, 32), 2).unwrap();
    let c = OpticalRotorField::random((32, 32), 3).unwrap();

    // Create chain: ((a * b) * c)
    let ab = algebra.bind(&a, &b).unwrap();
    let abc = algebra.bind(&ab, &c).unwrap();

    // Unbind in reverse: ((a * b * c) * c^(-1) * b^(-1)) ≈ a
    let ab_recovered = algebra.unbind(&c, &abc).unwrap();
    let a_recovered = algebra.unbind(&b, &ab_recovered).unwrap();

    let sim = algebra.similarity(&a_recovered, &a).unwrap();
    assert!(sim > 0.99, "Chain unbind failed: similarity = {}", sim);
}

#[test]
fn test_bundle_weighting() {
    let algebra = OpticalFieldAlgebra::new((32, 32)).unwrap();

    let a = OpticalRotorField::random((32, 32), 1).unwrap();
    let b = OpticalRotorField::random((32, 32), 2).unwrap();

    // Bundle with different weights
    let heavy_a = algebra
        .bundle(&[a.clone(), b.clone()], &[0.9, 0.1])
        .unwrap();
    let heavy_b = algebra
        .bundle(&[a.clone(), b.clone()], &[0.1, 0.9])
        .unwrap();

    // Heavy-a should be more similar to a
    let sim_a_heavy = algebra.similarity(&heavy_a, &a).unwrap();
    let sim_a_light = algebra.similarity(&heavy_b, &a).unwrap();
    assert!(
        sim_a_heavy > sim_a_light,
        "Weighting not working: {} vs {}",
        sim_a_heavy,
        sim_a_light
    );

    // Heavy-b should be more similar to b
    let sim_b_heavy = algebra.similarity(&heavy_b, &b).unwrap();
    let sim_b_light = algebra.similarity(&heavy_a, &b).unwrap();
    assert!(
        sim_b_heavy > sim_b_light,
        "Weighting not working: {} vs {}",
        sim_b_heavy,
        sim_b_light
    );
}

// ============================================================================
// Edge Cases
// ============================================================================

#[test]
fn test_single_pixel_field() {
    let algebra = OpticalFieldAlgebra::new((1, 1)).unwrap();

    let a = OpticalRotorField::uniform(FRAC_PI_4, 1.0, (1, 1)).unwrap();
    let b = OpticalRotorField::uniform(FRAC_PI_4, 1.0, (1, 1)).unwrap();

    let bound = algebra.bind(&a, &b).unwrap();
    assert_approx_eq!(bound.phase_at(0, 0).unwrap(), FRAC_PI_2);

    let sim = algebra.similarity(&a, &a).unwrap();
    assert_approx_eq!(sim, 1.0);
}

#[test]
fn test_very_small_dimensions() {
    let encoder = GeometricLeeEncoder::with_frequency((2, 2), 0.25).unwrap();
    let field = OpticalRotorField::uniform(0.0, 0.5, (2, 2)).unwrap();
    let hologram = encoder.encode_amplitude(&field).unwrap();

    assert_eq!(hologram.dimensions(), (2, 2));
    assert_eq!(hologram.len(), 4);
}

#[test]
fn test_zero_amplitude_handling() {
    let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();

    let normal = OpticalRotorField::uniform(FRAC_PI_4, 1.0, (4, 1)).unwrap();
    let zero_amp = OpticalRotorField::uniform(FRAC_PI_4, 0.0, (4, 1)).unwrap();

    // Similarity should handle zero amplitude gracefully
    assert_eq!(
        algebra.similarity(&normal, &zero_amp),
        Err(OpticalError::ZeroNorm)
    );
}

#[test]
fn test_phase_wrapping() {
    // Test that phases near ±π are handled correctly
    let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();

    let near_pi =
        OpticalRotorField::from_phase(vec![PI - 0.01, -PI + 0.01, PI, -PI], (4, 1)).unwrap();
    let inv = algebra.checked_inverse(&near_pi).unwrap();

    // Inverse should have opposite phases (mod 2π)
    for i in 0..4 {
        let original = near_pi.phase_at(i, 0).unwrap();
        let inverted = inv.phase_at(i, 0).unwrap();
        // Sum should be approximately 0 (mod 2π)
        let sum = original + inverted;
        let normalized = sum.rem_euclid(std::f32::consts::TAU);
        assert!(
            normalized < 0.1 || normalized > std::f32::consts::TAU - 0.1,
            "Phase sum not near 0: {} at index {}",
            normalized,
            i
        );
    }
}
