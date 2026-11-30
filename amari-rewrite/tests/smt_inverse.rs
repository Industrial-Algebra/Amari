// SPDX-License-Identifier: MIT OR Apache-2.0

//! Contract tests for solver-backed relation and residual obligations
//! (0.25, Task 51).
//!
//! The tests are grouped by implementation unit: core-verdict
//! classification and relation identity, the metered shared-namespace
//! constraint encoder, the constraint obligation, and the residual
//! round-trip obligation.
//!
//! Core normalization stays the exact authority. A core verdict is
//! reported as a core verdict with no solver, a solver refutation is a
//! separate value that never redefines a core verdict, and `unknown` is
//! never satisfiable, never refuted, and never a proof.

#![cfg(feature = "smt")]

use amari_rewrite::relation::{
    ConstraintOutcome, ConstraintSet, LogicVar, RelationLimits, TermConstraint,
};
use amari_rewrite::smt::{
    classify_constraint_outcome, relation_hash, ConstraintClass, ConstraintEvidence,
    ConstraintVerdict, RankedSymbol, Signature, UnknownReason,
};
use amari_rewrite::trs::{Substitution, Term, TermSystem};

// ---- shared fixtures ----------------------------------------------------

fn ranked(name: &str, arity: usize) -> RankedSymbol {
    RankedSymbol::new(name, arity)
}

fn signature(entries: &[(&str, usize)]) -> Signature {
    let symbols = entries
        .iter()
        .map(|(name, arity)| ranked(name, *arity))
        .collect();
    Signature::new(symbols).expect("valid signature")
}

fn sym(name: &str, args: &[Term]) -> Term {
    Term::sym(name, args.iter().cloned())
}

fn var(name: &str) -> Term {
    Term::var(name)
}

fn set(constraints: Vec<TermConstraint>) -> ConstraintSet {
    let mut set = ConstraintSet::new();
    for constraint in constraints {
        set.insert(constraint);
    }
    set
}

fn hole(scope: u32, index: u32) -> LogicVar {
    LogicVar::new(scope, index)
}

fn system(rules: Vec<amari_rewrite::trs::Rule>) -> TermSystem {
    TermSystem::new(rules)
}

/// Core normalization of an admitted set, requiring a satisfiable
/// outcome: the residual vector is exactly what an obligation sees.
fn normalized(set: &ConstraintSet) -> Vec<TermConstraint> {
    match set
        .normalize(&RelationLimits::default())
        .expect("metered normalization")
    {
        ConstraintOutcome::Satisfiable { residuals, .. } => residuals,
        other => panic!("expected a satisfiable normalization, got {other:?}"),
    }
}

// ---- U1: errors, core-verdict classification, relation identity --------

#[test]
fn constraint_outcome_classification_is_total_and_distinguishes_core_verdicts() {
    assert_eq!(
        classify_constraint_outcome(&ConstraintOutcome::Unsatisfiable),
        ConstraintClass::CoreUnsatisfiable
    );
    assert_eq!(
        classify_constraint_outcome(&ConstraintOutcome::UnsupportedTheory),
        ConstraintClass::CoreUnsupportedTheory
    );

    let satisfiable = ConstraintOutcome::Satisfiable {
        substitution: Substitution::new(),
        residuals: vec![
            TermConstraint::NotEqual(sym("a", &[]), var("x")),
            TermConstraint::NotEqual(sym("c", &[]), var("y")),
        ],
    };
    assert_eq!(
        classify_constraint_outcome(&satisfiable),
        ConstraintClass::Obligation { residual_count: 2 }
    );

    let empty = ConstraintOutcome::Satisfiable {
        substitution: Substitution::new(),
        residuals: Vec::new(),
    };
    assert_eq!(
        classify_constraint_outcome(&empty),
        ConstraintClass::Obligation { residual_count: 0 }
    );

    // Core verdicts are distinct from each other and from any obligation.
    assert_ne!(
        ConstraintClass::CoreUnsatisfiable,
        ConstraintClass::CoreUnsupportedTheory
    );
    for count in [0usize, 1, 2] {
        let obligation = ConstraintClass::Obligation {
            residual_count: count,
        };
        assert_ne!(ConstraintClass::CoreUnsatisfiable, obligation);
        assert_ne!(ConstraintClass::CoreUnsupportedTheory, obligation);
    }
}

#[test]
fn relation_hash_is_canonical_over_the_normalized_residual_set() {
    // Insertion order is not part of the identity: normalization sorts
    // residuals canonically, so both orders reach the same residual vector.
    let forward = set(vec![
        TermConstraint::NotEqual(var("x"), sym("a", &[])),
        TermConstraint::NotEqual(var("x"), sym("b", &[])),
    ]);
    let reverse = set(vec![
        TermConstraint::NotEqual(var("x"), sym("b", &[])),
        TermConstraint::NotEqual(var("x"), sym("a", &[])),
    ]);
    let first = normalized(&forward);
    let second = normalized(&reverse);
    assert_eq!(first, second, "normalization is order independent");
    assert_eq!(relation_hash(&first, &[]), relation_hash(&second, &[]));

    // Alpha-renaming is invisible.
    let renamed = set(vec![
        TermConstraint::NotEqual(var("p"), sym("a", &[])),
        TermConstraint::NotEqual(var("p"), sym("b", &[])),
    ]);
    assert_eq!(relation_hash(&normalized(&renamed), &[]), relation_hash(&first, &[]));

    // One residual differing changes the identity.
    let different = vec![
        TermConstraint::NotEqual(var("x"), sym("a", &[])),
        TermConstraint::NotEqual(var("x"), sym("c", &[])),
    ];
    assert_ne!(relation_hash(&different, &[]), relation_hash(&first, &[]));

    // The residual count is bound.
    assert_ne!(relation_hash(&first[..1], &[]), relation_hash(&first, &[]));
}

#[test]
fn relation_hash_binds_the_declared_existentials() {
    let residuals = vec![TermConstraint::NotEqual(var("?0.3"), sym("a", &[]))];
    let base = relation_hash(&residuals, &[hole(0, 3)]);

    // Determinism.
    assert_eq!(base, relation_hash(&residuals.clone(), &[hole(0, 3)]));

    // A different scope, a different index, and an absent hole all change
    // the constrained-relation identity.
    assert_ne!(base, relation_hash(&residuals, &[hole(1, 3)]));
    assert_ne!(base, relation_hash(&residuals, &[hole(0, 4)]));
    assert_ne!(base, relation_hash(&residuals, &[]));
}

#[test]
fn relation_hash_separates_distinct_relations() {
    let constant = vec![TermConstraint::NotEqual(var("x"), sym("a", &[]))];
    let applied = vec![TermConstraint::NotEqual(
        sym("f", &[var("x")]),
        sym("a", &[]),
    )];
    assert_ne!(relation_hash(&constant, &[]), relation_hash(&applied, &[]));

    // Side order is bound: the encoding carries which side is which.
    let reversed = vec![TermConstraint::NotEqual(sym("a", &[]), var("x"))];
    assert_ne!(relation_hash(&constant, &[]), relation_hash(&reversed, &[]));

    // An equality residual is never the same relation as a disequality.
    let equality = vec![TermConstraint::Equal(sym("a", &[]), var("x"))];
    assert_ne!(relation_hash(&constant, &[]), relation_hash(&equality, &[]));
}

#[test]
fn core_verdicts_are_never_solver_evidence() {
    // A certificate is obtainable only from a check call (`issue` is
    // crate-private by contract), so this unit pins the vocabulary-level
    // guarantee: the core verdicts are a separate arm that carries no
    // solver evidence. The certificate-level assertions live in
    // `core_unsatisfiable_is_not_a_solver_refutation` and
    // `core_unsatisfiable_never_constructs_a_solver`, the first unit with
    // an admitted validator.
    let core = [
        ConstraintVerdict::CoreUnsatisfiable,
        ConstraintVerdict::CoreUnsupportedTheory,
    ];
    for verdict in core {
        assert!(
            matches!(
                verdict,
                ConstraintVerdict::CoreUnsatisfiable | ConstraintVerdict::CoreUnsupportedTheory
            ),
            "a core verdict must stay a core verdict: {verdict:?}"
        );
        assert!(!matches!(verdict, ConstraintVerdict::Solver(_)));
    }
    assert_ne!(
        ConstraintVerdict::CoreUnsatisfiable,
        ConstraintVerdict::CoreUnsupportedTheory
    );
    assert!(!matches!(
        ConstraintVerdict::Solver(ConstraintEvidence::Refuted),
        ConstraintVerdict::CoreUnsatisfiable | ConstraintVerdict::CoreUnsupportedTheory
    ));
    assert_ne!(
        ConstraintVerdict::CoreUnsatisfiable,
        ConstraintVerdict::Solver(ConstraintEvidence::Refuted)
    );
    assert_ne!(
        ConstraintVerdict::CoreUnsupportedTheory,
        ConstraintVerdict::Solver(ConstraintEvidence::Unknown(UnknownReason::Timeout))
    );
}
