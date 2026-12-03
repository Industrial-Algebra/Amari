//! Runnable example: typed residuals are the authority for exact replay.
//!
//! A forward rewrite that erases information emits a residual recording the
//! rule identity, position, erased bindings, and source/target hashes.
//! Replay reconstructs the source only when every field matches; any
//! tampering is a typed error with no reconstruction.
//!
//! Run with:
//! `cargo run -p amari-rewrite --no-default-features --example residual_roundtrip`

use amari_rewrite::relation::RelationLimits;
use amari_rewrite::reversible::ReversibleStep;
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::{Path, RewriteError, RewriteResult};

fn main() -> RewriteResult<()> {
    // `f(X, Y) -> g(X)` erases `Y`, so the reverse direction needs the
    // residual to recover the deleted argument.
    let rule = Rule::new(
        Term::sym("f", [Term::var("X"), Term::var("Y")]),
        Term::sym("g", [Term::var("X")]),
    )?;
    let system = TermSystem::new(vec![rule.clone()]);
    let source = Term::sym("f", [Term::constant("a"), Term::constant("b")]);
    let limits = RelationLimits::default();

    let step = ReversibleStep::apply(&system, &source, &rule, &Path::root(), &limits)?;
    assert_eq!(step.target, Term::sym("g", [Term::constant("a")]));
    // The erased binding `Y := b` is exactly the information the target
    // no longer contains.
    assert_eq!(step.residual.erased_bindings.len(), 1);
    assert_eq!(step.residual.erased_bindings[0].1, Term::constant("b"));

    // Replaying the actual residual against the actual target recovers the
    // original source exactly.
    let recovered = step.residual.replay(&system, &step.target, &limits)?;
    println!(
        "replay: {:?} -> {:?} -> {:?}",
        source, step.target, recovered
    );
    assert_eq!(recovered, source);

    // A residual is not a general inverse: replay refuses a different
    // target, a forged rule identity, and a tampered binding.
    assert!(step
        .residual
        .replay(&system, &Term::sym("g", [Term::constant("z")]), &limits)
        .is_err());

    let mut forged = step.residual.clone();
    forged.erased_bindings[0].1 = Term::constant("c");
    match forged.replay(&system, &step.target, &limits) {
        Err(RewriteError::ResidualMismatch { .. }) => {}
        other => panic!("tampered residual must be rejected, got {other:?}"),
    }

    // Replay also refuses a system that no longer contains the rule.
    assert!(step
        .residual
        .replay(&TermSystem::new(vec![]), &step.target, &limits)
        .is_err());
    println!("residual replay authority: exact source or typed rejection");
    Ok(())
}
