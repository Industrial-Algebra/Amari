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
    classify_constraint_outcome, encode_constraints, encode_query, relation_hash, ConstraintClass,
    ConstraintEvidence, ConstraintVerdict, EncodedConstraintSide, EncodedConstraints, RankedSymbol,
    RelationError, Signature, SmtConfig, SmtError, SmtResources, UnknownReason, MAX_TERM_DEPTH,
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

fn encode(
    signature: &Signature,
    residuals: &[TermConstraint],
    existentials: &[LogicVar],
    config: SmtConfig,
) -> Result<EncodedConstraints, RelationError> {
    let mut resources = SmtResources::new(&config);
    encode_constraints(signature, residuals, existentials, &mut resources)
}

fn assert_smt_limit(error: RelationError, resource: &str, limit: usize) {
    match error {
        RelationError::Smt(SmtError::LimitExceeded {
            resource: got,
            limit: got_limit,
        }) => {
            assert_eq!(got, resource);
            assert_eq!(got_limit, limit);
        }
        other => panic!("expected a typed smt limit for {resource}, got {other:?}"),
    }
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

// ---- U2: shared-namespace constraint encoder ---------------------------

#[test]
fn constraint_encoding_shares_one_variable_namespace() {
    let signature = signature(&[("a", 0), ("b", 0)]);
    let shared = encode(
        &signature,
        &[
            TermConstraint::NotEqual(var("x"), sym("a", &[])),
            TermConstraint::NotEqual(var("x"), sym("b", &[])),
        ],
        &[],
        SmtConfig::default(),
    )
    .expect("valid residuals");

    // One variable shared by two residuals: two independent query encoders
    // cannot express this, because each opens its own namespace.
    assert_eq!(shared.len(), 2);
    assert_eq!(shared.variable_count(), 1);
    assert_eq!(shared.node_count(), 4);
    assert_eq!(shared.max_depth(), 1);
    assert!(!shared.is_empty());

    // The public side vocabulary: one (left, right) pair per residual.
    let sides: &[(EncodedConstraintSide, EncodedConstraintSide)] = shared.sides();
    assert_eq!(sides.len(), 2);
    assert_eq!(sides[0].0.node_count(), 1);
    assert_eq!(sides[0].1.node_count(), 1);
    assert_eq!(sides[0].0.depth(), 1);
    assert_eq!(sides[0].1.depth(), 1);

    let distinct = encode(
        &signature,
        &[
            TermConstraint::NotEqual(var("x"), sym("a", &[])),
            TermConstraint::NotEqual(var("y"), sym("b", &[])),
        ],
        &[],
        SmtConfig::default(),
    )
    .expect("valid residuals");
    assert_eq!(distinct.variable_count(), 2);
    assert_eq!(distinct.node_count(), 4);

    // An empty residual conjunction is a legal, empty obligation.
    let empty = encode(&signature, &[], &[], SmtConfig::default()).expect("empty encoding");
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.node_count(), 0);
    assert_eq!(empty.max_depth(), 0);
    assert_eq!(empty.variable_count(), 0);
}

#[test]
fn constraint_encoding_is_alpha_canonical() {
    let signature = signature(&[("a", 0), ("b", 1)]);
    let first = [
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(sym("b", &[var("Y")]), sym("a", &[])),
    ];
    let renamed = [
        TermConstraint::NotEqual(var("P"), sym("a", &[])),
        TermConstraint::NotEqual(sym("b", &[var("Q")]), sym("a", &[])),
    ];
    let encoded = encode(&signature, &first, &[], SmtConfig::default()).expect("valid residuals");
    let encoded_renamed =
        encode(&signature, &renamed, &[], SmtConfig::default()).expect("valid residuals");

    assert_eq!(encoded.variable_count(), encoded_renamed.variable_count());
    assert_eq!(encoded.node_count(), encoded_renamed.node_count());
    assert_eq!(encoded.max_depth(), encoded_renamed.max_depth());
    assert_eq!(encoded.sides(), encoded_renamed.sides());
    assert_eq!(encoded.variable_count(), 2);
    assert_eq!(encoded.node_count(), 5);
    assert_eq!(encoded.max_depth(), 2);
    assert_eq!(relation_hash(&first, &[]), relation_hash(&renamed, &[]));
}

#[test]
fn constraint_encoding_rejects_undeclared_symbols_and_wrong_arities() {
    // Core's canonical side order puts the shorter encoding first, so the
    // application is the second side and its nodes are numbered after the
    // first side's.
    let absent = encode(
        &signature(&[("a", 0)]),
        &[TermConstraint::NotEqual(
            sym("a", &[]),
            sym("f", &[var("x")]),
        )],
        &[],
        SmtConfig::default(),
    );
    assert_eq!(
        absent,
        Err(RelationError::Smt(SmtError::UndeclaredSymbol {
            node: 1,
            arity: 1,
        }))
    );

    let mismatched = encode(
        &signature(&[("a", 0), ("f", 2)]),
        &[TermConstraint::NotEqual(
            sym("a", &[]),
            sym("f", &[var("x")]),
        )],
        &[],
        SmtConfig::default(),
    );
    assert_eq!(
        mismatched,
        Err(RelationError::Smt(SmtError::ArityMismatch {
            node: 1,
            declared: 2,
            found: 1,
        }))
    );
}

#[test]
fn constraint_encoding_enforces_node_variable_and_depth_ceilings() {
    let signature = signature(&[("a", 0), ("f", 1)]);

    // Four nodes against a three-node budget.
    let chain = sym("f", &[sym("f", &[sym("f", &[var("x")])])]);
    let config = SmtConfig::default()
        .with_term_nodes(3)
        .expect("tightened node ceiling");
    let error = encode(
        &signature,
        &[TermConstraint::NotEqual(chain, sym("a", &[]))],
        &[],
        config,
    )
    .expect_err("a four-node side exceeds a three-node budget");
    assert_smt_limit(error, "smt term nodes", 3);

    // Two distinct variables against a one-variable budget.
    let config = SmtConfig::default()
        .with_variables(1)
        .expect("tightened variable ceiling");
    let error = encode(
        &signature,
        &[TermConstraint::NotEqual(var("X"), var("Y"))],
        &[],
        config,
    )
    .expect_err("a two-variable set exceeds a one-variable budget");
    assert_smt_limit(error, "smt variables", 1);

    // A side deeper than the frozen depth ceiling.
    let mut deep = sym("a", &[]);
    for _ in 0..MAX_TERM_DEPTH {
        deep = sym("f", &[deep]);
    }
    let error = encode(
        &signature,
        &[TermConstraint::NotEqual(deep, var("x"))],
        &[],
        SmtConfig::default(),
    )
    .expect_err("a side deeper than the ceiling is rejected");
    assert_smt_limit(error, "smt term depth", MAX_TERM_DEPTH);
}

#[test]
fn constraint_encoding_agrees_with_the_query_encoder_on_one_pair() {
    let signature = signature(&[("a", 0), ("f", 1)]);
    let lhs = sym("f", &[var("x")]);
    let rhs = sym("a", &[]);
    let config = SmtConfig::default();

    let encoded = encode(
        &signature,
        &[TermConstraint::NotEqual(lhs.clone(), rhs.clone())],
        &[],
        config,
    )
    .expect("valid residual");
    let mut resources = SmtResources::new(&config);
    let query = encode_query(&signature, &lhs, &rhs, &mut resources).expect("valid query");

    // The duplicated walk must not diverge from the query encoder.
    assert_eq!(encoded.node_count(), query.node_count());
    assert_eq!(encoded.variable_count(), query.free_variables().len());

    // The same malformed input is rejected identically by both walks.
    let malformed = sym("g", &[var("x")]);
    let constant = sym("a", &[]);
    let relation_error = encode(
        &signature,
        &[TermConstraint::NotEqual(malformed.clone(), constant.clone())],
        &[],
        config,
    )
    .expect_err("undeclared symbol");
    let mut resources = SmtResources::new(&config);
    let query_error = encode_query(&signature, &malformed, &constant, &mut resources)
        .expect_err("undeclared symbol");
    assert_eq!(relation_error, RelationError::Smt(query_error));
}

#[test]
fn constraint_encoding_never_interprets_symbol_spellings() {
    // `+`, `zero`, and `ite` are ordinary uninterpreted symbols: nothing
    // silently attaches arithmetic or any other theory to them.
    let signature = signature(&[("+", 2), ("ite", 3), ("zero", 0)]);
    let residuals = [TermConstraint::NotEqual(
        sym("zero", &[]),
        sym("+", &[sym("zero", &[]), sym("zero", &[])]),
    )];
    let encoded = encode(&signature, &residuals, &[], SmtConfig::default())
        .expect("arithmetic-spelled symbols stay uninterpreted");
    assert_eq!(encoded.node_count(), 4);
    assert_eq!(encoded.variable_count(), 0);
    assert_eq!(encoded.max_depth(), 2);
}
