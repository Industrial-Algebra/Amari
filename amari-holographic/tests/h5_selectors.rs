use amari_holographic::optical::{
    OpticalError as E, OpticalFieldAlgebra, OpticalRotorField as F, PhaseSelector,
};

fn one(p: f32, a: f32) -> F {
    F::uniform(p, a, (1, 1)).unwrap()
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() <= 5e-7, "{x} != {y}");
}

#[test]
fn soft_min_extremes() {
    let s = PhaseSelector::new((1, 1)).unwrap();
    let (a, b) = (one(1., 1.), one(2., 1.));
    for (beta, re, im, amp) in [
        (1., 0.28307351404, 0.85971232453, 0.90511650924),
        (200., 1f64.cos(), 1f64.sin(), 1.),
    ] {
        let z = s.soft_min_pair(&a, &b, beta).unwrap();
        let (x, y, r) = z.rotor_at(0, 0).unwrap();
        close(f64::from(x) * f64::from(r), re);
        close(f64::from(y) * f64::from(r), im);
        close(r.into(), amp);
        close(f64::from(x).hypot(y.into()), 1.);
    }
    // Give b zero envelope: the amplitude now directly measures w_a.
    close(
        s.soft_min_pair(&a, &one(2., 0.), 1.).unwrap().amplitudes()[0].into(),
        0.73105857863,
    );
    let neg = one(-1., 1.);
    let tied = s.soft_min_pair(&a, &neg, f32::MAX).unwrap();
    close(tied.amplitudes()[0].into(), 1f64.cos());
    assert_eq!(s.soft_min_pair(&neg, &a, f32::INFINITY).unwrap(), neg);
    for invalid in [-1., f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(s.soft_min_pair(&a, &b, invalid), Err(E::InvalidBeta));
    }
    assert_eq!(
        s.soft_min_pair(&a, &F::identity((2, 1)).unwrap(), f32::INFINITY),
        Err(E::ShapeMismatch)
    );
}

#[cfg(feature = "serialize")]
#[test]
fn exact_cancellation_has_canonical_direction() {
    let minus: F = serde_json::from_str(
        r#"{"scalar":[-1],"bivector":[0],"amplitude":[1],"dimensions":[1,1]}"#,
    )
    .unwrap();
    let s = PhaseSelector::new((1, 1)).unwrap();
    assert_eq!(
        s.soft_min_pair(&one(0., 1.), &minus, 0.)
            .unwrap()
            .rotor_at(0, 0)
            .unwrap(),
        (1., 0., 0.)
    );
}

#[test]
fn query_changes_winner() {
    let s = PhaseSelector::new((1, 1)).unwrap();
    let book = [one(1., 0.), one(2., 1.)];
    for index in [1, 0] {
        let m = s.nearest_codeword(&book[index], &book).unwrap();
        assert_eq!((m.index, m.mean_distance), (index, 0.));
    }
    let a = &book[1];
    assert_eq!(
        s.nearest_codeword(a, &[a.clone(), a.clone()])
            .unwrap()
            .index,
        0
    );
    close(
        s.mean_phase_distance(
            &one(std::f32::consts::PI - 0.01, 1.),
            &one(-std::f32::consts::PI + 0.01, 1.),
        )
        .unwrap(),
        0.02,
    );
    assert_eq!(s.nearest_codeword(a, &[]).unwrap_err(), E::EmptyInput);
    assert_eq!(
        s.nearest_codeword(a, &[a.clone(), F::identity((1, 2)).unwrap()])
            .unwrap_err(),
        E::ShapeMismatch
    );
}

#[test]
fn nearest_is_a_book_entry() {
    let s = PhaseSelector::new((2, 1)).unwrap();
    let q = F::identity(s.dimensions()).unwrap();
    let book = [[0., 2.], [1., 0.]].map(|p| F::from_phase(p.into(), s.dimensions()).unwrap());
    close(s.mean_phase_distance(&q, &book[0]).unwrap(), 1.);
    let m = s.nearest_codeword(&q, &book).unwrap();
    assert_eq!(m.index, 1);
    close(m.mean_distance, 0.5);
}

#[test]
fn rotation_does_not_distribute() {
    let s = PhaseSelector::new((1, 1)).unwrap();
    let g = OpticalFieldAlgebra::new(s.dimensions()).unwrap();
    let (a, b, c) = (one(1., 1.), one(2., 1.), one(-2., 1.));
    let rotated = [g.bind(&c, &a).unwrap(), g.bind(&c, &b).unwrap()];
    let lhs = g.bind(&c, &s.min_abs_phase(&[a, b]).unwrap()).unwrap();
    close(lhs.phase_at(0, 0).unwrap().into(), -1.);
    close(
        s.min_abs_phase(&rotated)
            .unwrap()
            .phase_at(0, 0)
            .unwrap()
            .into(),
        0.,
    );
}

#[test]
fn exact_ties_copy_first_even_when_dark() {
    let s = PhaseSelector::new((1, 1)).unwrap();
    let (a, b) = (one(1., 0.), one(-1., 3.));
    for pair in [[a.clone(), b.clone()], [b, a]] {
        assert_eq!(s.min_abs_phase(&pair).unwrap(), pair[0]);
        assert_eq!(s.max_abs_phase(&pair).unwrap(), pair[0]);
        assert_eq!(s.min_abs_phase(&pair[..1]).unwrap(), pair[0]);
    }
}

#[test]
fn hard_selection_is_pixelwise_and_checks_both_axes() {
    let shape = (2, 1);
    let s = PhaseSelector::new(shape).unwrap();
    let make = |p, a| F::new(p, a, shape).unwrap();
    let a = make(vec![1., 2.], vec![3., 4.]);
    let b = make(vec![2., -1.], vec![5., 6.]);
    let pair = [a, b];
    assert_eq!(
        s.min_abs_phase(&pair).unwrap(),
        make(vec![1., -1.], vec![3., 6.])
    );
    assert_eq!(
        s.max_abs_phase(&pair).unwrap(),
        make(vec![2., 2.], vec![5., 4.])
    );
    for select in [PhaseSelector::min_abs_phase, PhaseSelector::max_abs_phase] {
        assert_eq!(select(&s, &[]), Err(E::EmptyInput));
        let bad = F::identity((1, 2)).unwrap();
        assert_eq!(
            select(&s, std::slice::from_ref(&bad)),
            Err(E::ShapeMismatch)
        );
        assert_eq!(
            select(&s, &[F::identity(shape).unwrap(), bad]),
            Err(E::ShapeMismatch)
        );
    }
    assert_eq!(PhaseSelector::new((0, 1)).unwrap_err(), E::EmptyDimension);
}
