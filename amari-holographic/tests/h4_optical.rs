use amari_holographic::optical::{
    BinaryHologram as H, CodebookConfig, GeometricLeeEncoder, LeeEncoderConfig, OpticalError as E,
    OpticalFieldAlgebra, OpticalRotorField as F, PhaseSelector,
};

#[test]
fn selector_numeric_ingress_is_domain_checked() {
    let f = F::identity((1, 1)).unwrap();
    let selector = PhaseSelector::new(f.dimensions()).unwrap();
    // H4 fixture `[NAN, INFINITY, NEG_INFINITY]` was `NonFinite` on the legacy
    // β surface; the selector domain now refuses NaN and negative β (−∞
    // included) and admits +∞ as the explicit hard-minimum limit.
    for value in [f32::NAN, f32::NEG_INFINITY, -1.] {
        assert_eq!(selector.soft_min_pair(&f, &f, value), Err(E::InvalidBeta));
    }
    assert_eq!(selector.soft_min_pair(&f, &f, f32::INFINITY).unwrap(), f);
}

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
        assert_eq!(PhaseSelector::new(shape).unwrap_err(), err);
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
    let s = PhaseSelector::new((1, 4)).unwrap();
    assert_eq!(alg.bind(&f, &f).unwrap_err(), E::ShapeMismatch);
    assert_eq!(s.mean_phase_distance(&f, &f).unwrap_err(), E::ShapeMismatch);
    assert_eq!(
        s.min_abs_phase(std::slice::from_ref(&f)).unwrap_err(),
        E::ShapeMismatch
    );
    // The query's shape is validated before the empty-book shortcut, and
    // every book word is validated before any winner is returned.
    assert_eq!(s.nearest_codeword(&f, &[]).unwrap_err(), E::ShapeMismatch);
    assert_eq!(
        s.nearest_codeword(&alg.identity(), std::slice::from_ref(&f))
            .unwrap_err(),
        E::ShapeMismatch
    );
    // Operand shape also precedes the β domain check.
    assert_eq!(
        s.soft_min_pair(&f, &f, f32::NAN).unwrap_err(),
        E::ShapeMismatch
    );
    assert_eq!(
        H::ones((4, 1))
            .unwrap()
            .xor(&H::ones((2, 2)).unwrap())
            .unwrap_err(),
        E::ShapeMismatch
    );
    // The H4 fixture here was `Unrepresentable` at β=200 on phase 2; the
    // shifted softmin can no longer underflow, so the smooth result stays
    // finite and agrees with the hard selection per component.
    let f = F::uniform(2., 1., (1, 4)).unwrap();
    let hard = s.soft_min_pair(&f, &f, f32::INFINITY).unwrap();
    assert_eq!(hard, f);
    let smooth = s.soft_min_pair(&f, &f, 200.).unwrap();
    close(
        f64::from(smooth.scalars()[0]),
        f64::from(hard.scalars()[0]),
        5e-7,
    );
    close(
        f64::from(smooth.bivectors()[0]),
        f64::from(hard.bivectors()[0]),
        5e-7,
    );
    close(f64::from(smooth.amplitudes()[0]), 1., 5e-7);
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
fn singular_suffix_is_not_hidden_by_reciprocal_overflow() {
    let f = F::new(vec![0.; 2], vec![f32::from_bits(1), 0.], (2, 1)).unwrap();
    assert_eq!(
        OpticalFieldAlgebra::new((2, 1))
            .unwrap()
            .checked_inverse(&f)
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

#[cfg(feature = "serialize")]
mod u5_restore {
    use amari_holographic::optical::{
        BinaryHologram, CodebookConfig, LeeEncoderConfig, OpticalCodebook, OpticalRotorField,
        SymbolId,
    };
    use serde::Deserialize;
    use serde_json::json;

    /// Assert that a raw wire document is refused and that the serde error
    /// carries the expected Rust variant name.
    fn assert_rejected<T>(wire: &str, variant: &str)
    where
        T: for<'de> Deserialize<'de>,
    {
        match serde_json::from_str::<T>(wire) {
            Ok(_) => panic!("restore accepted invalid wire `{wire}`; expected `{variant}`"),
            Err(error) => {
                let message = error.to_string();
                assert!(
                    message.contains(variant),
                    "wire `{wire}` expected a serde error carrying `{variant}`, got `{message}`"
                );
            }
        }
    }

    /// A field value that can hold floats JSON cannot spell (`NaN`, `±∞`).
    /// `serde::de::value` hands them to the real `Deserialize` impl unchanged.
    enum RawValue {
        Shape(usize, usize),
        Float(f32),
        Floats(Vec<f32>),
        Bytes(Vec<u8>),
    }

    impl<'de> serde::de::IntoDeserializer<'de, serde::de::value::Error> for RawValue {
        type Deserializer = RawValueDeserializer;

        fn into_deserializer(self) -> Self::Deserializer {
            RawValueDeserializer(self)
        }
    }

    struct RawValueDeserializer(RawValue);

    impl<'de> serde::Deserializer<'de> for RawValueDeserializer {
        type Error = serde::de::value::Error;

        fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
        where
            V: serde::de::Visitor<'de>,
        {
            use serde::de::value::{F32Deserializer, SeqDeserializer};
            match self.0 {
                RawValue::Shape(width, height) => {
                    SeqDeserializer::<_, Self::Error>::new([width, height].into_iter())
                        .deserialize_any(visitor)
                }
                RawValue::Float(value) => {
                    F32Deserializer::<Self::Error>::new(value).deserialize_any(visitor)
                }
                RawValue::Floats(values) => {
                    SeqDeserializer::<_, Self::Error>::new(values.into_iter())
                        .deserialize_any(visitor)
                }
                RawValue::Bytes(bytes) => SeqDeserializer::<_, Self::Error>::new(bytes.into_iter())
                    .deserialize_any(visitor),
            }
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct newtype_struct seq tuple
            tuple_struct map struct enum identifier ignored_any
        }
    }

    fn decode<'de, T>(fields: Vec<(&'static str, RawValue)>) -> Result<T, serde::de::value::Error>
    where
        T: Deserialize<'de>,
    {
        T::deserialize(serde::de::value::MapDeserializer::<
            _,
            serde::de::value::Error,
        >::new(fields.into_iter()))
    }

    /// Assert a float-capable wire is refused with the expected variant name.
    fn assert_float_rejected<T>(fields: Vec<(&'static str, RawValue)>, variant: &str)
    where
        T: for<'de> Deserialize<'de>,
    {
        match decode::<T>(fields) {
            Ok(_) => panic!("restore accepted invalid non-finite payload; expected `{variant}`"),
            Err(error) => {
                let message = error.to_string();
                assert!(
                    message.contains(variant),
                    "non-finite payload expected `{variant}`, got `{message}`"
                );
            }
        }
    }

    fn field_wire(
        dimensions: (usize, usize),
        scalar: &[f32],
        bivector: &[f32],
        amplitude: &[f32],
    ) -> String {
        json!({
            "dimensions": [dimensions.0, dimensions.1],
            "scalar": scalar,
            "bivector": bivector,
            "amplitude": amplitude,
        })
        .to_string()
    }

    /// Contract-named RED test: the two observed restore replays must be
    /// refused — a 2×2 field with no amplitudes and the one-bit mask whose
    /// unused high tail bits are set (`popcount` 8, not 1).
    #[test]
    fn validated_restore() {
        assert_rejected::<OpticalRotorField>(
            r#"{"dimensions":[2,2],"scalar":[1.0,1.0,1.0,1.0],"bivector":[0.0,0.0,0.0,0.0],"amplitude":[]}"#,
            "LengthMismatch",
        );
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[1,1],"data":[255]}"#, "NonZeroPadding");
    }

    /// Each of the three component vectors is validated independently, both
    /// short and long, against the exact area.
    #[test]
    fn restore_rejects_short_and_long_vectors() {
        for len in [3usize, 5] {
            for component in 0..3 {
                let mut scalar = vec![1.0f32; 4];
                let mut bivector = vec![0.0f32; 4];
                let mut amplitude = vec![1.0f32; 4];
                match component {
                    0 => scalar = vec![1.0f32; len],
                    1 => bivector = vec![0.0f32; len],
                    _ => amplitude = vec![1.0f32; len],
                }
                let wire = field_wire((2, 2), &scalar, &bivector, &amplitude);
                assert_rejected::<OpticalRotorField>(&wire, "LengthMismatch");
            }
        }
    }

    /// Zero axes are never a valid grid, and an overflowing area must not wrap
    /// (including in release builds). Shapes are refused before lengths.
    #[test]
    fn restore_rejects_zero_and_overflowed_shapes() {
        for shape in [(0usize, 2usize), (2, 0), (0, 0)] {
            assert_rejected::<OpticalRotorField>(
                &field_wire(shape, &[], &[], &[]),
                "EmptyDimension",
            );
            assert_rejected::<BinaryHologram>(
                &json!({"dimensions": [shape.0, shape.1], "data": []}).to_string(),
                "EmptyDimension",
            );
        }

        let overflow = usize::MAX / 2 + 1;
        assert_rejected::<OpticalRotorField>(
            &field_wire((overflow, 2), &[], &[], &[]),
            "SizeOverflow",
        );
        assert_rejected::<BinaryHologram>(
            &json!({"dimensions": [overflow, 2], "data": []}).to_string(),
            "SizeOverflow",
        );
    }

    /// Packed length is exactly `ceil(area / 8)`: short and long byte vectors
    /// are length failures, not silently trimmed or padded.
    #[test]
    fn restore_rejects_packed_length() {
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[1,1],"data":[]}"#, "LengthMismatch");
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[1,1],"data":[0,0]}"#, "LengthMismatch");
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[3,3],"data":[129]}"#, "LengthMismatch");
        assert_rejected::<BinaryHologram>(
            r#"{"dimensions":[3,3],"data":[129,1,0]}"#,
            "LengthMismatch",
        );
    }

    /// Unused high bits of the final byte must be zero after decode (and after
    /// `invert`); a stray tail bit is corrupt wire, not a repair candidate.
    #[test]
    fn restore_rejects_nonzero_padding() {
        // 3×3 uses nine bits: bits 9..=15 of byte 1 must be clear.
        assert_rejected::<BinaryHologram>(
            r#"{"dimensions":[3,3],"data":[129,3]}"#,
            "NonZeroPadding",
        );
        assert_rejected::<BinaryHologram>(
            r#"{"dimensions":[3,3],"data":[129,129]}"#,
            "NonZeroPadding",
        );
        // 1×1 uses one bit: bits 1..=7 must be clear.
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[1,1],"data":[128]}"#, "NonZeroPadding");
        assert_rejected::<BinaryHologram>(r#"{"dimensions":[1,1],"data":[2]}"#, "NonZeroPadding");
    }

    /// Envelopes are nonnegative and every stored rotor is unit length within
    /// `2e-7` — including pixels whose envelope is zero.
    #[test]
    fn restore_rejects_envelope_and_rotor() {
        let wire = |scalar: f32, bivector: f32, amplitude: f32| {
            field_wire((1, 1), &[scalar], &[bivector], &[amplitude])
        };

        assert_rejected::<OpticalRotorField>(&wire(0.0, 0.0, 1.0), "InvalidRotor");
        // The rotor invariant does not lapse for a dark pixel.
        assert_rejected::<OpticalRotorField>(&wire(0.0, 0.0, 0.0), "InvalidRotor");
        assert_rejected::<OpticalRotorField>(&wire(2.0, 0.0, 1.0), "InvalidRotor");
        assert_rejected::<OpticalRotorField>(&wire(0.0, 2.0, 1.0), "InvalidRotor");
        // hypot(1, 7e-4) - 1 = 2.45e-7 > 2e-7, so this stored pair is refused.
        assert_rejected::<OpticalRotorField>(&wire(1.0, 7.0e-4, 1.0), "InvalidRotor");

        // Negative envelope is refused even with a unit rotor.
        assert_rejected::<OpticalRotorField>(&wire(1.0, 0.0, -0.5), "NegativeAmplitude");
    }

    /// Non-finite components are `NonFinite` even where a comparison (`NaN <
    /// 0.0`) would not catch them. JSON cannot carry them, so the same
    /// `Deserialize` impl is driven through `serde::de::value`.
    #[test]
    fn restore_rejects_nonfinite() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_float_rejected::<OpticalRotorField>(
                vec![
                    ("dimensions", RawValue::Shape(1, 1)),
                    ("scalar", RawValue::Floats(vec![value])),
                    ("bivector", RawValue::Floats(vec![0.0])),
                    ("amplitude", RawValue::Floats(vec![1.0])),
                ],
                "NonFinite",
            );
            assert_float_rejected::<OpticalRotorField>(
                vec![
                    ("dimensions", RawValue::Shape(1, 1)),
                    ("scalar", RawValue::Floats(vec![1.0])),
                    ("bivector", RawValue::Floats(vec![value])),
                    ("amplitude", RawValue::Floats(vec![1.0])),
                ],
                "NonFinite",
            );
            assert_float_rejected::<OpticalRotorField>(
                vec![
                    ("dimensions", RawValue::Shape(1, 1)),
                    ("scalar", RawValue::Floats(vec![1.0])),
                    ("bivector", RawValue::Floats(vec![0.0])),
                    ("amplitude", RawValue::Floats(vec![value])),
                ],
                "NonFinite",
            );
            // A packed byte stream must be bytes; a float there is a wire
            // error, not a truncating cast.
            assert_float_rejected::<BinaryHologram>(
                vec![
                    ("dimensions", RawValue::Shape(1, 1)),
                    ("data", RawValue::Bytes(vec![])),
                ],
                "LengthMismatch",
            );
        }
    }

    /// Carrier and shape violations are refused on config restore, including a
    /// codebook config read directly, outside any book.
    #[test]
    fn restore_rejects_carrier_and_codebook_config() {
        let encoder_wire = |frequency: f64, angle: f64| {
            json!({
                "dimensions": [2, 2],
                "carrier_frequency": frequency,
                "carrier_angle": angle,
            })
            .to_string()
        };

        // Finite 0≤f≤.5 cycles/pixel and a finite angle define the encoder
        // domain; out-of-range carriers are not repaired.
        assert_rejected::<LeeEncoderConfig>(&encoder_wire(0.6, 0.0), "InvalidCarrier");
        assert_rejected::<LeeEncoderConfig>(&encoder_wire(-0.01, 0.0), "InvalidCarrier");

        let overflow = usize::MAX / 2 + 1;
        assert_rejected::<LeeEncoderConfig>(
            &json!({
                "dimensions": [0, 3],
                "carrier_frequency": 0.25,
                "carrier_angle": 0.0,
            })
            .to_string(),
            "EmptyDimension",
        );
        assert_rejected::<LeeEncoderConfig>(
            &json!({
                "dimensions": [overflow, 2],
                "carrier_frequency": 0.25,
                "carrier_angle": 0.0,
            })
            .to_string(),
            "SizeOverflow",
        );

        assert_float_rejected::<LeeEncoderConfig>(
            vec![
                ("dimensions", RawValue::Shape(2, 2)),
                ("carrier_frequency", RawValue::Float(f32::NAN)),
                ("carrier_angle", RawValue::Float(0.0)),
            ],
            "NonFinite",
        );
        assert_float_rejected::<LeeEncoderConfig>(
            vec![
                ("dimensions", RawValue::Shape(2, 2)),
                ("carrier_frequency", RawValue::Float(0.25)),
                ("carrier_angle", RawValue::Float(f32::INFINITY)),
            ],
            "NonFinite",
        );

        // A codebook config is validated even when read outside a book.
        assert_rejected::<CodebookConfig>(
            r#"{"dimensions":[0,2],"base_seed":7}"#,
            "EmptyDimension",
        );
        assert_rejected::<CodebookConfig>(
            r#"{"dimensions":[2,0],"base_seed":7}"#,
            "EmptyDimension",
        );
        assert_rejected::<CodebookConfig>(
            &json!({"dimensions": [overflow, 2], "base_seed": 7}).to_string(),
            "SizeOverflow",
        );

        // …and when embedded in a restored codebook.
        assert_rejected::<OpticalCodebook>(
            r#"{"config":{"dimensions":[1,0],"base_seed":1},"seeds":[]}"#,
            "EmptyDimension",
        );
        assert_rejected::<OpticalCodebook>(
            &json!({
                "config": {"dimensions": [overflow, 2], "base_seed": 1},
                "seeds": [],
            })
            .to_string(),
            "SizeOverflow",
        );
    }

    /// Valid wire keeps its frozen field names and its accepted coefficients
    /// exactly; nothing is normalized, clipped or repaired on read.
    #[test]
    fn restore_preserves_valid_wire() {
        let wire = r#"{"dimensions":[2,1],"scalar":[0.6,1.0],"bivector":[0.8,0.0000001],"amplitude":[0.5,0.0]}"#;
        let field: OpticalRotorField = serde_json::from_str(wire).unwrap();

        assert_eq!(field.dimensions(), (2, 1));
        assert_eq!(field.scalars(), &[0.6, 1.0]);
        assert_eq!(field.bivectors(), &[0.8, 0.0000001]);
        assert_eq!(field.amplitudes(), &[0.5, 0.0]);

        // Exact field names, no derived or renamed aliases.
        let value = serde_json::to_value(&field).unwrap();
        let object = value.as_object().expect("field wire is a JSON object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["amplitude", "bivector", "dimensions", "scalar"],
            "field wire must keep `dimensions,scalar,bivector,amplitude`"
        );
        assert_eq!(object["dimensions"], json!([2, 1]));

        // Stored coefficients survive serialization exactly.
        let again: OpticalRotorField = serde_json::from_str(&value.to_string()).unwrap();
        assert_eq!(again.scalars(), field.scalars());
        assert_eq!(again.bivectors(), field.bivectors());
        assert_eq!(again.amplitudes(), field.amplitudes());

        // A rotor inside the 2e-7 norm tolerance is accepted, not reprojected.
        let wire =
            r#"{"dimensions":[1,1],"scalar":[1.0],"bivector":[0.0000001],"amplitude":[0.0]}"#;
        let tolerant: OpticalRotorField = serde_json::from_str(wire).unwrap();
        assert_eq!(tolerant.scalars(), &[1.0]);
        assert_eq!(tolerant.bivectors(), &[0.0000001]);
        assert_eq!(tolerant.amplitudes(), &[0.0]);

        // Valid encoder config controls (carrier domain endpoints included).
        let wire = r#"{"dimensions":[2,2],"carrier_frequency":0.5,"carrier_angle":0.0}"#;
        let config: LeeEncoderConfig = serde_json::from_str(wire).unwrap();
        assert_eq!(config.dimensions(), (2, 2));
        assert_eq!(config.carrier_frequency(), 0.5);
        assert_eq!(config.carrier_angle(), 0.0);
    }

    /// Round-trip a non-byte-aligned 3×3 mask with indices 0, 7 and 8 set:
    /// bytes `[0x81, 0x01]`, popcount 3, tail bits preserved on decode.
    #[test]
    fn restore_roundtrips_non_aligned_mask() {
        let mut pattern = [false; 9];
        for index in [0usize, 7, 8] {
            pattern[index] = true;
        }
        let mask = BinaryHologram::from_bools(&pattern, (3, 3)).unwrap();
        assert_eq!(mask.as_bytes(), &[0x81, 0x01]);
        assert_eq!(mask.popcount(), 3);
        assert!(mask.get(0, 0).unwrap());
        assert!(mask.get(1, 2).unwrap());
        assert!(mask.get(2, 2).unwrap());

        let value = serde_json::to_value(&mask).unwrap();
        assert_eq!(value, json!({"dimensions": [3, 3], "data": [129, 1]}));

        let restored: BinaryHologram = serde_json::from_value(value).unwrap();
        assert_eq!(restored, mask);
        assert_eq!(restored.as_bytes(), &[0x81, 0x01]);
        assert_eq!(restored.popcount(), 3);
        assert!(restored.get(0, 0).unwrap());
        assert!(restored.get(1, 2).unwrap());
        assert!(restored.get(2, 2).unwrap());

        // Accepted bytes are preserved exactly, and `invert` keeps padding
        // clean (the contract's "enforce after invert as well").
        let mut toggled = restored.clone();
        toggled.invert();
        toggled.invert();
        assert_eq!(toggled.as_bytes(), &[0x81, 0x01]);
    }

    /// Valid control: an explicit-seed book replays bit-for-bit from its wire.
    /// H5 owns seed versioning, not dimension validation.
    #[test]
    fn restore_explicit_seed_book_replay() {
        let base_seed = 0x5eed_1234_u64;
        let original = CodebookConfig::new((4, 4), base_seed).unwrap();
        let wire = serde_json::to_string(&original).unwrap();
        let restored: CodebookConfig = serde_json::from_str(&wire).unwrap();
        assert_eq!(restored.dimensions(), (4, 4));
        assert_eq!(restored.base_seed(), base_seed);

        let agent: SymbolId = "AGENT".into();
        let action: SymbolId = "ACTION".into();

        let mut direct = OpticalCodebook::new(original).unwrap();
        direct.register_with_seed(agent.clone(), 71);
        direct.register(action.clone()).unwrap();

        let mut replay = OpticalCodebook::new(restored).unwrap();
        replay.register_with_seed(agent.clone(), 71);
        replay.register(action.clone()).unwrap();

        assert_eq!(replay.get_seed(&agent), direct.get_seed(&agent));
        let direct_agent = direct.get(&agent).unwrap().clone();
        let replay_agent = replay.get(&agent).unwrap();
        assert_eq!(replay_agent.dimensions(), (4, 4));
        assert_eq!(replay_agent.scalars(), direct_agent.scalars());
        assert_eq!(replay_agent.bivectors(), direct_agent.bivectors());
        assert_eq!(replay_agent.amplitudes(), direct_agent.amplitudes());

        // The serialized book replays its seeds and regenerates the same fields.
        let book_wire = serde_json::to_string(&direct).unwrap();
        let mut book: OpticalCodebook = serde_json::from_str(&book_wire).unwrap();
        assert_eq!(book.get_seed(&action), direct.get_seed(&action));
        let direct_action = direct.generate(&action).unwrap();
        let book_action = book.get(&action).unwrap();
        assert_eq!(book_action.dimensions(), (4, 4));
        assert_eq!(book_action.scalars(), direct_action.scalars());
        assert_eq!(book_action.bivectors(), direct_action.bivectors());
        assert_eq!(book_action.amplitudes(), direct_action.amplitudes());
    }
}
