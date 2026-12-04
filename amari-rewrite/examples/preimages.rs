//! Runnable example: exact, bounded, and approximate preimages.
//!
//! The closure matrix decides authority per TRS class and operation. An
//! exact cell yields an `Exact` certificate. An approximation-only cell
//! yields a witnessed lower bound with `Partial` authority and NO upper
//! bound — a truncated miss is `Unknown`, never `Excluded`.
//!
//! Run with:
//! `cargo run -p amari-rewrite --no-default-features --example preimages`

use std::collections::{BTreeMap, BTreeSet};

use amari_rewrite::language::{
    classify_and_query, classify_system, finite_horizon_preimage, one_step_lower_bound,
    one_step_preimage, saturation_preimage, ApproximationEvent, CertificateAuthority,
    MembershipVerdict, PreimageCapability, PreimageConstruction, PreimageOperation, RankedSymbol,
    TreeAutomaton, TreeAutomatonLimits, TreeState, TreeTransition, TrsClass,
};
use amari_rewrite::relation::RelationLimits;
use amari_rewrite::trs::{Rule, Symbol, Term, TermSystem};
use amari_rewrite::RewriteResult;

fn a() -> Term {
    Term::constant("a")
}

fn f(left: Term, right: Term) -> Term {
    Term::sym("f", [left, right])
}

/// Build an automaton accepting exactly `terms` over {a/0, f/2}: every node
/// occurrence gets a fresh state, so the accepted language is exactly the
/// listed set.
fn accepts_exactly(terms: &[Term]) -> TreeAutomaton {
    let mut transitions: Vec<TreeTransition> = Vec::new();
    let mut finals: Vec<TreeState> = Vec::new();
    let mut counter = 0usize;
    for term in terms {
        let mut states: BTreeMap<Vec<usize>, TreeState> = BTreeMap::new();
        let mut positions = term.positions();
        positions.sort_by_key(|path| std::cmp::Reverse(path.as_slice().len()));
        for position in &positions {
            let subterm = term.subterm(position).expect("positions are valid");
            let Term::Sym(symbol, arguments) = subterm else {
                panic!("accepts_exactly requires ground terms");
            };
            counter += 1;
            let state = TreeState::new(format!("s{counter}"));
            let children: Vec<TreeState> = (0..arguments.len())
                .map(|index| {
                    states
                        .get(position.child(index).as_slice())
                        .cloned()
                        .expect("children evaluate before their parent")
                })
                .collect();
            transitions.push(TreeTransition::new(symbol.clone(), children, state.clone()));
            states.insert(position.as_slice().to_vec(), state);
        }
        finals.push(states.remove(&Vec::new()).expect("the root is evaluated"));
    }
    let mut state_set: BTreeSet<TreeState> = BTreeSet::new();
    for transition in &transitions {
        state_set.insert(transition.parent().clone());
        state_set.extend(transition.children().iter().cloned());
    }
    TreeAutomaton::new(
        vec![
            RankedSymbol::new(Symbol::new("a"), 0),
            RankedSymbol::new(Symbol::new("b"), 0),
            RankedSymbol::new(Symbol::new("c"), 0),
            RankedSymbol::new(Symbol::new("f"), 2),
        ],
        state_set.into_iter().collect(),
        transitions,
        finals,
        TreeAutomatonLimits::default(),
    )
    .expect("fixture automaton is valid")
}

fn main() -> RewriteResult<()> {
    let limits = RelationLimits::default();
    let automaton_limits = TreeAutomatonLimits::default();

    // Ground cell: `a -> f(a, a)` is exact for one-step and saturation.
    let ground = TermSystem::new(vec![Rule::new(a(), f(a(), a()))?]);
    let class = classify_system(&ground)?;
    assert_eq!(class.class(), TrsClass::Ground);
    assert!(matches!(
        class.capability(PreimageOperation::OneStep),
        PreimageCapability::Exact(PreimageConstruction::LeftLinearOneStep)
    ));
    assert!(matches!(
        class.capability(PreimageOperation::Saturation),
        PreimageCapability::Exact(PreimageConstruction::GttSaturation)
    ));

    // One-step preimage of {f(a, a)} is exactly {a}.
    let target = accepts_exactly(&[f(a(), a())]);
    let outcome = one_step_preimage(&ground, &target, &limits, &automaton_limits)?;
    assert_eq!(
        outcome.certificate().authority(),
        &CertificateAuthority::Exact
    );
    assert!(outcome.certificate().is_complete());
    assert!(outcome.automaton().accepts(&a())?);
    assert!(!outcome.automaton().accepts(&f(a(), a()))?);
    println!("exact one-step preimage of {{f(a,a)}} accepts exactly a");

    // The exact saturation preimage is approved for the same class.
    let saturated = saturation_preimage(&ground, &target, &limits, &automaton_limits)?;
    assert_eq!(
        saturated.certificate().authority(),
        &CertificateAuthority::Exact
    );
    assert!(saturated.automaton().accepts(&a())?);
    println!("exact saturation preimage also accepts a");

    // Three-valued membership on the same exact cell.
    let member = classify_and_query(
        &ground,
        &target,
        PreimageOperation::OneStep,
        &a(),
        &limits,
        &automaton_limits,
    )?;
    assert!(matches!(member.verdict(), MembershipVerdict::Proven(_)));
    let non_member = classify_and_query(
        &ground,
        &target,
        PreimageOperation::OneStep,
        &f(a(), a()),
        &limits,
        &automaton_limits,
    )?;
    assert_eq!(non_member.verdict(), &MembershipVerdict::Excluded);
    println!("membership: a is Proven, f(a,a) is Excluded");

    // Reflexive finite horizons on `a -> b -> c`: horizon zero is the
    // identity, horizon one adds b, and horizon two adds a.
    let chain = TermSystem::new(vec![
        Rule::new(Term::constant("a"), Term::constant("b"))?,
        Rule::new(Term::constant("b"), Term::constant("c"))?,
    ]);
    let chain_target = accepts_exactly(&[Term::constant("c")]);
    let h0 = finite_horizon_preimage(&chain, &chain_target, 0, &limits, &automaton_limits)?;
    let h1 = finite_horizon_preimage(&chain, &chain_target, 1, &limits, &automaton_limits)?;
    let h2 = finite_horizon_preimage(&chain, &chain_target, 2, &limits, &automaton_limits)?;
    for outcome in [&h0, &h1, &h2] {
        assert_eq!(
            outcome.certificate().authority(),
            &CertificateAuthority::Exact
        );
    }
    assert!(h0.automaton().accepts(&Term::constant("c"))?);
    assert!(!h0.automaton().accepts(&Term::constant("b"))?);
    assert!(h1.automaton().accepts(&Term::constant("b"))?);
    assert!(h1.automaton().accepts(&Term::constant("c"))?);
    assert!(!h1.automaton().accepts(&Term::constant("a"))?);
    for term in ["a", "b", "c"] {
        assert!(h2.automaton().accepts(&Term::constant(term))?);
    }
    println!("finite horizons: 0={{c}}, 1={{b,c}}, 2={{a,b,c}}");

    // Approximation-only cell: non-left-linear `f(x, x) -> a`. The exact
    // construction is refused; the witnessed lower bound carries Partial
    // authority and an absent upper bound.
    let non_left_linear = TermSystem::new(vec![Rule::new(f(Term::var("x"), Term::var("x")), a())?]);
    let class = classify_system(&non_left_linear)?;
    assert_eq!(class.class(), TrsClass::NonLeftLinear);
    assert!(matches!(
        class.capability(PreimageOperation::OneStep),
        PreimageCapability::ApproximationOnly
    ));
    assert!(one_step_preimage(
        &non_left_linear,
        &accepts_exactly(&[a()]),
        &limits,
        &automaton_limits
    )
    .is_err());

    let approximate = one_step_lower_bound(
        &non_left_linear,
        &accepts_exactly(&[a(), f(a(), a())]),
        &limits,
        &automaton_limits,
    )?;
    assert!(matches!(
        approximate.certificate().authority(),
        CertificateAuthority::Partial { .. }
    ));
    assert!(
        approximate.upper().is_none(),
        "a lower bound has no upper bound"
    );
    assert!(approximate.lower().accepts(&f(a(), a()))?);
    println!(
        "approximation-only cell: {} witnessed terms, upper bound absent",
        approximate.witnesses().len()
    );

    // A truncated miss is Unknown, but truncation does not invalidate a
    // witness retained before the cut.
    let tiny = RelationLimits::new(64, 64, 32, RelationLimits::MAX_OPERATIONS)?;
    let truncated = classify_and_query(
        &non_left_linear,
        &accepts_exactly(&[a(), f(a(), a())]),
        PreimageOperation::OneStep,
        &a(),
        &tiny,
        &automaton_limits,
    )?;
    assert_eq!(truncated.verdict(), &MembershipVerdict::Unknown);
    assert!(matches!(
        truncated.certificate().authority(),
        CertificateAuthority::Partial { .. }
    ));
    assert!(truncated
        .trace()
        .iter()
        .any(|event| matches!(event, ApproximationEvent::EnumerationTruncated { .. })));
    let truncated_witness = classify_and_query(
        &non_left_linear,
        &accepts_exactly(&[a(), f(a(), a())]),
        PreimageOperation::OneStep,
        &f(a(), a()),
        &limits,
        &automaton_limits,
    )?;
    assert!(matches!(
        truncated_witness.verdict(),
        MembershipVerdict::Proven(_)
    ));
    assert!(matches!(
        truncated_witness.certificate().authority(),
        CertificateAuthority::Partial { .. }
    ));
    assert!(truncated_witness
        .trace()
        .iter()
        .any(|event| matches!(event, ApproximationEvent::EnumerationTruncated { .. })));
    println!("truncated miss is Unknown; a retained witness stays Proven");
    Ok(())
}
