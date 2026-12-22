//! Runnable example: solver evidence attached to completion and synthesis.
//!
//! Theory equality is supporting evidence, never authority. Completion
//! guidance still needs original-system replay, and a synthesis candidate is
//! promoted only by its own core evidence plus the absence of contradictions;
//! a solver proof of theory equality neither replaces replay nor promotes a
//! candidate on its own.
//!
//! Run with:
//! `cargo run -p amari-rewrite --features smt,completion --example z3_completion_synthesis`

use amari_rewrite::analysis::Precedence;
use amari_rewrite::completion::{prepare_guidance, CompletionGuidance};
use amari_rewrite::relation::{RelationLimits, RelationResources};
use amari_rewrite::smt::{
    attach_synthesis_evidence, check_completion_preservation, IntegrationLimits,
    PreservationOutcome, RankedSymbol, Signature, SmtConfig, SynthesisEvidence,
    Z3RelationValidator, Z3RewriteSolver,
};
use amari_rewrite::synthesis::{
    synthesize_inverse_with_provenance, InverseSynthesisConfig, InverseSynthesisOutcome,
};
use amari_rewrite::trs::{Rule, Symbol, Term, TermSystem};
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

fn precedence(entries: &[(&str, usize)]) -> Precedence {
    Precedence::new(
        entries
            .iter()
            .map(|(name, arity)| (Symbol::new(*name), *arity))
            .collect(),
    )
    .expect("valid precedence")
}

fn validator(entries: &[(&str, usize)], system: TermSystem) -> Z3RelationValidator {
    Z3RelationValidator::new(signature(entries), system, SmtConfig::default())
        .expect("admitted validator")
}

fn main() -> Result<(), RewriteError> {
    Z3RewriteSolver::initialize().expect("exclusive Z3 ownership is available");

    // ---- completion preservation -------------------------------------
    // `f(x) -> g(x)` completes to the same convergent rule here.
    let original = TermSystem::new(vec![Rule::new(
        Term::sym("f", [Term::var("x")]),
        Term::sym("g", [Term::var("x")]),
    )?]);
    let guidance: CompletionGuidance = prepare_guidance(
        &original,
        precedence(&[("f", 1), ("g", 1)]),
        &mut RelationResources::new(&RelationLimits::default()),
    )?
    .expect("the fixture completes");
    assert_eq!(guidance.completed, original);

    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let original_validator = validator(&entries, original.clone());
    let completed_validator = validator(&entries, guidance.completed.clone());
    let preservation = check_completion_preservation(
        &original_validator,
        &completed_validator,
        &IntegrationLimits::default(),
    )
    .expect("every obligation is admitted");
    assert_eq!(preservation.outcome(), &PreservationOutcome::Preserved);
    println!(
        "completion preservation: {} obligations proved, {} refuted, {} unknown",
        preservation.certificate().proved(),
        preservation.certificate().refuted(),
        preservation.certificate().unknown()
    );

    // ---- synthesis evidence ------------------------------------------
    // Two positive examples induce `k(x) -> m(x)`; SMT checks the induced
    // theory. Promotion still belongs to the core synthesis outcome.
    let positives = vec![
        (
            Term::sym("k", [Term::constant("a")]),
            Term::sym("m", [Term::constant("a")]),
        ),
        (
            Term::sym("k", [Term::constant("b")]),
            Term::sym("m", [Term::constant("b")]),
        ),
    ];
    let outcome = synthesize_inverse_with_provenance(
        &positives,
        &[],
        &[],
        &InverseSynthesisConfig::default(),
    )?;
    assert!(matches!(outcome, InverseSynthesisOutcome::Candidate { .. }));
    let integration = attach_synthesis_evidence(
        signature(&[("k", 1), ("m", 1), ("a", 0), ("b", 0)]),
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
        &mut RelationResources::new(&RelationLimits::default()),
        &IntegrationLimits::default(),
    )
    .expect("provenance matches the canonically supplied examples");

    // The core outcome is carried unchanged; solver evidence is attached.
    assert!(std::ptr::eq(integration.core_outcome(), &outcome));
    assert_eq!(integration.contradictions(), 0);
    assert!(integration.promotes());
    for evidence in integration.evidence() {
        // Positive replay is proved, and a lossless clause's reverse law is
        // proved as well. Neither contradicts the candidate.
        assert!(
            matches!(
                evidence,
                SynthesisEvidence::PositiveProved { .. }
                    | SynthesisEvidence::ReversibleLawProved { .. }
            ),
            "unexpected evidence: {evidence:?}"
        );
    }
    println!(
        "synthesis evidence: {} obligations {:?}, {} contradictions, promoted={}",
        integration.certificate().obligations(),
        integration.evidence(),
        integration.contradictions(),
        integration.promotes()
    );
    Ok(())
}
