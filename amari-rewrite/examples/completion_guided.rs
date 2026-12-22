//! Runnable example: bounded Knuth–Bendix completion and completion-guided
//! inverse search.
//!
//! `Complete` is reported only after termination, left-linearity, and
//! local-confluence postchecks. A completion candidate is never a witness by
//! itself: the ORIGINAL directed system must replay it.
//!
//! Run with:
//! `cargo run -p amari-rewrite --features completion --example completion_guided`

use amari_rewrite::analysis::Precedence;
use amari_rewrite::completion::{
    guided_predecessors, prepare_guidance, CandidateRejection, CompletionOutcome,
    GuidedSearchOutcome,
};
use amari_rewrite::inverse::InverseSearchConfig;
use amari_rewrite::relation::{RelationLimits, RelationResources};
use amari_rewrite::trs::{Rule, Symbol, Term, TermSystem};
use amari_rewrite::RewriteResult;

fn x() -> Term {
    Term::var("x")
}

fn a() -> Term {
    Term::constant("a")
}

fn app(name: &str, args: impl IntoIterator<Item = Term>) -> Term {
    Term::sym(name, args)
}

fn precedence(entries: &[(&str, usize)]) -> Precedence {
    Precedence::new(
        entries
            .iter()
            .map(|(name, arity)| (Symbol::new(*name), *arity))
            .collect(),
    )
    .expect("valid strict-total-order precedence")
}

fn main() -> RewriteResult<()> {
    // `f(x) -> g(x)` and `f(x) -> h(x)` overlap at the root. Completion
    // derives `g(x) -> h(x)` and simplifies the first right-hand side.
    let original = TermSystem::new(vec![
        Rule::new(app("f", [x()]), app("g", [x()]))?,
        Rule::new(app("f", [x()]), app("h", [x()]))?,
    ]);
    let order = precedence(&[("f", 1), ("g", 1), ("h", 1)]);
    let mut resources = RelationResources::new(&RelationLimits::default());
    let guidance = prepare_guidance(&original, order, &mut resources)?
        .expect("the fixture completes to a convergent system");
    assert_eq!(guidance.completed.rules().len(), 3);
    println!(
        "completed system has {} rules and {} trace steps",
        guidance.completed.rules().len(),
        guidance.trace.steps.len()
    );

    // Completion guidance proposes candidates, but original-system replay
    // certifies the witness. `g(a)` is a completed-only predecessor here,
    // so it is rejected rather than reported.
    let target = app("h", [a()]);
    let outcome = guided_predecessors(
        &original,
        &guidance,
        &target,
        &InverseSearchConfig::default(),
        &mut RelationResources::new(&RelationLimits::default()),
    )?;
    let GuidedSearchOutcome::VerifiedWitness {
        path,
        candidates_rejected,
    } = outcome
    else {
        panic!("expected a verified original derivation");
    };
    assert_eq!(path.first(), Some(&app("f", [a()])));
    assert_eq!(path.last(), Some(&target));
    assert!(candidates_rejected.iter().any(|rejection| matches!(
        rejection,
        CandidateRejection::NotAnOriginalPredecessor { predecessor }
            if *predecessor == app("g", [a()])
    )));
    println!(
        "original replay: {:?}; rejected completed-only candidate g(a)",
        path
    );

    // A non-left-linear input is a fatal precondition failure: no rewrite
    // system is produced, and no convergence claim is made.
    let non_left_linear = TermSystem::new(vec![Rule::new(app("f", [x(), x()]), a())?]);
    let outcome = {
        let mut resources = RelationResources::new(&RelationLimits::default());
        amari_rewrite::completion::complete(
            &non_left_linear,
            &amari_rewrite::completion::CompletionConfig::new(precedence(&[("f", 2), ("a", 0)])),
            &mut resources,
        )?
    };
    match outcome {
        CompletionOutcome::Failed { reason } => println!("precondition failure: {reason:?}"),
        other => panic!("non-left-linear input must fail, got {other:?}"),
    }
    Ok(())
}
