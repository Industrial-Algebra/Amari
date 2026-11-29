use amari_holographic::optical::{
    BinaryHologram as H, CodebookConfig, GeometricLeeEncoder, LeeEncoderConfig, OpticalError as E,
    OpticalFieldAlgebra, OpticalRotorField as F, TropicalOpticalAlgebra,
};

#[test]
fn shape_before_index() {
    let mut f = F::identity((2, 2)).unwrap();
    let mut h = H::zeros((2, 2)).unwrap();
    for (x, y) in [(2, 0), (0, 2)] {
        assert_eq!(f.phase_at(x, y), Err(E::OutOfBounds));
        assert_eq!(f.rotor_at(x, y), Err(E::OutOfBounds));
        assert_eq!(f.amplitude_at(x, y), Err(E::OutOfBounds));
        assert_eq!(f.set_pixel(x, y, 0.3, 0.4), Err(E::OutOfBounds));
        assert_eq!(h.get(x, y), Err(E::OutOfBounds));
        assert_eq!(h.set(x, y, true), Err(E::OutOfBounds));
        assert_eq!(h.toggle(x, y), Err(E::OutOfBounds));
    }
    assert_eq!(h.popcount(), 0);
    assert_eq!(f.amplitudes(), &[1.; 4]);
    for shape in [(0, 1), (1, 0), (usize::MAX / 2 + 1, 2)] {
        let err = if shape.0 == 0 || shape.1 == 0 {
            E::EmptyDimension
        } else {
            E::SizeOverflow
        };
        assert_eq!(F::identity(shape).unwrap_err(), err);
        assert_eq!(F::random(shape, 7).unwrap_err(), err);
        assert_eq!(F::new(vec![], vec![], shape).unwrap_err(), err);
        assert_eq!(F::from_phase(vec![], shape).unwrap_err(), err);
        assert_eq!(F::uniform(0., 1., shape).unwrap_err(), err);
        assert_eq!(H::from_bools(&[], shape).unwrap_err(), err);
        assert_eq!(H::from_packed(vec![], shape).unwrap_err(), err);
        assert_eq!(H::zeros(shape).unwrap_err(), err);
        assert_eq!(H::ones(shape).unwrap_err(), err);
        assert_eq!(CodebookConfig::new(shape, 1).unwrap_err(), err);
        assert_eq!(OpticalFieldAlgebra::new(shape).unwrap_err(), err);
        assert_eq!(TropicalOpticalAlgebra::new(shape).unwrap_err(), err);
        assert_eq!(LeeEncoderConfig::new(shape, 0.1).unwrap_err(), err);
        assert_eq!(
            LeeEncoderConfig::with_angle(shape, 0.1, 0.).unwrap_err(),
            err
        );
        assert_eq!(
            GeometricLeeEncoder::with_frequency(shape, 0.1).unwrap_err(),
            err
        );
    }
    assert_eq!(
        F::identity((isize::MAX as usize / 4 + 1, 1)).unwrap_err(),
        E::SizeOverflow
    );
}

#[test]
fn receiver_shape_precedes_shortcuts() {
    let f = F::identity((2, 2)).unwrap();
    let alg = OpticalFieldAlgebra::new((1, 4)).unwrap();
    let t = TropicalOpticalAlgebra::new((1, 4)).unwrap();
    assert_eq!(alg.bind(&f, &f).unwrap_err(), E::ShapeMismatch);
    assert_eq!(t.tropical_sum([&f]).unwrap_err(), E::ShapeMismatch);
    assert_eq!(t.attractor_step(&f, &[]).unwrap_err(), E::ShapeMismatch);
    assert_eq!(
        t.attractor_converge(&alg.identity(), &[f.clone()], 0, 0.)
            .unwrap_err(),
        E::ShapeMismatch
    );
    assert_eq!(
        H::ones((4, 1))
            .unwrap()
            .xor(&H::ones((2, 2)).unwrap())
            .unwrap_err(),
        E::ShapeMismatch
    );
    let f = F::uniform(2., 1., (1, 4)).unwrap();
    assert_eq!(
        t.soft_tropical_add(&f, &f, 200.).unwrap_err(),
        E::Unrepresentable
    );
}

#[test]
fn checked_pixel_and_padding() {
    let mut f = F::uniform(0.7, 0.2, (1, 1)).unwrap();
    let orig = f.rotor_at(0, 0).unwrap();
    for (p, a, e) in [
        (0., -1., E::NegativeAmplitude),
        (f32::NAN, 0., E::NonFinite),
        (0., f32::INFINITY, E::NonFinite),
    ] {
        assert_eq!(f.set_pixel(0, 0, p, a), Err(e));
        assert_eq!(f.rotor_at(0, 0).unwrap(), orig);
    }
    assert_eq!(
        F::new(vec![], vec![1.], (1, 1)).unwrap_err(),
        E::LengthMismatch
    );
    assert_eq!(
        H::from_packed(vec![2], (1, 1)).unwrap_err(),
        E::NonZeroPadding
    );
    assert_eq!(
        H::from_packed(vec![], (1, 1)).unwrap_err(),
        E::LengthMismatch
    );
    let mut mask = H::ones((3, 3)).unwrap();
    mask.invert();
    mask.invert();
    assert_eq!(mask.as_bytes(), &[255, 1]);
}

fn z(f: &F, i: usize) -> (f64, f64) {
    let (s, b, a) = (
        f.scalars()[i] as f64,
        f.bivectors()[i] as f64,
        f.amplitudes()[i] as f64,
    );
    (a * s / s.hypot(b), a * b / s.hypot(b))
}
fn close(a: f64, b: f64, t: f64) {
    assert!((a - b).abs() <= t, "{a} != {b} (abs tolerance {t})");
}
#[test]
fn inverse_is_not_conjugate() {
    let g = OpticalFieldAlgebra::new((1, 1)).unwrap();
    let k = F::uniform(0.2, 0.5, (1, 1)).unwrap();
    let v = F::uniform(0.4, 0.8, (1, 1)).unwrap();
    let t = g.bind(&k, &v).unwrap();
    for (f, a) in [
        (g.unbind(&k, &t).unwrap(), 0.8),
        (g.bind(&g.conjugate(&k).unwrap(), &t).unwrap(), 0.2),
    ] {
        let (r, i) = z(&f, 0);
        close(r, a * 0.4_f64.cos(), 5e-7);
        close(i, a * 0.4_f64.sin(), 5e-7);
    }
    for a in [1e-20, 1e20] {
        let k = F::uniform(0.2, a, (1, 1)).unwrap();
        let inv = g.checked_inverse(&k).unwrap();
        for id in [g.bind(&k, &inv).unwrap(), g.bind(&inv, &k).unwrap()] {
            let (r, i) = z(&id, 0);
            close(r, 1., 5e-7);
            close(i, 0., 5e-7);
        }
    }
    let small = F::uniform(0., f32::from_bits(1), (1, 1)).unwrap();
    assert_eq!(g.checked_inverse(&small).unwrap_err(), E::Unrepresentable);
    assert_eq!(g.bind(&small, &small).unwrap_err(), E::Unrepresentable);
    let k = F::new(vec![0., 0.], vec![1., 0.], (2, 1)).unwrap();
    assert_eq!(
        OpticalFieldAlgebra::new((2, 1))
            .unwrap()
            .checked_inverse(&k)
            .unwrap_err(),
        E::SingularEnvelope
    );
}
#[test]
fn no_scale_cutoff() {
    let g = OpticalFieldAlgebra::new((1, 1)).unwrap();
    for a in [1e-6, 1e10] {
        let f = F::uniform(0., a, (1, 1)).unwrap();
        assert_eq!(g.similarity(&f, &f), Ok(1.));
        close(f.normalized().unwrap().total_energy(), 1., 5e-7);
    }
    let mut f = F::uniform(0.7, 1., (1, 1)).unwrap();
    for _ in 0..28 {
        f = g.bind(&f, &f).unwrap();
        let (s, b, a) = f.rotor_at(0, 0).unwrap();
        close((s as f64).hypot(b as f64), 1., 2e-7);
        assert_eq!(a, 1.);
        assert_eq!(g.similarity(&f, &f), Ok(1.));
    }
    let mut dark = F::uniform(0.7, 0., (1, 1)).unwrap();
    let before = dark.rotor_at(0, 0).unwrap();
    assert_eq!(dark.normalize(), Err(E::ZeroNorm));
    assert_eq!(dark.rotor_at(0, 0).unwrap(), before);
    assert_eq!(g.similarity(&f, &dark), Err(E::ZeroNorm));
}
#[test]
fn signed_coefficient_geometry() {
    let g = OpticalFieldAlgebra::new((2, 1)).unwrap();
    let a = F::new(vec![0.2, 0.7], vec![0.4, 1.7], (2, 1)).unwrap();
    let b = F::new(vec![-0.3, 1.1], vec![3.2, 0.5], (2, 1)).unwrap();
    let expected = (0..2)
        .map(|i| {
            let (x, y) = z(&a, i);
            let (s, t) = z(&b, i);
            x * s + y * t
        })
        .sum::<f64>()
        / ((0.4_f32 as f64).hypot(1.7_f32 as f64) * (3.2_f32 as f64).hypot(0.5));
    close(g.similarity(&a, &b).unwrap() as f64, expected, 5e-7);
    let imag = F::uniform(std::f32::consts::FRAC_PI_2, 1., (2, 1)).unwrap();
    close(g.similarity(&imag, &g.identity()).unwrap() as f64, 0., 5e-7);
    close(
        g.similarity(&imag, &g.conjugate(&imag).unwrap()).unwrap() as f64,
        -1.,
        5e-7,
    );
    let neg = g.scale(&a, -2.).unwrap();
    close(g.similarity(&a, &neg).unwrap() as f64, -1., 5e-7);
    assert_eq!(neg.amplitudes(), &[0.8, 3.4]);
    let tiny = F::uniform(0.2, 1e-11, (2, 1)).unwrap();
    let sum = g.bundle(std::slice::from_ref(&tiny), &[1.]).unwrap();
    close(sum.amplitudes()[0] as f64 / 1e-11, 1., 5e-7);
    let sum = g.bundle(&[a.clone(), a.clone()], &[1., -1.]).unwrap();
    assert_eq!(sum.rotor_at(0, 0).unwrap(), (1., 0., 0.));
    assert_eq!(g.bundle(&[], &[]).unwrap_err(), E::EmptyInput);
    assert_eq!(
        g.bundle(std::slice::from_ref(&a), &[]).unwrap_err(),
        E::LengthMismatch
    );
    assert_eq!(g.bundle(&[a], &[f32::NAN]).unwrap_err(), E::NonFinite);
    let mut opposite = g.identity();
    let sign = g.scale(&opposite, -1.).unwrap();
    assert_eq!(sign.rotor_at(0, 0).unwrap().0, -1.);
    // Restore-free exact opposite directions via signed weighting on two pixels.
    opposite = F::new(vec![0., 0.], vec![0., 1.], (2, 1)).unwrap();
    let other = F::new(vec![0., 0.], vec![1., 0.], (2, 1)).unwrap();
    assert_eq!(
        g.mean_phase(&g.bundle(&[other, opposite], &[1., -1.]).unwrap()),
        Err(E::UndefinedPhase)
    );
}

// Integrate only measured mask bits; there is no optical transfer-function call here.
fn bin(h: &H, k: i32, indices: impl Iterator<Item = usize>, n: usize) -> (f64, f64) {
    let mut c = (0., 0.);
    for (x, i) in indices.enumerate() {
        if (h.as_bytes()[i / 8] >> (i % 8)) & 1 != 0 {
            let (s, b) = (-std::f64::consts::TAU * k as f64 * x as f64 / n as f64).sin_cos();
            c.0 += b / n as f64;
            c.1 += s / n as f64;
        }
    }
    c
}
#[test]
fn lee_bits_signed_dft() {
    let shape = (1024, 1);
    let e = GeometricLeeEncoder::with_frequency(shape, 8. / 1024.).unwrap();
    for (a, p, r, i) in [
        (0., 0, 0., 0.),
        (0.25, 80, 0.0721677012, 0.0278381543),
        (0.50, 176, 0.1526939903, 0.0589005717),
        (0.75, 272, 0.2200703755, 0.0848905114),
        (1., 512, 0.2970106502, 0.1145696504),
    ] {
        let f = F::uniform(0.37, a, shape).unwrap();
        let h = e.encode_amplitude(&f).unwrap();
        assert_eq!(h.popcount(), p);
        for (k, im) in [(8, i), (-8, -i)] {
            let c = bin(&h, k, 0..1024, 1024);
            close(c.0, r, 2e-8);
            close(c.1, im, 2e-8);
        }
        if a == 1. {
            assert_eq!(
                e.encode_amplitude(&F::from_phase(vec![0.37; 1024], shape).unwrap())
                    .unwrap()
                    .as_bytes(),
                h.as_bytes()
            );
        }
    }
    let field = F::uniform(0.37, 2., shape).unwrap();
    let mut prev_dc = 0.;
    for (d, mag) in [
        (0., 0.),
        (0.25, 0.22510168),
        (0.5, 0.10134153115_f64.sqrt()),
        (0.75, 0.22510168),
        (1., 0.),
    ] {
        let widths = vec![d; 1024];
        let h = e.encode_duty(&field, &widths).unwrap();
        let c = bin(&h, 8, 0..1024, 1024);
        let dc = bin(&h, 0, 0..1024, 1024).0;
        assert!(d == 0. || dc > prev_dc);
        prev_dc = dc;
        close(c.0.hypot(c.1), mag, 2e-8);
        if d == 0.5 {
            close(c.0 * c.0 + c.1 * c.1, 0.10134153115, 2e-8);
            close(
                e.ideal_order_power_duty(&widths).unwrap(),
                0.10132118364233778,
                1e-12,
            );
        }
        if d == 0. || d == 1. {
            assert_eq!(e.ideal_order_power_duty(&widths), Ok(0.));
            assert_eq!(h.popcount(), if d == 1. { 1024 } else { 0 });
        }
    }
}
#[test]
fn power_is_mean_local_incident_order_power() {
    let s = (2, 1);
    let e = GeometricLeeEncoder::with_frequency(s, 0.1).unwrap();
    for (a, r) in [(vec![0., 1.], 0.5), (vec![1., 1.], 1.)] {
        let f = F::new(vec![0., 0.], a, s).unwrap();
        close(
            e.ideal_order_power_amplitude(&f).unwrap(),
            r * 0.10132118364233778,
            1e-12,
        );
    }
    let f = F::uniform(0., 2., s).unwrap();
    assert_eq!(e.encode_amplitude(&f).unwrap_err(), E::AmplitudeOutOfRange);
    assert_eq!(
        e.ideal_order_power_amplitude(&f),
        Err(E::AmplitudeOutOfRange)
    );
    for (d, err) in [
        (vec![0.], E::LengthMismatch),
        (vec![0., f32::NAN], E::NonFinite),
        (vec![f32::INFINITY, 1.], E::NonFinite),
        (vec![-0.1, 0.], E::DutyOutOfRange),
        (vec![0., 1.1], E::DutyOutOfRange),
    ] {
        assert_eq!(e.encode_duty(&f, &d).unwrap_err(), err);
        assert_eq!(e.ideal_order_power_duty(&d), Err(err));
    }
    assert_eq!(e.modulate(&f).unwrap().amplitudes(), f.amplitudes());
}

#[test]
fn carrier_edge_collisions() {
    let shape = (1024, 1);
    let field = |p| F::uniform(p, 1., shape).unwrap();
    for k in [0, 8, 512] {
        let e = GeometricLeeEncoder::with_frequency(shape, k as f32 / 1024.).unwrap();
        let pos = e.encode_amplitude(&field(0.37)).unwrap();
        let neg = e.encode_amplitude(&field(-0.37)).unwrap();
        if k == 8 {
            assert_ne!(pos.as_bytes(), neg.as_bytes());
            let p = bin(&pos, k, 0..1024, 1024);
            let n = bin(&neg, k, 0..1024, 1024);
            close(p.0, n.0, 2e-8);
            close(p.1, -n.1, 2e-8);
        } else {
            assert_eq!(pos.as_bytes(), neg.as_bytes());
        }
    }
    let e = GeometricLeeEncoder::with_frequency(shape, 8. / 1024.).unwrap();
    for q in [3, -8, 504] {
        let phases = (0..1024)
            .map(|x| (0.37 + std::f64::consts::TAU * q as f64 * x as f64 / 1024.) as f32)
            .collect();
        let mask = e
            .encode_amplitude(&F::from_phase(phases, shape).unwrap())
            .unwrap();
        let c = bin(&mask, 8 + q, 0..1024, 1024);
        match q {
            3 => close(c.0.hypot(c.1), 0.31831039, 2e-8),
            -8 => assert_eq!(mask.popcount(), 1024),
            504 => {
                assert!(mask.as_bytes().iter().all(|&b| b == 0x55));
                close(c.0, 0.5, 2e-8);
                close(c.1, 0., 2e-8);
            }
            _ => unreachable!(),
        }
    }
    let s = (3, 128);
    let e = GeometricLeeEncoder::new(
        LeeEncoderConfig::with_angle(s, 1. / 128., std::f32::consts::FRAC_PI_2).unwrap(),
    )
    .unwrap();
    let h = e
        .encode_amplitude(&F::uniform(0.37, 1., s).unwrap())
        .unwrap();
    for x in 0..3 {
        for y in 0..128 {
            assert_eq!(h.get(x, y), h.get(0, y));
        }
        let c = bin(&h, 1, (0..128).map(|y| 3 * y + x), 128);
        close(c.0, 0.2970106502, 2e-8);
        close(c.1, 0.1145696504, 2e-8);
    }
}
#[test]
fn checked_carrier_domain() {
    for (f, a, err) in [
        (-0.01, 0., E::InvalidCarrier),
        (0.51, 0., E::InvalidCarrier),
        (f32::NAN, 0., E::NonFinite),
        (0.1, f32::INFINITY, E::NonFinite),
    ] {
        assert_eq!(LeeEncoderConfig::with_angle((1, 1), f, a).unwrap_err(), err);
    }
}
