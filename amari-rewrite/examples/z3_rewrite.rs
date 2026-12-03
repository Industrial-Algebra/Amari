//! Runnable example: vendored-Z3 equivalence evidence.
//!
//! Only `unsat` of `axioms AND lhs != rhs` proves equivalence. `sat` is a
//! concrete refutation, and `unknown` is never a proof. The example calls
//! `Z3RewriteSolver::initialize()` first: Amari takes exclusive
//! process-global Z3 ownership, so no later code may change a Z3 global.
//!
//! This builds the vendored Z3 sources, so it needs CMake and a C++20
//! toolchain. Run with:
//! `cargo run -p amari-rewrite --features smt --example z3_rewrite`

use amari_rewrite::relation::{ConstraintSet, RelationLimits, TermConstraint};
use amari_rewrite::smt::{
    ConstraintEvidence, EquivalenceEvidence, RankedSymbol, Signature, SmtConfig,
    Z3RelationValidator, Z3RewriteSolver,
};
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::RewriteError;

fn signature(entries: &[(&str, usize)]) -> Signature {
    Signature::new(
        entries
            .iter()
            .map(|(name, arity)| RankedSymbol::new(*name, *arity))
            .collect(),
    )
    .expect("valid signature")
}

fn main() -> Result<(), RewriteError> {
    // Exclusive process-global ownership. Call this before any solve and do
    // not mutate Z3 globals afterwards.
    Z3RewriteSolver::initialize().expect("exclusive Z3 ownership is available");

    let rules = vec![Rule::new(
        Term::sym("f", [Term::var("x")]),
        Term::sym("g", [Term::var("x")]),
    )?];
    let solver = Z3RewriteSolver::new(
        signature(&[("f", 1), ("g", 1), ("a", 0), ("b", 0)]),
        TermSystem::new(rules),
        SmtConfig::default(),
    )
    .expect("admitted signature, system, and configuration");

    // Equivalence: the axiom `f(x) = g(x)` proves `f(a) = g(a)`.
    let proved = solver
        .check_equivalence(
            &Term::sym("f", [Term::constant("a")]),
            &Term::sym("g", [Term::constant("a")]),
        )
        .expect("solver obligation is admitted");
    assert_eq!(proved.evidence(), &EquivalenceEvidence::Proved);
    assert!(proved.proves_equivalence());
    println!("f(a) = g(a): Proved");

    // Refutation: no axiom says `a = b`, so `f(a)` and `f(b)` are separated
    // by a model. This is evidence, never a proof of equivalence.
    let refuted = solver
        .check_equivalence(
            &Term::sym("f", [Term::constant("a")]),
            &Term::sym("f", [Term::constant("b")]),
        )
        .expect("solver obligation is admitted");
    match refuted.evidence() {
        EquivalenceEvidence::Refuted(summary) => {
            println!("f(a) vs f(b): Refuted ({:?})", summary);
        }
        EquivalenceEvidence::Unknown(reason) => {
            // The frozen profile did not decide. The honest answer is no
            // claim; no wall-clock assertion is made here.
            println!("f(a) vs f(b): Unknown ({reason:?}); no claim");
        }
        other => panic!("expected a separating model, got {other:?}"),
    }

    // The same discipline applied explicitly: an Unknown outcome is reported
    // as "no claim" and never promoted.
    let identical = solver
        .check_equivalence(
            &Term::sym("f", [Term::constant("b")]),
            &Term::sym("f", [Term::constant("b")]),
        )
        .expect("solver obligation is admitted");
    match identical.evidence() {
        EquivalenceEvidence::Proved => println!("f(b) = f(b): Proved"),
        EquivalenceEvidence::Refuted(summary) => println!("rejected: {summary:?}"),
        EquivalenceEvidence::Unknown(reason) => println!("no claim: unknown {reason:?}"),
    }
    println!(
        "solver identity: {} {}",
        identical.solver().profile,
        identical.solver().z3_version
    );

    // Residual constraints: the solver decides whether normalized residual
    // constraints are realizable under the rule axioms. Here the axiom
    // `f(x) = x` refutes the residual `X != f(X)`.
    let residual_validator = Z3RelationValidator::new(
        signature(&[("f", 1), ("a", 0)]),
        TermSystem::new(vec![Rule::new(
            Term::sym("f", [Term::var("x")]),
            Term::var("x"),
        )?]),
        SmtConfig::default(),
    )
    .expect("admitted residual validator");
    let mut constraints = ConstraintSet::new();
    constraints.insert(TermConstraint::NotEqual(
        Term::var("X"),
        Term::sym("f", [Term::var("X")]),
    ));
    let residual = residual_validator
        .check_constraints(&constraints, &[], &RelationLimits::default())
        .expect("admitted residual obligation");
    match residual.evidence() {
        Some(ConstraintEvidence::Refuted) => {
            println!("residual X != f(X): Refuted by the axiom f(x) = x");
        }
        Some(ConstraintEvidence::Satisfiable(_)) => {
            panic!("the axiom must refute the residual");
        }
        Some(ConstraintEvidence::Unknown(reason)) => {
            println!("residual: no claim ({reason:?})");
        }
        None => panic!("a residual obligation that needs the solver must carry evidence"),
    }
    Ok(())
}
