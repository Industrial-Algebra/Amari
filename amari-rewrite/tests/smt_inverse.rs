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
    ConstraintOutcome, ConstraintSet, LogicVar, RelationLimits, RuleId, Sha256Digest,
    TermConstraint,
};
use amari_rewrite::reversible::{ReversibleStep, RewriteResidual};
use amari_rewrite::rewritable::Path;
use amari_rewrite::smt::{
    classify_constraint_outcome, encode_constraints, encode_query, relation_hash, system_hash,
    ConstraintClass, ConstraintEvidence, ConstraintVerdict, EncodedConstraintSide,
    EncodedConstraints, RankedSymbol, RelationError, RoundTripEvidence, Signature, SmtConfig,
    SmtError, SmtResources, SolverProfile, UnknownReason, Z3RelationValidator, Z3RewriteSolver,
    MAX_TERM_DEPTH,
};
use amari_rewrite::trs::{Rule, Substitution, Term, TermSystem};
use amari_rewrite::RewriteError;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Once;

thread_local! {
    static THREAD_ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static THREAD_ALLOCATED_BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        THREAD_ALLOCATIONS.with(|count| count.set(count.get() + 1));
        THREAD_ALLOCATED_BYTES.with(|bytes| bytes.set(bytes.get() + layout.size()));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn measure_allocations<T>(body: impl FnOnce() -> T) -> (usize, T) {
    THREAD_ALLOCATIONS.with(|count| count.set(0));
    let value = body();
    (THREAD_ALLOCATIONS.with(Cell::get), value)
}

fn measure_allocation_bytes<T>(body: impl FnOnce() -> T) -> (usize, T) {
    THREAD_ALLOCATED_BYTES.with(|bytes| bytes.set(0));
    let value = body();
    (THREAD_ALLOCATED_BYTES.with(Cell::get), value)
}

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

fn canonical_hash_for_test(
    residuals: &[TermConstraint],
    existentials: &[LogicVar],
) -> Sha256Digest {
    amari_rewrite::smt::relation_hash(residuals, existentials).expect("canonical relation")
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

fn checked_rule(lhs: Term, rhs: Term) -> Rule {
    Rule::new(lhs, rhs).expect("checked rule")
}

fn system(rules: Vec<Rule>) -> TermSystem {
    TermSystem::new(rules)
}

/// Opt into Amari's exclusive Z3 ownership exactly once per process.
fn initialized() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        Z3RewriteSolver::initialize().expect("initialize Amari-owned Z3 globals");
    });
}

fn residual(step: &ReversibleStep) -> RewriteResidual {
    step.residual.clone()
}

fn validator(
    entries: &[(&str, usize)],
    rules: Vec<Rule>,
    config: SmtConfig,
) -> Z3RelationValidator {
    initialized();
    Z3RelationValidator::new(signature(entries), system(rules), config).expect("valid validator")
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
    assert_eq!(
        canonical_hash_for_test(&first, &[]),
        canonical_hash_for_test(&second, &[])
    );

    // Alpha-renaming is invisible.
    let renamed = set(vec![
        TermConstraint::NotEqual(var("p"), sym("a", &[])),
        TermConstraint::NotEqual(var("p"), sym("b", &[])),
    ]);
    assert_eq!(
        canonical_hash_for_test(&normalized(&renamed), &[]),
        canonical_hash_for_test(&first, &[])
    );

    // One residual differing changes the identity.
    let different = vec![
        TermConstraint::NotEqual(var("x"), sym("a", &[])),
        TermConstraint::NotEqual(var("x"), sym("c", &[])),
    ];
    assert_ne!(
        canonical_hash_for_test(&different, &[]),
        canonical_hash_for_test(&first, &[])
    );

    // The residual count is bound.
    assert_ne!(
        canonical_hash_for_test(&first[..1], &[]),
        canonical_hash_for_test(&first, &[])
    );
}

#[test]
fn relation_hash_binds_the_declared_existentials() {
    let residuals = vec![TermConstraint::NotEqual(var("?0.3"), sym("a", &[]))];
    let base = canonical_hash_for_test(&residuals, &[hole(0, 3)]);

    // Determinism.
    assert_eq!(
        base,
        canonical_hash_for_test(&residuals.clone(), &[hole(0, 3)])
    );

    // A different scope, a different index, and an absent hole all change
    // the constrained-relation identity.
    assert_ne!(base, canonical_hash_for_test(&residuals, &[hole(1, 3)]));
    assert_ne!(base, canonical_hash_for_test(&residuals, &[hole(0, 4)]));
    assert_ne!(base, canonical_hash_for_test(&residuals, &[]));
}

#[test]
fn relation_hash_separates_distinct_relations() {
    let constant = vec![TermConstraint::NotEqual(var("x"), sym("a", &[]))];
    let applied = vec![TermConstraint::NotEqual(
        sym("f", &[var("x")]),
        sym("a", &[]),
    )];
    assert_ne!(
        canonical_hash_for_test(&constant, &[]),
        canonical_hash_for_test(&applied, &[])
    );

    // Side order is bound: the encoding carries which side is which.
    let reversed = vec![TermConstraint::NotEqual(sym("a", &[]), var("x"))];
    assert_ne!(
        canonical_hash_for_test(&constant, &[]),
        canonical_hash_for_test(&reversed, &[])
    );

    // An equality residual is never the same relation as a disequality.
    let equality = vec![TermConstraint::Equal(sym("a", &[]), var("x"))];
    assert_ne!(
        canonical_hash_for_test(&constant, &[]),
        canonical_hash_for_test(&equality, &[])
    );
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
    assert_eq!(
        canonical_hash_for_test(&first, &[]),
        canonical_hash_for_test(&renamed, &[])
    );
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
        &[TermConstraint::NotEqual(
            malformed.clone(),
            constant.clone(),
        )],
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

// ---- U3: validator construction and the constraint obligation ----------

#[test]
fn satisfiable_residuals_admit_one_model() {
    let base = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![TermConstraint::NotEqual(var("X"), sym("a", &[]))]);
    let certificate = base
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("certificate");

    let ConstraintVerdict::Solver(ConstraintEvidence::Satisfiable(summary)) = certificate.verdict()
    else {
        panic!(
            "expected a satisfying witness, got {:?}",
            certificate.verdict()
        );
    };
    assert_eq!(summary.free_variables(), 1);
    assert_eq!(summary.distinct_classes(), 1);
    assert_eq!(summary.existentials(), 0);
    assert_eq!(
        certificate.evidence(),
        Some(certificate.evidence().expect("evidence"))
    );
    assert!(certificate.proves_satisfiable());
    assert!(!certificate.is_core_unsatisfiable());
    assert!(!certificate.is_unknown());

    let identity = certificate.solver().expect("a solver ran");
    assert_eq!(identity.tactic, SolverProfile::TACTIC);
    assert_eq!(identity.profile, SolverProfile::ID);
    assert_eq!(identity.z3_version, SolverProfile::z3_version());

    let resources = certificate.resources();
    assert_eq!(resources.rules, 0);
    assert_eq!(resources.residuals, 1);
    assert_eq!(resources.assertions, 1);
    assert_eq!(resources.existentials, 0);
    assert_eq!(resources.variables, 1);
    assert!(resources.term_nodes >= 2);
}

#[test]
fn axioms_can_refute_residuals_that_core_calls_satisfiable() {
    // The plan's literal fixture (`{ a != b }` under `a -> b`) cannot
    // express this property: core's `definitely_distinct` filter drops
    // `a != b` as a syntactic tautology, so normalization leaves ZERO
    // residuals and the obligation would be `axioms` alone. Asserted here so
    // the deviation is visible rather than silent.
    let dropped = normalized(&set(vec![TermConstraint::NotEqual(
        sym("a", &[]),
        sym("b", &[]),
    )]));
    assert!(
        dropped.is_empty(),
        "core keeps no residual for two distinct constants"
    );

    // The closest faithful fixture keeps a residuable disequality that the
    // supplied axiom refutes outright: `f(x) -> x` makes `f(X) != X` false.
    let base = validator(
        &[("f", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), var("x"))],
        SmtConfig::default(),
    );
    let constraints = set(vec![TermConstraint::NotEqual(
        sym("f", &[var("X")]),
        var("X"),
    )]);
    let outcome = constraints
        .normalize(&RelationLimits::default())
        .expect("metered normalization");
    match &outcome {
        ConstraintOutcome::Satisfiable { residuals, .. } => {
            assert_eq!(residuals.len(), 1, "core leaves exactly one residual")
        }
        other => panic!("core must call this set satisfiable, got {other:?}"),
    }

    let certificate = base
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("certificate");
    assert_eq!(
        certificate.verdict(),
        &ConstraintVerdict::Solver(ConstraintEvidence::Refuted)
    );
    assert!(!certificate.is_core_unsatisfiable());
    assert!(!certificate.proves_satisfiable());
    assert!(certificate.solver().is_some());
    assert_eq!(certificate.resources().assertions, 2);
}

#[test]
fn distinct_residual_variables_stay_distinct_constants() {
    let base = validator(&[("a", 0), ("b", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("Y"), sym("b", &[])),
    ]);
    let certificate = base
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("certificate");
    assert!(
        matches!(
            certificate.verdict(),
            ConstraintVerdict::Solver(ConstraintEvidence::Satisfiable(_))
        ),
        "two independent residuals are realizable: {:?}",
        certificate.verdict()
    );
    assert!(certificate.proves_satisfiable());
    assert_eq!(certificate.resources().residuals, 2);
    assert_eq!(certificate.resources().variables, 2);
}

#[test]
fn core_unsatisfiable_is_not_a_solver_refutation() {
    let base = validator(&[("a", 0), ("b", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![
        TermConstraint::Equal(sym("a", &[]), sym("b", &[])),
        TermConstraint::NotEqual(sym("a", &[]), sym("b", &[])),
    ]);
    let certificate = base
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("certificate");

    assert_eq!(certificate.verdict(), &ConstraintVerdict::CoreUnsatisfiable);
    assert!(certificate.is_core_unsatisfiable());
    assert_eq!(certificate.solver(), None);
    assert_eq!(certificate.evidence(), None);
    assert!(!certificate.proves_satisfiable());
    assert!(!certificate.is_unknown());
    assert!(!matches!(
        certificate.verdict(),
        ConstraintVerdict::Solver(ConstraintEvidence::Refuted)
    ));
}

#[test]
fn core_unsatisfiable_never_constructs_a_solver() {
    let base = validator(&[("a", 0), ("b", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![
        TermConstraint::Equal(sym("a", &[]), sym("b", &[])),
        TermConstraint::NotEqual(sym("a", &[]), sym("b", &[])),
    ]);
    let certificate = base
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("certificate");

    // The structural shape of "no solver ran": no encoding, no assertion,
    // no variable, no rule. The live ordering proof (a drifted profile is
    // never consulted) is the in-file unit test
    // `core_verdicts_never_reach_the_process_global_boundary`.
    assert_eq!(certificate.solver(), None);
    assert_eq!(certificate.resources().assertions, 0);
    assert_eq!(certificate.resources().term_nodes, 0);
    assert_eq!(certificate.resources().variables, 0);
    assert_eq!(certificate.resources().existentials, 0);
    assert_eq!(certificate.resources().rules, 0);
    assert_eq!(certificate.resources().residuals, 0);
}

#[test]
fn existential_holes_are_admitted_as_free_constants() {
    let base = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![TermConstraint::NotEqual(var("?0.3"), sym("a", &[]))]);
    let certificate = base
        .check_constraints(&constraints, &[hole(0, 3)], &RelationLimits::default())
        .expect("certificate");
    let ConstraintVerdict::Solver(ConstraintEvidence::Satisfiable(summary)) = certificate.verdict()
    else {
        panic!(
            "the hole is an unconstrained constant: {:?}",
            certificate.verdict()
        );
    };
    assert_eq!(summary.existentials(), 1);
    assert_eq!(summary.free_variables(), 1);
    assert_eq!(certificate.resources().existentials, 1);
}

#[test]
fn undeclared_and_duplicate_existentials_are_typed_errors() {
    let base = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let constraints = set(vec![TermConstraint::NotEqual(var("?0.3"), sym("a", &[]))]);
    let limits = RelationLimits::default();

    assert_eq!(
        base.check_constraints(&constraints, &[hole(1, 3)], &limits)
            .expect_err("a hole that never occurs says nothing"),
        RelationError::UndeclaredExistential { ordinal: 0 }
    );
    assert_eq!(
        base.check_constraints(&constraints, &[hole(0, 3), hole(0, 3)], &limits)
            .expect_err("a duplicate hole is a typed rejection"),
        RelationError::DuplicateExistential { ordinal: 1 }
    );
}

#[test]
fn constraint_certificate_binds_relation_system_config_and_profile() {
    let rules = || vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let entries = [("f", 1), ("g", 1), ("a", 0), ("b", 0)];
    let constraints = || set(vec![TermConstraint::NotEqual(var("X"), sym("a", &[]))]);
    let limits = RelationLimits::default();

    let base = validator(&entries, rules(), SmtConfig::default());
    let first = base
        .check_constraints(&constraints(), &[], &limits)
        .expect("certificate");

    // (b) one extra rule changes the system identity.
    let wider = validator(
        &entries,
        vec![
            checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
            checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let second = wider
        .check_constraints(&constraints(), &[], &limits)
        .expect("certificate");
    assert_ne!(first.system_hash(), second.system_hash());

    // (c) one extra residual changes the constrained-relation identity.
    let third = base
        .check_constraints(
            &set(vec![
                TermConstraint::NotEqual(var("X"), sym("a", &[])),
                TermConstraint::NotEqual(var("Y"), sym("b", &[])),
            ]),
            &[],
            &limits,
        )
        .expect("certificate");
    assert_ne!(first.relation_hash(), third.relation_hash());

    // (d) a different timeout changes the configuration and profile identity.
    let config = SmtConfig::new(5_000).expect("5 s");
    let fourth = validator(&entries, rules(), config)
        .check_constraints(&constraints(), &[], &limits)
        .expect("certificate");
    assert_ne!(first.config_hash(), fourth.config_hash());
    assert_ne!(first.profile_hash(), fourth.profile_hash());

    // The signature identity is shared by all four.
    for other in [&second, &third, &fourth] {
        assert_eq!(first.signature_hash(), other.signature_hash());
    }
    assert_eq!(first.signature_hash(), signature(&entries).digest());
    assert_eq!(
        first.system_hash(),
        system_hash(base.signature(), base.system())
    );
    assert_eq!(
        first.profile_hash(),
        SolverProfile::digest(SmtConfig::default().timeout_ms())
    );
}

#[test]
fn constraint_certificate_digest_is_deterministic() {
    let limits = RelationLimits::default();
    let constraints = || set(vec![TermConstraint::NotEqual(var("X"), sym("a", &[]))]);
    let base = validator(&[("a", 0)], Vec::new(), SmtConfig::default());

    let first = base
        .check_constraints(&constraints(), &[], &limits)
        .expect("certificate");
    let second = base
        .check_constraints(&constraints(), &[], &limits)
        .expect("certificate");
    assert_eq!(first, second);
    assert_eq!(first.digest(), second.digest());

    let core = base
        .check_constraints(
            &set(vec![
                TermConstraint::Equal(sym("a", &[]), sym("a", &[])),
                TermConstraint::NotEqual(var("X"), var("X")),
            ]),
            &[],
            &limits,
        )
        .expect("certificate");
    assert!(core.is_core_unsatisfiable());
    assert_ne!(first.digest(), core.digest());
}

#[test]
fn satisfiable_evidence_carries_no_raw_solver_text() {
    let base = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let certificate = base
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(var("X"), sym("a", &[]))]),
            &[],
            &RelationLimits::default(),
        )
        .expect("certificate");
    assert!(certificate.proves_satisfiable());

    // `assertions` is an enumerated public count of this observation, so
    // "assert" itself is legitimate text; solver transcript markers are not.
    let rendered = format!("{certificate:?}");
    for forbidden in ["define-fun", "declare-fun", "check-sat", "\n", "?"] {
        assert!(
            !rendered.contains(forbidden),
            "certificate debug output leaked {forbidden}: {rendered}"
        );
    }
    let evidence = format!("{:?}", certificate.evidence());
    for forbidden in ["define-fun", "declare-fun", "check-sat", "\n"] {
        assert!(
            !evidence.contains(forbidden),
            "evidence debug output leaked {forbidden}: {evidence}"
        );
    }
}

#[test]
fn constraint_unknown_is_never_satisfiable() {
    // The frozen 1 ms profile cannot decide 250 quantified axioms over a
    // large residual. The residual term stays inside the relation ceilings
    // (4096 nodes / 64 depth), which is stricter than the SMT ceiling.
    let mut rules = Vec::new();
    for index in 0..250u32 {
        let variable = var(&format!("x{index}"));
        let mut body = vec![sym(&format!("c{index}"), &[])];
        body.extend(core::iter::repeat_n(variable, 7));
        rules.push(checked_rule(sym("g", &[sym("f", &body)]), sym("f", &body)));
    }
    let mut level: Vec<Term> = (0..512u32)
        .map(|index| sym(&format!("c{}", index % 250), &[]))
        .collect();
    while level.len() > 1 {
        let mut nodes = level.into_iter();
        let mut parents = Vec::new();
        while let Some(first) = nodes.next() {
            let mut children = vec![first];
            children.extend(nodes.by_ref().take(7));
            parents.push(sym("f", &children));
        }
        level = parents;
    }
    let huge = level.pop().expect("one complete tree");

    let mut table: Vec<(String, usize)> = vec![
        (String::from("f"), 8),
        (String::from("g"), 1),
        (String::from("b"), 0),
    ];
    table.extend((0..250u32).map(|index| (format!("c{index}"), 0)));
    let declarations: Vec<(&str, usize)> = table
        .iter()
        .map(|(name, arity)| (name.as_str(), *arity))
        .collect();

    let config = SmtConfig::new(1)
        .expect("1 ms")
        .with_rules(256)
        .expect("tightened rules");
    let base = validator(&declarations, rules, config);
    let certificate = base
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(huge, var("Y"))]),
            &[],
            &RelationLimits::default(),
        )
        .expect("certificate");

    match certificate.verdict() {
        ConstraintVerdict::Solver(ConstraintEvidence::Unknown(reason)) => {
            assert!(!certificate.proves_satisfiable());
            assert!(!certificate.is_core_unsatisfiable());
            assert!(certificate.is_unknown());
            assert!(matches!(reason, UnknownReason::Timeout));
        }
        other => panic!("the frozen 1 ms profile decided the obligation: {other:?}"),
    }
}

#[test]
fn unchecked_rule_systems_and_malformed_signatures_are_rejected_at_construction() {
    let unchecked = Rule::new_unchecked(sym("a", &[]), var("x"));
    assert_eq!(
        Z3RelationValidator::new(
            signature(&[("a", 0)]),
            system(vec![unchecked]),
            SmtConfig::default(),
        )
        .expect_err("an RHS-only variable is not an axiom"),
        SmtError::UnboundRuleVariable { ordinal: 0 }
    );

    assert_eq!(
        Signature::new(vec![ranked("f", 1), ranked("f", 2)]),
        Err(SmtError::RankConflict {
            ordinal: 1,
            arity: 2,
            declared: 1,
        })
    );
    assert_eq!(Signature::new(Vec::new()), Err(SmtError::EmptySignature));
}

#[test]
fn constraint_assertions_respect_the_configured_ceiling() {
    let config = SmtConfig::default()
        .with_assertions(2)
        .expect("tightened assertion ceiling");
    let base = validator(
        &[("f", 1), ("g", 1), ("a", 0), ("b", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        config,
    );
    let error = base
        .check_constraints(
            &set(vec![
                TermConstraint::NotEqual(var("X"), sym("a", &[])),
                TermConstraint::NotEqual(var("Y"), sym("b", &[])),
            ]),
            &[],
            &RelationLimits::default(),
        )
        .expect_err("one rule plus two residuals exceeds two assertions");
    assert_smt_limit(error, "smt assertions", 2);
}

#[test]
fn arithmetic_spelled_symbols_stay_uninterpreted() {
    // `+(zero, X) != X` is satisfiable only because `+`, `zero`, and `ite`
    // are uninterpreted here: attaching integer arithmetic would make
    // `+(zero, X) = X` and refute the residual.
    let base = validator(
        &[("+", 2), ("ite", 3), ("zero", 0)],
        Vec::new(),
        SmtConfig::default(),
    );
    let certificate = base
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(
                sym("+", &[sym("zero", &[]), var("X")]),
                var("X"),
            )]),
            &[],
            &RelationLimits::default(),
        )
        .expect("certificate");
    let ConstraintVerdict::Solver(ConstraintEvidence::Satisfiable(summary)) = certificate.verdict()
    else {
        panic!(
            "no arithmetic theory may be attached: {:?}",
            certificate.verdict()
        );
    };
    assert_eq!(summary.free_variables(), 1);
    assert_eq!(summary.distinct_classes(), 1);
}

// ---- U4: the residual round-trip obligation ----------------------------

#[test]
fn proved_round_trip_reconstructs_the_source_under_the_axioms() {
    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let rules = system(vec![rule.clone()]);
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());
    let source = sym("f", &[sym("a", &[])]);
    let step = ReversibleStep::apply(
        &rules,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    assert_eq!(step.target, sym("g", &[sym("a", &[])]));

    let certificate = base
        .check_round_trip(&residual(&step), &step.target, &RelationLimits::default())
        .expect("certificate");
    assert_eq!(certificate.evidence(), &RoundTripEvidence::Proved);
    assert!(certificate.proves_round_trip());
    assert_eq!(certificate.residual_hash(), step.residual.digest());
    assert_eq!(certificate.resources().erased_bindings, 0);
    assert_eq!(certificate.resources().position_depth, 0);
    assert_eq!(certificate.resources().rules, 1);
    assert_eq!(certificate.resources().assertions, 2);
    // The query `f(a) != g(a)` is ground: no free constants.
    assert_eq!(certificate.resources().free_variables, 0);
    assert_eq!(certificate.solver().tactic, SolverProfile::TACTIC);
    assert_eq!(certificate.solver().profile, SolverProfile::ID);
    assert_eq!(certificate.solver().z3_version, SolverProfile::z3_version());
    assert_eq!(certificate.signature_hash(), signature(&entries).digest());
}

#[test]
fn erasing_rule_round_trip_records_its_existential_binding() {
    let entries = [("erase", 1), ("zero", 0), ("a", 0)];
    let rule = checked_rule(sym("erase", &[var("x")]), sym("zero", &[]));
    let rules = system(vec![rule.clone()]);
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());
    let step = ReversibleStep::apply(
        &rules,
        &sym("erase", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    assert_eq!(step.residual.erased_bindings.len(), 1);

    let certificate = base
        .check_round_trip(&residual(&step), &step.target, &RelationLimits::default())
        .expect("certificate");
    assert!(certificate.proves_round_trip());
    assert_eq!(certificate.resources().erased_bindings, 1);
}

#[test]
fn tampered_residual_is_rejected_before_the_solver_runs() {
    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let rules = system(vec![rule.clone()]);
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());
    let step = ReversibleStep::apply(
        &rules,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");

    let mut tampered = residual(&step);
    tampered.target_hash = Sha256Digest::from_bytes([0u8; 32]);
    let error = base
        .check_round_trip(&tampered, &step.target, &RelationLimits::default())
        .expect_err("core replay is the exact authority");
    match error {
        // Never a `Smt(Backend { .. })`: the SMT path is not entered.
        RelationError::Core(RewriteError::ResidualMismatch { message }) => {
            assert!(
                message.contains("target hash"),
                "unexpected core message: {message}"
            );
        }
        other => panic!("expected a core residual mismatch, got {other:?}"),
    }
}

#[test]
fn unknown_rule_identity_is_a_core_mismatch() {
    let entries = [("f", 1), ("g", 1), ("h", 1), ("a", 0), ("k", 1)];
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let rules = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &rules,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");

    // A validator whose system does not contain the firing rule.
    let base = validator(
        &entries,
        vec![checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")]))],
        SmtConfig::default(),
    );
    match base
        .check_round_trip(&residual(&step), &step.target, &RelationLimits::default())
        .expect_err("the rule identity is not in this system")
    {
        RelationError::Core(RewriteError::ResidualMismatch { message }) => {
            assert!(
                message.contains("rule identity"),
                "unexpected core message: {message}"
            );
        }
        other => panic!("expected a core residual mismatch, got {other:?}"),
    }

    // A hand-built residual naming a rule no system contains.
    let mut detached = residual(&step);
    detached.rule_id =
        RuleId::from_rule(&checked_rule(sym("k", &[var("x")]), sym("k", &[var("x")])));
    assert!(matches!(
        base.check_round_trip(&detached, &step.target, &RelationLimits::default()),
        Err(RelationError::Core(RewriteError::ResidualMismatch { .. }))
    ));
}

#[test]
fn over_deep_position_and_excess_bindings_are_typed_errors() {
    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let rules = system(vec![rule.clone()]);
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());
    let step = ReversibleStep::apply(
        &rules,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");

    let mut path = Path::root();
    for _ in 0..=RelationLimits::MAX_TERM_DEPTH {
        path = path.child(0);
    }
    assert_eq!(path.as_slice().len(), 65);
    let mut deep = residual(&step);
    deep.position = path;
    assert_eq!(
        base.check_round_trip(&deep, &step.target, &RelationLimits::default())
            .expect_err("a position deeper than the ceiling is rejected"),
        RelationError::PositionTooDeep {
            value: 65,
            limit: RelationLimits::MAX_TERM_DEPTH,
        }
    );

    let tight = validator(
        &entries,
        vec![rule],
        SmtConfig::default()
            .with_variables(1)
            .expect("tightened variable ceiling"),
    );
    let mut excess = residual(&step);
    excess.erased_bindings = vec![(hole(0, 0), sym("a", &[])), (hole(0, 1), sym("a", &[]))];
    assert_eq!(
        tight
            .check_round_trip(&excess, &step.target, &RelationLimits::default())
            .expect_err("more bindings than the frozen ceiling are rejected"),
        RelationError::BindingTooMany { value: 2, limit: 1 }
    );
}

#[test]
fn round_trip_certificate_binds_residual_system_config_and_profile() {
    let entries = [("erase", 1), ("zero", 0), ("a", 0), ("b", 0)];
    let rule = checked_rule(sym("erase", &[var("x")]), sym("zero", &[]));
    let rules = system(vec![rule.clone()]);
    let limits = RelationLimits::default();
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());

    let first_step = ReversibleStep::apply(
        &rules,
        &sym("erase", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &limits,
    )
    .expect("forward step");
    let second_step = ReversibleStep::apply(
        &rules,
        &sym("erase", &[sym("b", &[])]),
        &rule,
        &Path::root(),
        &limits,
    )
    .expect("forward step");
    let first = base
        .check_round_trip(&residual(&first_step), &first_step.target, &limits)
        .expect("certificate");
    let second = base
        .check_round_trip(&residual(&second_step), &second_step.target, &limits)
        .expect("certificate");
    assert!(first.proves_round_trip());
    assert!(second.proves_round_trip());
    // The alpha-renamed binding term is a different residual identity.
    assert_ne!(first.residual_hash(), second.residual_hash());
    assert_eq!(first.signature_hash(), second.signature_hash());

    // One extra rule changes the system identity.
    let wider = validator(
        &entries,
        vec![
            rule.clone(),
            checked_rule(sym("zero", &[]), sym("zero", &[])),
        ],
        SmtConfig::default(),
    );
    let third = wider
        .check_round_trip(&residual(&first_step), &first_step.target, &limits)
        .expect("certificate");
    assert_ne!(first.system_hash(), third.system_hash());

    // A different timeout changes the configuration and profile identity.
    let config = SmtConfig::new(5_000).expect("5 s");
    let fourth = validator(&entries, vec![rule], config);
    let fourth = fourth
        .check_round_trip(&residual(&first_step), &first_step.target, &limits)
        .expect("certificate");
    assert_ne!(first.config_hash(), fourth.config_hash());
    assert_ne!(first.profile_hash(), fourth.profile_hash());
    assert_eq!(first.signature_hash(), fourth.signature_hash());
    assert_eq!(
        first.profile_hash(),
        SolverProfile::digest(SmtConfig::default().timeout_ms())
    );
}

#[test]
fn round_trip_evidence_carries_no_raw_solver_text() {
    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let rules = system(vec![rule.clone()]);
    let base = validator(&entries, vec![rule.clone()], SmtConfig::default());
    let step = ReversibleStep::apply(
        &rules,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let certificate = base
        .check_round_trip(&residual(&step), &step.target, &RelationLimits::default())
        .expect("certificate");

    let rendered = format!("{certificate:?}");
    for forbidden in ["define-fun", "declare-fun", "check-sat", "\n"] {
        assert!(
            !rendered.contains(forbidden),
            "certificate debug output leaked {forbidden}: {rendered}"
        );
    }
}

#[test]
fn round_trip_unknown_is_never_a_proof() {
    // The frozen 1 ms profile cannot decide 250 quantified axioms over a
    // large reconstructed source. Every term stays inside the relation
    // ceilings (4096 nodes / 64 depth), which are stricter than the SMT
    // ceiling, and the step is a real forward step of the supplied system.
    let mut rules = Vec::new();
    for index in 0..250u32 {
        let variable = var(&format!("x{index}"));
        let mut body = vec![sym(&format!("c{index}"), &[])];
        body.extend(core::iter::repeat_n(variable, 7));
        rules.push(checked_rule(sym("g", &[sym("f", &body)]), sym("f", &body)));
    }
    let firing = rules[0].clone();

    let mut table: Vec<(String, usize)> = vec![(String::from("f"), 8), (String::from("g"), 1)];
    table.extend((0..250u32).map(|index| (format!("c{index}"), 0)));
    let declarations: Vec<(&str, usize)> = table
        .iter()
        .map(|(name, arity)| (name.as_str(), *arity))
        .collect();
    let config = SmtConfig::new(1)
        .expect("1 ms")
        .with_rules(256)
        .expect("tightened rules");
    let base = validator(&declarations, rules.clone(), config);
    let system = system(rules);

    // One full 8-ary tree of 64 leaves (73 nodes), repeated seven times:
    // the firing rule is non-left-linear (`f(c0, x0 .. x0)`), so every
    // remaining argument is the same subtree, and the whole source stays
    // under the 4096-node relation ceiling.
    let mut level: Vec<Term> = (0..64u32)
        .map(|leaf| sym(&format!("c{}", leaf % 250), &[]))
        .collect();
    while level.len() > 1 {
        let mut nodes = level.into_iter();
        let mut parents = Vec::new();
        while let Some(first) = nodes.next() {
            let mut children = vec![first];
            children.extend(nodes.by_ref().take(7));
            parents.push(sym("f", &children));
        }
        level = parents;
    }
    let tree = level.pop().expect("one complete tree");
    let mut subterm = vec![sym("c0", &[])];
    subterm.extend((0..7).map(|_| tree.clone()));
    let source = sym("g", &[sym("f", &subterm)]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &firing,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");

    let certificate = base
        .check_round_trip(&residual(&step), &step.target, &RelationLimits::default())
        .expect("certificate");
    match certificate.evidence() {
        RoundTripEvidence::Unknown(reason) => {
            assert!(!certificate.proves_round_trip());
            assert!(matches!(reason, UnknownReason::Timeout));
        }
        other => panic!("the frozen 1 ms profile decided the round trip: {other:?}"),
    }
}

#[test]
fn deep_system_rejection_is_stack_safe_through_the_relation_validator() {
    // By value, so the fixture never clones a million-deep term.
    let mut deep = Term::constant("a");
    for _ in 0..1_000_000 {
        deep = Term::sym("f", [deep]);
    }
    let rule = Rule::new(deep, sym("a", &[])).expect("no RHS variables");
    match Z3RelationValidator::new(
        signature(&[("f", 1), ("a", 0)]),
        system(vec![rule]),
        SmtConfig::default(),
    ) {
        Err(SmtError::LimitExceeded { resource, limit }) => {
            assert_eq!(resource, "smt term depth");
            assert_eq!(limit, MAX_TERM_DEPTH);
        }
        other => panic!("expected a typed stack-safe rejection, got {other:?}"),
    }
}

// ---- review round 1: substitution, replay, identity, and evidence ----

#[test]
fn substitution_expansion_is_rejected_before_materialization() {
    let validator = validator(&[("pair", 2), ("a", 0)], Vec::new(), SmtConfig::default());
    let mut constraints = Vec::new();
    for index in 0..30 {
        constraints.push(TermConstraint::Equal(
            var(&format!("X{index}")),
            sym(
                "pair",
                &[
                    var(&format!("X{}", index + 1)),
                    var(&format!("X{}", index + 1)),
                ],
            ),
        ));
    }
    constraints.push(TermConstraint::NotEqual(var("X0"), var("Y")));
    let error = validator
        .check_constraints(&set(constraints), &[], &RelationLimits::default())
        .expect_err("the substituted shape must be metered before allocation");
    assert!(matches!(
        error,
        RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "term nodes",
            limit: 4_096,
        })
    ));
}

#[test]
fn declared_holes_seed_relation_identity() {
    let hole = hole(0, 3);
    let first = TermConstraint::NotEqual(var(&hole.to_string()), sym("f", &[var("X")]));
    let second = TermConstraint::NotEqual(var("X"), sym("f", &[var(&hole.to_string())]));
    assert_ne!(
        canonical_hash_for_test(&[first], &[hole]),
        canonical_hash_for_test(&[second], &[hole]),
        "the same hole constrains different values in these relations"
    );
}

#[test]
fn replay_reconstruction_is_admitted_before_source_allocation() {
    let rule = checked_rule(sym("f", &[sym("a", &[])]), sym("a", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(1, 64, 16, 1_024).expect("one-node budget");
    let validator = validator(
        &[("f", 1), ("a", 0)],
        vec![rule.clone()],
        SmtConfig::default(),
    );
    let error = validator
        .check_round_trip(&step.residual, &step.target, &limits)
        .expect_err("the reconstructed two-node source must be rejected");
    assert!(matches!(
        error,
        RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "term nodes",
            limit: 1,
        })
    ));
}

#[test]
fn duplicate_residuals_canonicalize_and_deduplicate_jointly() {
    let first = set(vec![
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("Y"), sym("a", &[])),
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
    ]);
    let second = set(vec![
        TermConstraint::NotEqual(var("Y"), sym("a", &[])),
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
    ]);
    let validator = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_assertions(2)
            .expect("two assertions"),
    );
    let one = validator
        .check_constraints(&first, &[], &RelationLimits::default())
        .expect("the canonical set has two assertions");
    let other = validator
        .check_constraints(&second, &[], &RelationLimits::default())
        .expect("the canonical set has two assertions");
    assert_eq!(one.resources().residuals, 2);
    assert_eq!(other.resources().residuals, 2);
    assert_eq!(one.relation_hash(), other.relation_hash());
}

#[test]
fn equality_elimination_checks_identifier_bytes_before_cloning() {
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let error = validator
        .check_constraints(
            &set(vec![TermConstraint::Equal(
                var("x"),
                Term::constant("N".repeat(257)),
            )]),
            &[],
            &RelationLimits::default(),
        )
        .expect_err("the 257-byte identifier is rejected before substitution");
    assert!(matches!(
        error,
        RelationError::Smt(SmtError::IdentifierTooLong {
            value: 257,
            limit: 256,
            ..
        })
    ));
}

#[test]
fn pending_width_is_rejected_before_queue_allocation() {
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let wide = Term::sym("wide", vec![Term::constant("a"); 1_000_000]);
    let error = validator
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(wide, sym("a", &[]))]),
            &[],
            &RelationLimits::default(),
        )
        .expect_err("a million-child root is rejected before enqueueing");
    assert!(matches!(
        error,
        RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "term nodes",
            limit: 4_096,
        })
    ));
}

#[test]
fn cheap_residual_structure_precedes_borrowed_target_walks() {
    let rule = checked_rule(sym("f", &[sym("a", &[])]), sym("a", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let mut residual = step.residual.clone();
    residual.position = (0..65).fold(Path::root(), |path, _| path.child(0));
    let limits = RelationLimits::new(1, 64, 16, 1_024).expect("one-node target");
    let validator = validator(
        &[("f", 1), ("a", 0)],
        vec![rule.clone()],
        SmtConfig::default(),
    );
    let error = validator
        .check_round_trip(&residual, &sym("f", &[sym("a", &[])]), &limits)
        .expect_err("position admission precedes the oversized target");
    assert_eq!(
        error,
        RelationError::PositionTooDeep {
            value: 65,
            limit: 64,
        }
    );
}

#[test]
fn encoded_ir_hides_raw_names_and_compares_alpha_canonically() {
    let signature = signature(&[("f", 1), ("a", 0)]);
    let path_name = "/tmp/a-private-name";
    let first = encode_constraints(
        &signature,
        &[TermConstraint::NotEqual(var(path_name), sym("a", &[]))],
        &[],
        &mut SmtResources::new(&SmtConfig::default()),
    )
    .expect("encoded");
    let second = encode_constraints(
        &signature,
        &[TermConstraint::NotEqual(var("renamed"), sym("a", &[]))],
        &[],
        &mut SmtResources::new(&SmtConfig::default()),
    )
    .expect("encoded");
    assert!(!format!("{first:?}").contains(path_name));
    assert_eq!(first, second, "alpha-renaming preserves encoded identity");
}

#[test]
fn witness_classes_count_free_variable_values_only() {
    let one_variable_validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let certificate = one_variable_validator
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(var("X"), sym("a", &[]))]),
            &[],
            &RelationLimits::default(),
        )
        .expect("one free variable is realizable");
    let Some(ConstraintEvidence::Satisfiable(summary)) = certificate.evidence() else {
        panic!("expected satisfiable evidence")
    };
    assert_eq!(summary.free_variables(), 1);
    assert_eq!(summary.distinct_classes(), 1);

    let arithmetic_validator =
        validator(&[("zero", 0), ("+", 2)], Vec::new(), SmtConfig::default());
    let certificate = arithmetic_validator
        .check_constraints(
            &set(vec![TermConstraint::NotEqual(
                sym("+", &[sym("zero", &[]), var("X")]),
                var("X"),
            )]),
            &[],
            &RelationLimits::default(),
        )
        .expect("uninterpreted arithmetic spelling");
    let Some(ConstraintEvidence::Satisfiable(summary)) = certificate.evidence() else {
        panic!("expected satisfiable evidence")
    };
    assert_eq!(summary.free_variables(), 1);
    assert_eq!(summary.distinct_classes(), 1);
}

#[test]
fn polarity_is_compared_without_changing_side_order() {
    let left = TermConstraint::NotEqual(sym("a", &[]), sym("b", &[]));
    let right = TermConstraint::Equal(sym("a", &[]), sym("b", &[]));
    assert_ne!(
        canonical_hash_for_test(std::slice::from_ref(&left), &[]),
        canonical_hash_for_test(std::slice::from_ref(&right), &[])
    );
    let signature = signature(&[("a", 0), ("b", 0)]);
    let encoded = encode_constraints(
        &signature,
        &[left, right],
        &[],
        &mut SmtResources::new(&SmtConfig::default()),
    )
    .expect("both polarities encode");
    assert_eq!(encoded.polarity(0), Some(true));
    assert_eq!(encoded.polarity(1), Some(false));
}

#[test]
fn existential_indices_are_hole_first_and_reused() {
    let hole = hole(0, 3);
    let signature = signature(&[("f", 1), ("a", 0)]);
    let encoded = encode_constraints(
        &signature,
        &[
            TermConstraint::NotEqual(var(&hole.to_string()), sym("f", &[var("X")])),
            TermConstraint::NotEqual(var(&hole.to_string()), sym("a", &[])),
        ],
        &[hole],
        &mut SmtResources::new(&SmtConfig::default()),
    )
    .expect("hole-first encoding");
    let indices: Vec<usize> = encoded
        .sides()
        .iter()
        .flat_map(|(left, right)| {
            [left.variable_indices(), right.variable_indices()]
                .into_iter()
                .flatten()
        })
        .collect();
    assert_eq!(indices, vec![0, 1, 0], "hole, X, then the same hole");
}

#[test]
fn conjunction_identity_preserves_variable_sharing() {
    let shared = TermConstraint::NotEqual(var("X"), sym("a", &[]));
    let repeated = TermConstraint::NotEqual(var("X"), sym("b", &[]));
    let other = TermConstraint::NotEqual(var("Y"), sym("c", &[]));
    assert_ne!(
        canonical_hash_for_test(&[shared.clone(), repeated.clone(), other.clone()], &[]),
        canonical_hash_for_test(
            &[
                TermConstraint::NotEqual(var("X"), sym("a", &[])),
                TermConstraint::NotEqual(var("Y"), sym("b", &[])),
                TermConstraint::NotEqual(var("Y"), sym("c", &[])),
            ],
            &[],
        ),
        "X twice and Y twice are not the same relation as X once and Y once"
    );
}

#[test]
fn exact_dedup_uses_borrowed_keys_within_a_small_operation_budget() {
    let residuals: Vec<TermConstraint> = (0..512)
        .map(|index| TermConstraint::NotEqual(var(&format!("X{index}")), sym("a", &[])))
        .chain(core::iter::once(TermConstraint::NotEqual(
            var("X0"),
            sym("a", &[]),
        )))
        .collect();
    let validator = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_term_nodes(2_560)
            .expect("2,560-node budget"),
    );
    let certificate = validator
        .check_constraints(&set(residuals), &[], &RelationLimits::default())
        .expect("borrowed exact-key dedup fits the operation budget");
    assert_eq!(certificate.resources().residuals, 512);
}

#[test]
fn identifier_error_reports_the_cumulative_input_node() {
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let error = validator
        .check_constraints(
            &set(vec![TermConstraint::Equal(
                var("x"),
                Term::constant("N".repeat(257)),
            )]),
            &[],
            &RelationLimits::default(),
        )
        .expect_err("the second input node is oversized");
    assert_eq!(
        error,
        RelationError::Smt(SmtError::IdentifierTooLong {
            node: 1,
            value: 257,
            limit: 256,
        })
    );
}

#[test]
fn tied_hole_permutations_preserve_relation_identity() {
    let first = [
        TermConstraint::NotEqual(var("?0.0"), sym("a", &[])),
        TermConstraint::NotEqual(var("?0.1"), sym("a", &[])),
    ];
    let reversed = [first[1].clone(), first[0].clone()];
    let holes = [hole(0, 0), hole(0, 1)];
    assert_eq!(
        canonical_hash_for_test(&first, &holes),
        canonical_hash_for_test(&reversed, &holes)
    );
}

#[test]
fn multi_constraint_alpha_renaming_is_order_independent() {
    let forward = Vec::from([
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("Y"), sym("b", &[])),
    ]);
    let renamed = Vec::from([
        TermConstraint::NotEqual(var("Y"), sym("a", &[])),
        TermConstraint::NotEqual(var("X"), sym("b", &[])),
    ]);
    assert_eq!(relation_hash(&forward, &[]), relation_hash(&renamed, &[]));
}

#[test]
fn excessive_tied_canonicalization_is_a_typed_error() {
    let residuals: Vec<TermConstraint> = (0..6)
        .map(|index| TermConstraint::NotEqual(var(&format!("X{index}")), sym("a", &[])))
        .chain(core::iter::once(TermConstraint::NotEqual(
            var("X0"),
            sym("b", &[]),
        )))
        .collect();
    let mut reversed = residuals.clone();
    reversed.reverse();
    let forward = relation_hash(&residuals, &[]);
    let backward = relation_hash(&reversed, &[]);
    assert_eq!(forward, backward);
    assert!(matches!(
        forward,
        Err(RelationError::CanonicalizationLimit { limit: 720, .. })
    ));
}

#[test]
fn successful_tied_search_canonicalizes_fixed_hole_cycle() {
    let hole_name = hole(0, 0).to_string();
    let forward = Vec::from([
        TermConstraint::NotEqual(var(&hole_name), var("X0")),
        TermConstraint::NotEqual(var("X0"), var("X1")),
        TermConstraint::NotEqual(var("X1"), var("X3")),
        TermConstraint::NotEqual(var(&hole_name), var("X2")),
        TermConstraint::NotEqual(var("X2"), var("X4")),
    ]);
    // X0 and X2 have tied incidence profiles but structurally distinct
    // neighbors: X1 has a tail while X4 is a leaf. Renaming reverses the
    // tied pair's lexical order, and residual order is reversed.
    let renamed = Vec::from([
        TermConstraint::NotEqual(var("X2"), var("V4")),
        TermConstraint::NotEqual(var(&hole_name), var("X2")),
        TermConstraint::NotEqual(var("Y1"), var("W3")),
        TermConstraint::NotEqual(var("Z0"), var("Y1")),
        TermConstraint::NotEqual(var(&hole_name), var("Z0")),
    ]);
    assert_eq!(
        canonical_hash_for_test(&forward, &[hole(0, 0)]),
        canonical_hash_for_test(&renamed, &[hole(0, 0)])
    );
}

#[test]
fn disjoint_repeated_variables_do_not_require_permutations() {
    let residuals: Vec<TermConstraint> = (0..5)
        .map(|index| {
            let variable = var(&format!("X{index}"));
            TermConstraint::NotEqual(variable.clone(), sym("f", &[variable]))
        })
        .collect();
    let _ = canonical_hash_for_test(&residuals, &[]);
}

#[test]
fn duplicate_declarations_are_rejected_by_public_hash() {
    let residuals = Vec::from([
        TermConstraint::NotEqual(var("?0.0"), sym("a", &[])),
        TermConstraint::NotEqual(var("?0.0"), sym("b", &[])),
    ]);
    assert_eq!(
        relation_hash(&residuals, &[hole(0, 0), hole(0, 0)]),
        Err(RelationError::DuplicateExistential { ordinal: 1 })
    );
}

#[test]
fn relation_identity_distinguishes_variable_incidence() {
    let hole_name = hole(0, 0).to_string();
    let first = Vec::from([
        TermConstraint::NotEqual(var("X"), sym("f", &[var("Y")])),
        TermConstraint::NotEqual(var(&hole_name), var("X")),
    ]);
    let second = Vec::from([
        TermConstraint::NotEqual(var("Y"), sym("f", &[var("X")])),
        TermConstraint::NotEqual(var(&hole_name), var("X")),
    ]);
    assert_ne!(
        canonical_hash_for_test(&first, &[hole(0, 0)]),
        canonical_hash_for_test(&second, &[hole(0, 0)])
    );
}

#[test]
fn declared_hole_indexing_does_not_rebuild_per_constraint() {
    let holes: Vec<LogicVar> = (0..512).map(|index| hole(0, index)).collect();
    let residuals: Vec<TermConstraint> = holes
        .iter()
        .map(|existential| TermConstraint::NotEqual(var(&existential.to_string()), sym("a", &[])))
        .collect();
    let (allocations, _) = measure_allocations(|| canonical_hash_for_test(&residuals, &holes));
    assert!(
        allocations < 10_000,
        "hole indices must be seeded once, not rebuilt per constraint: {allocations}"
    );
}

#[test]
fn core_canonicalization_is_rejected_before_digest_allocation() {
    let deep = (0..32).fold(sym("a", &[]), |term, _| sym("f", &[term]));
    let constraints = set(Vec::from([
        TermConstraint::NotEqual(var("X"), deep.clone()),
        TermConstraint::NotEqual(var("Y"), deep),
    ]));
    let limits = RelationLimits::new(4_096, 64, 16, 68).expect("68 operations");
    let (allocations, outcome) = measure_allocations(|| constraints.normalize(&limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        allocations < 400,
        "canonical digest allocation must follow budget admission (RED 478): {allocations}"
    );
}

#[test]
fn replay_rule_metadata_is_not_built_after_budget_exhaustion() {
    let name = "F".repeat(256);
    let lhs = (0..32).fold(sym("a", &[]), |term, _| sym(&name, &[term]));
    let rule = checked_rule(lhs, sym("a", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let validator = validator(&[(&name, 1), ("a", 0)], vec![rule], SmtConfig::default());
    let limits = RelationLimits::new(1, 64, 16, 1).expect("one operation");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_round_trip(&step.residual, &step.target, &limits));
    assert!(outcome.is_err());
    assert!(
        allocations < 100,
        "rule metadata must be metered before serialization: {allocations}"
    );
}

#[test]
fn permutation_search_is_admitted_before_candidate_allocation() {
    let residuals = Vec::from([
        TermConstraint::NotEqual(var("X0"), var("X1")),
        TermConstraint::NotEqual(var("X1"), var("X2")),
        TermConstraint::NotEqual(var("X2"), var("X3")),
        TermConstraint::NotEqual(var("X3"), var("X0")),
    ]);
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 106).expect("106 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_constraints(&set(residuals), &[], &limits));
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        allocations < 1_000,
        "576 candidate serializations must be admitted first: {allocations}"
    );
}

#[test]
fn core_side_order_is_admitted_before_key_serialization() {
    let name = "F".repeat(256);
    let deep = (0..32).fold(sym("a", &[]), |term, _| sym(&name, &[term]));
    let constraints = set(Vec::from([TermConstraint::NotEqual(var("X"), deep)]));
    let limits = RelationLimits::new(4_096, 64, 16, 34).expect("34 operations");
    let (allocations, outcome) = measure_allocations(|| constraints.normalize(&limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        allocations < 150,
        "side-order keys must not be serialized after admission fails (RED 194): {allocations}"
    );
}

#[test]
fn replay_does_not_repeat_admitted_rule_metadata() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let validator = validator(&[("a", 0), ("b", 0)], vec![rule], SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 55).expect("55 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_round_trip(&step.residual, &step.target, &limits));
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        allocations < 100,
        "admitted rule metadata must be passed to replay: {allocations}"
    );
}

#[test]
fn canonical_preprocessing_is_admitted_before_hashing_or_incidence() {
    let names: Vec<String> = (0..4)
        .map(|index| format!("{}{index}", "X".repeat(255)))
        .collect();
    let residuals = Vec::from([
        TermConstraint::NotEqual(var(&names[0]), var(&names[1])),
        TermConstraint::NotEqual(var(&names[1]), var(&names[2])),
        TermConstraint::NotEqual(var(&names[2]), var(&names[3])),
        TermConstraint::NotEqual(var(&names[3]), var(&names[0])),
    ]);
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 106).expect("106 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_constraints(&set(residuals), &[], &limits));
    assert!(matches!(
        outcome,
        Err(RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        }))
    ));
    assert!(
        allocations < 300,
        "preprocessing must be admitted before local hashes/incidence (RED 307): {allocations}"
    );
}

#[test]
fn existential_validation_is_charged_once() {
    let holes: Vec<LogicVar> = (0..512).map(|index| hole(0, index)).collect();
    let residuals: Vec<TermConstraint> = holes
        .iter()
        .map(|existential| TermConstraint::NotEqual(var(&existential.to_string()), sym("a", &[])))
        .collect();
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 600, 4_096).expect("4,096 operations");
    let outcome = validator.check_constraints(&set(residuals), &holes, &limits);
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
}

#[test]
fn replay_hashes_and_matches_only_with_remaining_budget() {
    let name = "F".repeat(256);
    let deep = (0..32).fold(sym("a", &[]), |term, _| sym(&name, &[term]));
    let rule = checked_rule(sym("g", &[var("x")]), var("x"));
    let source = sym("g", &[deep]);
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let validator = validator(
        &[("g", 1), (&name, 1), ("a", 0)],
        vec![rule],
        SmtConfig::default(),
    );
    let limits = RelationLimits::new(4_096, 64, 16, 102).expect("102 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_round_trip(&step.residual, &step.target, &limits));
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        allocations < 100,
        "target hashing/RHS matching must follow budget admission: {allocations}"
    );
}

#[test]
fn declared_holes_count_toward_the_smt_variable_ceiling() {
    let residuals = set(Vec::from([TermConstraint::NotEqual(var("?0.0"), var("X"))]));
    let one = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_variables(1)
            .expect("one variable"),
    );
    let error = one
        .check_constraints(&residuals, &[hole(0, 0)], &RelationLimits::default())
        .expect_err("hole plus free variable exceeds the ceiling");
    assert_eq!(
        error,
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt variables",
            limit: 1,
        })
    );
    let two = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_variables(2)
            .expect("two variables"),
    );
    two.check_constraints(&residuals, &[hole(0, 0)], &RelationLimits::default())
        .expect("both variables fit");
}

#[test]
fn round_trip_source_and_residual_digests_are_metered() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let mut residual = step.residual.clone();
    residual.source_hash = Sha256Digest::from_bytes([0u8; 32]);
    let validator = validator(&[("a", 0), ("b", 0)], vec![rule], SmtConfig::default());
    let mismatch_at = (1..=1_024)
        .find(|operations| {
            let limits = RelationLimits::new(4_096, 64, 16, *operations).expect("limits");
            matches!(
                validator.check_round_trip(&residual, &step.target, &limits),
                Err(RelationError::Core(RewriteError::ResidualMismatch { .. }))
            )
        })
        .expect("a wrong source hash reaches comparison only when hashing is funded");
    let before_hash =
        RelationLimits::new(4_096, 64, 16, mismatch_at - 1).expect("one operation less");
    assert!(matches!(
        validator.check_round_trip(&residual, &step.target, &before_hash),
        Err(RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        }))
    ));

    let success_at = (1..=1_024)
        .find(|operations| {
            let limits = RelationLimits::new(4_096, 64, 16, *operations).expect("limits");
            validator
                .check_round_trip(&step.residual, &step.target, &limits)
                .is_ok()
        })
        .expect("a fully funded round trip succeeds");
    let before_digest =
        RelationLimits::new(4_096, 64, 16, success_at - 1).expect("one operation less");
    assert!(matches!(
        validator.check_round_trip(&step.residual, &step.target, &before_digest),
        Err(RelationError::Core(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        }))
    ));
}

#[test]
fn erased_binding_copies_are_reserved_before_clone() {
    let name = "F".repeat(256);
    let binding = (0..32).fold(sym("a", &[]), |term, _| sym(&name, &[term]));
    let rule = checked_rule(sym("f", &[var("X")]), sym("b", &[]));
    let source = sym("f", &[binding]);
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let validator = validator(
        &[("f", 1), ("b", 0), (&name, 1), ("a", 0)],
        vec![rule],
        SmtConfig::default(),
    );
    let limits = RelationLimits::new(4_096, 64, 16, 32 + 82).expect("N + 82 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_round_trip(&step.residual, &step.target, &limits));
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        allocations < 35,
        "erased bindings must not be cloned before their copies are funded (RED 40): {allocations}"
    );
}

#[test]
fn erased_binding_bytes_are_charged_before_copying() {
    let name = "N".repeat(1_048_576);
    let binding = sym(&name, &[]);
    let rule = checked_rule(sym("f", &[var("X")]), sym("b", &[]));
    let source = sym("f", &[binding]);
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 1_000).expect("1,000 operations");
    let (bytes, outcome) =
        measure_allocation_bytes(|| step.residual.replay(&system, &step.target, &limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        bytes < 1_000_000,
        "erased binding bytes must be admitted before cloning: {bytes}"
    );
}

#[test]
fn core_sort_computes_each_digest_key_once() {
    let constraints = set(Vec::from([
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("Y"), sym("a", &[])),
        TermConstraint::NotEqual(var("Z"), sym("a", &[])),
    ]));
    let limits = RelationLimits::new(4_096, 64, 16, 15).expect("15 operations");
    let (allocations, outcome) = measure_allocations(|| constraints.normalize(&limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        allocations < 100,
        "sort keys must be cached once after admission: {allocations}"
    );
}

#[test]
fn declared_holes_survive_equality_alias_normalization() {
    let hole_name = hole(0, 0).to_string();
    let first = set(Vec::from([
        TermConstraint::Equal(var("X"), var(&hole_name)),
        TermConstraint::Equal(var("X"), var("Y")),
        TermConstraint::NotEqual(var(&hole_name), sym("a", &[])),
    ]));
    let second = set(Vec::from([
        TermConstraint::Equal(var("X"), var("Y")),
        TermConstraint::Equal(var("X"), var(&hole_name)),
        TermConstraint::NotEqual(var(&hole_name), sym("a", &[])),
    ]));
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let one = validator
        .check_constraints(&first, &[hole(0, 0)], &RelationLimits::default())
        .expect("first equality order preserves the declared hole");
    let two = validator
        .check_constraints(&second, &[hole(0, 0)], &RelationLimits::default())
        .expect("second equality order preserves the declared hole");
    assert_eq!(one.relation_hash(), two.relation_hash());
}

#[test]
fn smt_variable_admission_precedes_canonicalization_limit() {
    let mut constraints = Vec::new();
    for index in 0..6 {
        constraints.push(TermConstraint::NotEqual(
            var(&format!("X{index}")),
            sym("a", &[]),
        ));
    }
    constraints.push(TermConstraint::NotEqual(var("X0"), var("?0.0")));
    let validator = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_variables(2)
            .expect("two variables"),
    );
    let error = validator
        .check_constraints(&set(constraints), &[hole(0, 0)], &RelationLimits::default())
        .expect_err("seven variables exceed the SMT ceiling before canonicalization");
    assert_eq!(
        error,
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt variables",
            limit: 2,
        })
    );
}

#[test]
fn direct_replay_charges_identifier_bytes_before_copying() {
    let name = "N".repeat(1_048_576);
    let rule = checked_rule(sym("b", &[]), sym(&name, &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 4).expect("four operations");
    let (bytes, outcome) =
        measure_allocation_bytes(|| step.residual.replay(&system, &step.target, &limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        bytes < 1_000_000,
        "identifier bytes must be charged before copying: {bytes}"
    );
}

#[test]
fn deep_replacement_clones_the_target_once() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let source = (0..63).fold(sym("a", &[]), |term, _| sym("g", &[term]));
    let path = (0..63).fold(Path::root(), |path, _| path.child(0));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(&system, &source, &rule, &path, &RelationLimits::default())
        .expect("deep forward step");
    let (allocations, outcome) = measure_allocations(|| {
        step.residual
            .replay(&system, &step.target, &RelationLimits::default())
    });
    assert_eq!(outcome.expect("fully funded deep replay"), source);
    assert!(
        allocations < 300,
        "deep replacement must not rebuild every ancestor (RED 4212): {allocations}"
    );
}

#[test]
fn direct_replay_meters_rule_identity_and_clause_compilation() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 17).expect("17 operations");
    let (allocations, outcome) =
        measure_allocations(|| step.residual.replay(&system, &step.target, &limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        allocations < 20,
        "direct replay must meter rule lookup and clause compilation: {allocations}"
    );
}

#[test]
fn alpha_equivalent_rule_schemas_replay_the_original_source() {
    let first = checked_rule(sym("f", &[var("X"), var("Y")]), sym("c", &[]));
    let second = checked_rule(sym("f", &[var("Y"), var("X")]), sym("c", &[]));
    assert_eq!(RuleId::from_rule(&first), RuleId::from_rule(&second));
    let source = sym("f", &[sym("a", &[]), sym("b", &[])]);
    let system = system(vec![first, second.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &second,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step with alpha-renamed schema");
    let replayed = step
        .residual
        .replay(&system, &step.target, &RelationLimits::default())
        .expect("direct replay validates matching-ID candidates");
    assert_eq!(replayed, source);
    let validator = validator(
        &[("f", 2), ("a", 0), ("b", 0), ("c", 0)],
        system.rules().to_vec(),
        SmtConfig::default(),
    );
    validator
        .check_round_trip(&step.residual, &step.target, &RelationLimits::default())
        .expect("SMT replay validates matching-ID candidates");
}

#[test]
fn multi_hole_alias_classes_are_rejected_deterministically() {
    let h0 = hole(0, 0).to_string();
    let h1 = hole(0, 1).to_string();
    let first = set(Vec::from([
        TermConstraint::Equal(var("X"), var(&h0)),
        TermConstraint::Equal(var("X"), var(&h1)),
        TermConstraint::NotEqual(var(&h0), sym("a", &[])),
    ]));
    let second = set(Vec::from([
        TermConstraint::Equal(var("X"), var(&h1)),
        TermConstraint::Equal(var("X"), var(&h0)),
        TermConstraint::NotEqual(var(&h0), sym("a", &[])),
    ]));
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    for constraints in [first, second] {
        assert_eq!(
            validator
                .check_constraints(
                    &constraints,
                    &[hole(0, 0), hole(0, 1)],
                    &RelationLimits::default(),
                )
                .expect_err("one alias class cannot preserve two holes"),
            RelationError::UndeclaredExistential { ordinal: 1 }
        );
    }
}

#[test]
fn empty_residuals_skip_alias_restoration_work() {
    let holes: Vec<LogicVar> = (0..512).map(|index| hole(0, index)).collect();
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 600, 512).expect("512 operations");
    let outcome = validator.check_constraints(&set(Vec::new()), &holes, &limits);
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
}

#[test]
fn relation_identity_charges_identifier_and_hash_bytes() {
    let name = "A".repeat(256);
    let validator = validator(&[(&name, 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 25).expect("25 operations");
    let outcome = validator.check_constraints(
        &set(Vec::from([TermConstraint::NotEqual(
            var("X"),
            sym(&name, &[]),
        )])),
        &[],
        &limits,
    );
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
}

#[test]
fn literal_source_replay_does_not_accept_alpha_equivalent_wrong_schema() {
    let first = checked_rule(sym("f", &[var("X"), var("Y")]), sym("c", &[]));
    let second = checked_rule(sym("f", &[var("Y"), var("X")]), sym("c", &[]));
    let source = sym("f", &[var("U"), var("V")]);
    let system = system(vec![first, second.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &second,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    assert_eq!(
        step.residual
            .replay(&system, &step.target, &RelationLimits::default())
            .expect("literal source replay"),
        source
    );
}

#[test]
fn candidate_local_depth_rejection_does_not_block_authentic_schema() {
    let first = checked_rule(sym("f", &[sym("g", &[var("Y")]), var("X")]), sym("c", &[]));
    let second = checked_rule(sym("f", &[sym("g", &[var("X")]), var("Y")]), sym("c", &[]));
    let source = sym(
        "f",
        &[sym("g", &[sym("a", &[])]), sym("h", &[sym("b", &[])])],
    );
    let system = system(vec![first, second.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &second,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 3, 16, 100_000).expect("depth three");
    assert_eq!(
        step.residual
            .replay(&system, &step.target, &limits)
            .expect("authentic schema fits after wrong schema is skipped"),
        source
    );
}

#[test]
fn irrelevant_wide_rule_does_not_block_replay() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let wide = checked_rule(Term::sym("wide", vec![sym("z", &[]); 1_000]), sym("b", &[]));
    let system = system(vec![rule.clone(), wide]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 1_000).expect("1,000 operations");
    assert_eq!(
        step.residual
            .replay(&system, &step.target, &limits)
            .expect("wide unrelated rule is skipped"),
        rule.lhs().clone()
    );
}

#[test]
fn repeated_replacement_occurrences_are_byte_metered() {
    let name = "N".repeat(262_144);
    let rule = checked_rule(sym("f", &[var("X"), var("X")]), sym("b", &[]));
    let source = sym("f", &[sym(&name, &[]), sym(&name, &[])]);
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 263_144).expect("263,144 operations");
    let (bytes, outcome) =
        measure_allocation_bytes(|| step.residual.replay(&system, &step.target, &limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        bytes < 300_000,
        "every materialized occurrence must be charged before copying: {bytes}"
    );
}

#[test]
fn shared_variable_candidate_encoding_is_byte_metered() {
    let a = "A".repeat(256);
    let b = "B".repeat(256);
    let validator = validator(&[(&a, 0), (&b, 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 1_114).expect("1,114 operations");
    let outcome = validator.check_constraints(
        &set(Vec::from([
            TermConstraint::NotEqual(var("X"), sym(&a, &[])),
            TermConstraint::NotEqual(var("X"), sym(&b, &[])),
        ])),
        &[],
        &limits,
    );
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
}

#[test]
fn literal_target_and_erased_values_cannot_be_swapped() {
    let rule = checked_rule(
        sym("f", &[var("X"), var("Y")]),
        sym("g", &[var("X"), var("Y")]),
    );
    let source = sym("f", &[var("U"), var("V")]);
    let first_system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &first_system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let wrong_target = sym("g", &[var("V"), var("U")]);
    assert!(matches!(
        step.residual
            .replay(&first_system, &wrong_target, &RelationLimits::default()),
        Err(RewriteError::ResidualMismatch { .. })
    ));
    let first_validator = validator(
        &[("f", 2), ("g", 2)],
        first_system.rules().to_vec(),
        SmtConfig::default(),
    );
    assert!(matches!(
        first_validator.check_round_trip(&step.residual, &wrong_target, &RelationLimits::default()),
        Err(RelationError::Core(RewriteError::ResidualMismatch { .. }))
    ));

    let rule = checked_rule(sym("f", &[var("X"), var("Y")]), sym("c", &[]));
    let second_system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &second_system,
        &source,
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let original_keys: Vec<LogicVar> = step
        .residual
        .erased_bindings
        .iter()
        .map(|(key, _)| *key)
        .collect();
    let mut swapped = step.residual.clone();
    let (first, rest) = swapped.erased_bindings.split_at_mut(1);
    core::mem::swap(&mut first[0].1, &mut rest[0].1);
    let swapped_keys: Vec<LogicVar> = swapped
        .erased_bindings
        .iter()
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(original_keys, swapped_keys);
    assert!(matches!(
        swapped.replay(&second_system, &step.target, &RelationLimits::default()),
        Err(RewriteError::ResidualMismatch { .. })
    ));
    let second_validator = validator(
        &[("f", 2), ("c", 0)],
        second_system.rules().to_vec(),
        SmtConfig::default(),
    );
    assert_eq!(
        step.residual
            .replay(&second_system, &step.target, &RelationLimits::default())
            .expect("unmodified literal replay"),
        source
    );
    second_validator
        .check_round_trip(&step.residual, &step.target, &RelationLimits::default())
        .expect("unmodified SMT replay");
    assert!(matches!(
        second_validator.check_round_trip(&swapped, &step.target, &RelationLimits::default()),
        Err(RelationError::Core(RewriteError::ResidualMismatch { .. }))
    ));
}

#[test]
fn missing_and_extra_erased_bindings_are_rejected() {
    let ground = checked_rule(sym("a", &[]), sym("b", &[]));
    let ground_system = system(vec![ground.clone()]);
    let step = ReversibleStep::apply(
        &ground_system,
        ground.lhs(),
        &ground,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("ground step");
    let mut extra = step.residual.clone();
    extra.erased_bindings.push((hole(0, 0), sym("a", &[])));
    assert!(matches!(
        extra.replay(&ground_system, &step.target, &RelationLimits::default()),
        Err(RewriteError::ResidualMismatch { .. })
    ));

    let rule = checked_rule(sym("f", &[var("X")]), sym("b", &[]));
    let erasing_system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &erasing_system,
        &sym("f", &[var("X")]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("erasing step");
    let mut missing = step.residual.clone();
    missing.erased_bindings.clear();
    assert!(matches!(
        missing.replay(&erasing_system, &step.target, &RelationLimits::default()),
        Err(RewriteError::ResidualMismatch { .. })
    ));
}

#[test]
fn public_rule_comparison_is_iterative_and_metered() {
    let rule = checked_rule(sym("a", &[]), sym("b", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        rule.lhs(),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let mut residual = step.residual.clone();
    residual.rule_lhs = (0..64).fold(sym("a", &[]), |term, _| sym("g", &[term]));
    let limits = RelationLimits::new(4_096, 1, 16, 17).expect("17 operations");
    assert!(matches!(
        residual.replay(&system, &step.target, &limits),
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
}

#[test]
fn first_rhs_matcher_copy_is_byte_admitted() {
    let name = "N".repeat(262_144);
    let rule = checked_rule(sym("f", &[var("X")]), var("X"));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &sym("f", &[sym(&name, &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let limits = RelationLimits::new(4_096, 64, 16, 786_499).expect("786,499 operations");
    let (bytes, outcome) =
        measure_allocation_bytes(|| step.residual.replay(&system, &step.target, &limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        bytes < 300_000,
        "the first matcher copy must be funded before matching: {bytes}"
    );
}

#[test]
fn alias_hops_charge_before_owned_keys() {
    let hole_name = hole(0, 0).to_string();
    let constraints = set(Vec::from([
        TermConstraint::Equal(var(&hole_name), var("X")),
        TermConstraint::NotEqual(var(&hole_name), sym("a", &[])),
    ]));
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let limits = RelationLimits::new(4_096, 64, 16, 80).expect("80 operations");
    let (allocations, outcome) =
        measure_allocations(|| validator.check_constraints(&constraints, &[hole(0, 0)], &limits));
    assert!(
        matches!(
            outcome,
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        allocations < 100,
        "alias hops must be charged before owned keys: {allocations}"
    );
}

#[test]
fn core_normalization_borrows_sides_before_application() {
    let name = "A".repeat(256);
    let constraints = set(Vec::from([TermConstraint::NotEqual(
        var("X"),
        sym(&name, &[]),
    )]));
    let limits = RelationLimits::new(4_096, 64, 16, 8).expect("eight operations");
    let (bytes, outcome) = measure_allocation_bytes(|| constraints.normalize(&limits));
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(
        bytes < 10_000,
        "normalization must not clone operands after exhaustion: {bytes}"
    );
}

#[test]
fn erased_key_bytes_have_an_exact_replay_boundary() {
    let name = "V".repeat(65_536);
    let rule = checked_rule(sym("f", &[var(&name)]), sym("b", &[]));
    let system = system(vec![rule.clone()]);
    let step = ReversibleStep::apply(
        &system,
        &sym("f", &[sym("a", &[])]),
        &rule,
        &Path::root(),
        &RelationLimits::default(),
    )
    .expect("forward step");
    let fits = |operations| {
        let limits = RelationLimits::new(4_096, 64, 16, operations).expect("limits");
        step.residual.replay(&system, &step.target, &limits).is_ok()
    };
    let mut low = 1usize;
    let mut high = 1_000_000usize;
    assert!(fits(high), "the maximum boundary must admit replay");
    while low < high {
        let middle = low + (high - low) / 2;
        if fits(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let outcome = {
        let limits = RelationLimits::new(4_096, 64, 16, low - 1).expect("one operation short");
        step.residual.replay(&system, &step.target, &limits)
    };
    assert!(matches!(
        outcome,
        Err(RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
    assert!(fits(low));
}

#[test]
fn mirrored_disequalities_deduplicate_before_assertion_admission() {
    let constraints = set(Vec::from([
        TermConstraint::NotEqual(var("X"), var("Y")),
        TermConstraint::NotEqual(var("Y"), var("X")),
    ]));
    let normalized = constraints
        .normalize(&RelationLimits::default())
        .expect("normalized mirrored rows");
    let ConstraintOutcome::Satisfiable { residuals, .. } = normalized else {
        panic!("expected residuals")
    };
    assert_eq!(residuals.len(), 1);
    let validator = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_assertions(1)
            .expect("one assertion"),
    );
    let certificate = validator
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("mirrored rows share one assertion");
    assert_eq!(certificate.resources().residuals, 1);
    assert_eq!(certificate.resources().assertions, 1);
    assert_eq!(
        certificate.relation_hash(),
        canonical_hash_for_test(&residuals, &[])
    );
}

#[test]
fn distinct_disequalities_keep_their_assertion_count() {
    let constraints = set(Vec::from([
        TermConstraint::NotEqual(var("X"), var("Y")),
        TermConstraint::NotEqual(var("X"), var("Z")),
    ]));
    let validator = validator(
        &[("a", 0)],
        Vec::new(),
        SmtConfig::default()
            .with_assertions(1)
            .expect("one assertion"),
    );
    assert_eq!(
        validator
            .check_constraints(&constraints, &[], &RelationLimits::default())
            .expect_err("distinct rows exceed the ceiling"),
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt assertions",
            limit: 1,
        })
    );
}

#[test]
fn hole_side_ties_are_orientation_independent() {
    let forward = Vec::from([TermConstraint::NotEqual(var("?0.0"), var("?0.1"))]);
    let reverse = Vec::from([TermConstraint::NotEqual(var("?0.1"), var("?0.0"))]);
    let holes = [hole(0, 0), hole(0, 1)];
    let validator = validator(&[("a", 0)], Vec::new(), SmtConfig::default());
    let first = validator
        .check_constraints(&set(forward), &holes, &RelationLimits::default())
        .expect("forward hole disequality")
        .relation_hash();
    let second = validator
        .check_constraints(&set(reverse), &holes, &RelationLimits::default())
        .expect("reversed hole disequality")
        .relation_hash();
    assert_eq!(first, second);
}

#[test]
fn reflexive_long_name_is_admitted_before_clone() {
    let name = "X".repeat(1_048_576);
    let constraints = set(Vec::from([TermConstraint::Equal(var(&name), var(&name))]));
    let limits = RelationLimits::new(1, 1, 1, 4).expect("four operations");
    let (bytes, outcome) = measure_allocation_bytes(|| constraints.normalize(&limits));
    assert!(
        matches!(
            outcome,
            Err(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            })
        ),
        "unexpected outcome: {outcome:?}"
    );
    assert!(
        bytes < 1_000_000,
        "reflexive normalization must not clone long identifiers first: {bytes}"
    );
}

#[test]
fn core_normalization_deduplicates_exact_constraints() {
    let set = set(vec![
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
        TermConstraint::NotEqual(var("X"), sym("a", &[])),
    ]);
    let outcome = set
        .normalize(&RelationLimits::default())
        .expect("normalize");
    let ConstraintOutcome::Satisfiable { residuals, .. } = outcome else {
        panic!("expected satisfiable residuals")
    };
    assert_eq!(residuals.len(), 1);
}

// ---- U5: source hygiene ------------------------------------------------

#[test]
fn relation_sources_never_spawn_a_process_or_fetch_a_solver() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("smt");
    let mut inspected = 0usize;
    let mut saw_relation = false;
    for entry in std::fs::read_dir(&directory).expect("smt source directory") {
        let path = entry.expect("directory entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("readable smt source");
        for forbidden in [
            "std::process",
            "Command::new",
            "reqwest",
            "curl",
            "wget",
            "gh-release",
            "download",
            "LIBZ3_PATH",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} contains {forbidden}",
                path.display()
            );
        }
        if path.file_name().and_then(|name| name.to_str()) == Some("relation.rs") {
            saw_relation = true;
        }
        inspected += 1;
    }
    assert!(saw_relation, "the relation module is part of the sweep");
    assert!(
        inspected >= 7,
        "expected the seven smt sources, inspected {inspected}"
    );
}
