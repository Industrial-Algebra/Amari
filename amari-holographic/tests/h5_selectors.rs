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
