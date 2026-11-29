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
