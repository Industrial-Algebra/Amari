//! Archived optical audit reproducer, migrated to the H4/H5 checked surfaces.
//!
//! This binary replays the O1/O2/O3/O4/O7/O8/O9 probes from the
//! 2026-11-18 holographic audit against the H4 implementation, and the
//! O5/O6/O10 selector and seed probes against the H5 phase selectors and
//! the versioned v1 seed protocol. Historical `optical.out` is retained as
//! the pre-migration evidence (NaN soft selector, query-insensitive
//! attractor step, native-Hash seed); this source is not that evidence and
//! its output is written outside the repository.
use amari_holographic::optical::*;
use std::f64::consts::TAU;
use OpticalRotorField as F;

fn coef(h: &BinaryHologram, k: usize) -> (f64, f64) {
    let n = h.len() as f64;
    let (mut r, mut i) = (0., 0.);
    for (x, b) in h.to_bools().into_iter().enumerate() {
        if b {
            let p = -TAU * x as f64 * k as f64 / n;
            r += p.cos() / n;
            i += p.sin() / n;
        }
    }
    (r.hypot(i), i.atan2(r))
}
fn f(p: f32, a: f32) -> F {
    F::uniform(p, a, (1, 1)).expect("checked 1x1 field")
}
fn ph(field: &F) -> f32 {
    field.phase_at(0, 0).expect("checked 1x1 index")
}
fn fnv(seed: [u8; 8]) -> u64 {
    seed.into_iter()
        .chain([b'X', 255])
        .fold(0xcbf29ce484222325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        })
}
fn main() {
    let n = 1024;
    let enc = GeometricLeeEncoder::with_frequency((n, 1), 1. / 128.).expect("carrier 8/1024");
    for a in [0., 0.25, 0.5, 0.75, 1.] {
        let v = F::uniform(0.37, a, (n, 1)).expect("checked row");
        let h = enc.encode_amplitude(&v).expect("normalized amplitude");
        let (c, arg) = coef(&h, 8);
        println!(
            "LEE A={a} popcount={} DC={} |C1|={c:.8} arg={arg:.5} sampled={:.8} ideal={:.8}",
            h.popcount(),
            h.fill_factor(),
            c * c,
            enc.ideal_order_power_amplitude(&v).expect("checked row"),
        );
    }
    let over = F::uniform(0.37, 2., (n, 1)).expect("algebra admits envelope 2");
    println!("LEE A=2 rejected={:?}", enc.encode_amplitude(&over).err());
    for k in [8, 512, 0] {
        let e = GeometricLeeEncoder::with_frequency((n, 1), k as f32 / n as f32)
            .expect("in-domain carrier");
        let h = |phase| {
            e.encode_amplitude(&F::uniform(phase, 0.5, (n, 1)).expect("checked row"))
                .expect("half amplitude")
        };
        println!(
            "BAND k={k} +/-phase patterns distance={} bins=({}, {})",
            h(0.37).hamming_distance(&h(-0.37)).expect("same shape"),
            k,
            (n - k) % n
        );
    }
    let alg = OpticalFieldAlgebra::new((1, 1)).expect("checked 1x1 algebra");
    let key = f(0.2, 0.5);
    let val = f(0.4, 0.8);
    let bound = alg.bind(&key, &val).expect("checked bind");
    println!(
        "UNBIND amp={} expected=.8",
        alg.unbind(&key, &bound)
            .expect("certified reciprocal")
            .amplitudes()[0]
    );
    let q = f(std::f32::consts::FRAC_PI_2, 1.);
    println!(
        "SIM conjugate={} reciprocal_self={} tiny={} large={}",
        alg.similarity(&q, &alg.conjugate(&q).expect("checked adjoint"))
            .expect("nonzero"),
        alg.similarity(&q, &alg.checked_inverse(&q).expect("unit reciprocal"))
            .expect("nonzero"),
        alg.similarity(&f(0., 1e-6), &f(0., 1e-6)).expect("nonzero"),
        alg.similarity(&f(0., 1e10), &f(0., 1e10)).expect("nonzero")
    );
    println!(
        "NORM tiny={} big={} bundle_tiny={}",
        f(0., 1e-6).normalized().expect("nonzero").total_energy(),
        f(0., 1e20).normalized().expect("nonzero").total_energy(),
        alg.bundle_uniform(&[f(0., 1e-11)])
            .expect("singleton bundle")
            .amplitudes()[0]
    );
    let raw: Result<F, _> = serde_json::from_value(serde_json::json!({
        "dimensions": [1, 1],
        "scalar": [2.0],
        "bivector": [0.0],
        "amplitude": [1.0],
    }));
    println!(
        "RAW invalid rotor rejected={}",
        raw.expect_err("raw nonunit rotor is invalid")
    );
    let s = PhaseSelector::new((1, 1)).expect("checked 1x1 selector");
    let (a, b, c) = (f(1., 1.), f(2., 1.), f(-2., 1.));
    println!(
        "LAWS tie_ab={} tie_ba={} lhs={} rhs={}",
        ph(&s.min_abs_phase(&[a.clone(), f(-1., 1.)]).expect("checked shape")),
        ph(&s.min_abs_phase(&[f(-1., 1.), a.clone()]).expect("checked shape")),
        ph(&alg
            .bind(&c, &s.min_abs_phase(&[a.clone(), b.clone()]).expect("checked shape"))
            .expect("checked bind")),
        ph(&s
            .min_abs_phase(&[
                alg.bind(&c, &a).expect("checked bind"),
                alg.bind(&c, &b).expect("checked bind"),
            ])
            .expect("checked shape"))
    );
    println!(
        "SOFT {:?}",
        s.soft_min_pair(&a, &b, 200.)
            .map(|field| field.rotor_at(0, 0).expect("checked 1x1 index"))
    );
    println!(
        "ATTR exact 2 -> {:?}",
        s.nearest_codeword(&b, &[a.clone(), b.clone()])
    );
    let grid =
        F::new(vec![0., 1., 2., 3.], vec![0., 1., 2., 3.], (2, 2)).expect("checked 2x2 field");
    println!(
        "INDEX invalid (2,0)={:?} (0,2)={:?} equal_area={:?}",
        grid.rotor_at(2, 0).err(),
        grid.rotor_at(0, 2).err(),
        F::uniform(0., 1., (1, 4))
            .expect("checked 1x4 field")
            .dimensions()
            == grid.dimensions()
    );
    println!(
        "SHAPE zero_axis={:?} empty_dist={:?} reverse_ham={:?}",
        F::identity((0, 1)).err(),
        s.mean_phase_distance(&F::identity((1, 1)).expect("checked 1x1 field"), &grid)
            .err(),
        BinaryHologram::ones((2, 2))
            .expect("checked mask")
            .normalized_hamming_distance(&BinaryHologram::zeros((1, 1)).expect("checked mask"))
            .err()
    );
    let mut j = serde_json::to_value(&grid).expect("serializable field");
    j["amplitude"] = serde_json::json!([]);
    let field: Result<F, _> = serde_json::from_value(j);
    let hologram: Result<BinaryHologram, _> =
        serde_json::from_str(r#"{"dimensions":[1,1],"data":[255]}"#);
    println!(
        "SERDE rejected: field={} hologram={}",
        field.expect_err("zero-length amplitude"),
        hologram.expect_err("nonzero high padding")
    );
    let seed = 0x0102030405060708u64;
    let mut cb = OpticalCodebook::new(CodebookConfig::new((2, 2), seed).expect("checked config"))
        .expect("checked codebook");
    let id = SymbolId::new("X");
    cb.register(id.clone()).expect("v1 derivation");
    println!(
        "SEED v1={:x} LE={:x} BE={:x}",
        cb.get_seed(&id).expect("registered seed"),
        fnv(seed.to_le_bytes()),
        fnv(seed.to_be_bytes())
    );
    let restored: OpticalCodebook =
        serde_json::from_str(&serde_json::to_string(&cb).expect("serializable book"))
            .expect("valid wire book");
    println!(
        "CHECKPOINT same={}",
        cb.get(&id) == restored.generate(&id).as_ref()
    );
    let mut repeated = f(0.7, 1.);
    for _ in 0..28 {
        repeated = alg.bind(&repeated, &repeated).expect("checked self-bind");
    }
    println!(
        "DRIFT norm={} sim={}",
        repeated.scalars()[0].hypot(repeated.bivectors()[0]),
        alg.similarity(&repeated, &repeated).expect("nonzero")
    );
    for q in [3i32, -8, 504] {
        let phases = (0..n)
            .map(|x| (0.37 + TAU * (q as f64) * (x as f64) / n as f64) as f32)
            .collect();
        let h = enc
            .encode_amplitude(&F::new(phases, vec![1.; n], (n, 1)).expect("checked row"))
            .expect("normalized amplitude");
        let k = (8 + q) as usize;
        println!(
            "RAMP q={q} k={k} fill={} |Ck|={:.8}",
            h.fill_factor(),
            coef(&h, k).0
        );
    }
    if !cfg!(debug_assertions) {
        let d = (usize::MAX / 2 + 1, 2);
        println!(
            "PRODUCT field={:?} holo={:?} dims={d:?}",
            F::identity(d).err(),
            BinaryHologram::zeros(d).err()
        );
    }
}
