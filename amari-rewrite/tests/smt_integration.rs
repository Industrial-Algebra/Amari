// SPDX-License-Identifier: MIT OR Apache-2.0

//! Contract tests for solver evidence attached to inverse rewriting
//! (0.25, Task 52).
//!
//! The integration surface is opt-in and never an authority. A completed
//! system proposes candidates; the ORIGINAL directed system's replay stays
//! the only witness authority, so a solver proof of theory equality is
//! reported as supportive evidence and never as a witness. A separating
//! model rejects exactly the candidate it names, and an undecided profile
//! never rejects and never promotes.
//!
//! The tests are grouped by implementation unit: integration vocabulary and
//! limits, candidate records, completion candidate evidence, completion
//! relation preservation, and synthesis evidence.

#![cfg(feature = "smt")]

use amari_rewrite::relation::{RelationLimits, RelationResources};
use amari_rewrite::smt::{
    attach_synthesis_evidence, EquivalenceEvidence, IntegrationLimits, RankedSymbol,
    RefutationSummary, RelationError, Signature, SmtConfig, SmtError, SynthesisEvidence,
    SynthesisIntegration, Z3RelationValidator, Z3RewriteSolver,
};
use amari_rewrite::synthesis::{
    synthesize_inverse, synthesize_inverse_with_provenance, InverseSynthesisConfig,
    InverseSynthesisOutcome, SpecializationConfig,
};
#[cfg(feature = "completion")]
use amari_rewrite::trs::Symbol;
use amari_rewrite::trs::{Rule, Term, TermSystem};
use std::sync::Once;

#[cfg(feature = "completion")]
use amari_rewrite::analysis::Precedence;
#[cfg(feature = "completion")]
use amari_rewrite::completion::inverse::prepare_guidance;
#[cfg(feature = "completion")]
use amari_rewrite::completion::inverse::{
    guided_predecessors, guided_predecessors_with_candidates, CandidateReplay, CompletionGuidance,
    GuidedCandidate, GuidedSearchOutcome, InconclusiveReason,
};
#[cfg(feature = "completion")]
use amari_rewrite::completion::CompletionTrace;
#[cfg(feature = "completion")]
use amari_rewrite::inverse::InverseSearchConfig;
#[cfg(feature = "completion")]
use amari_rewrite::smt::{
    check_completion_preservation, integrate_completion_candidates, CompletionCandidateVerdict,
    CompletionIntegration, PreservationDirection, PreservationOutcome,
};
#[cfg(feature = "completion")]
use amari_rewrite::smt::{CompletionIntegrationCertificate, CompletionPreservation};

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

#[cfg(feature = "completion")]
fn var(name: &str) -> Term {
    Term::var(name)
}

#[cfg(feature = "completion")]
fn checked_rule(lhs: Term, rhs: Term) -> Rule {
    Rule::new(lhs, rhs).expect("checked rule")
}

#[cfg(feature = "completion")]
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

fn validator(
    entries: &[(&str, usize)],
    rules: Vec<Rule>,
    config: SmtConfig,
) -> Z3RelationValidator {
    initialized();
    Z3RelationValidator::new(signature(entries), TermSystem::new(rules), config)
        .expect("admitted validator")
}

fn integration_limits(n: usize) -> IntegrationLimits {
    IntegrationLimits::new(n).expect("valid integration limits")
}

#[cfg(feature = "completion")]
fn precedence(entries: &[(&str, usize)]) -> Precedence {
    Precedence::new(
        entries
            .iter()
            .map(|(name, arity)| (Symbol::new(*name), *arity))
            .collect(),
    )
    .expect("valid precedence")
}

#[cfg(feature = "completion")]
fn guidance(completed: Vec<Rule>) -> CompletionGuidance {
    CompletionGuidance {
        completed: system(completed),
        trace: CompletionTrace::default(),
    }
}

#[cfg(feature = "completion")]
fn search(max_depth: u64, max_states: u64) -> InverseSearchConfig {
    let defaults = InverseSearchConfig::default();
    InverseSearchConfig::new(
        max_depth,
        max_states,
        defaults.max_transitions(),
        defaults.max_term_nodes(),
        defaults.max_term_depth(),
        defaults.max_constraints(),
        defaults.max_groundings(),
        defaults.max_operations(),
        defaults.max_frontier_bytes(),
        defaults.max_trace_bytes(),
    )
    .expect("valid search config")
}

/// A live count-only model summary from a refuting certificate.
#[allow(dead_code)]
fn summary() -> RefutationSummary {
    let base = validator(
        &[("f", 1), ("q", 1), ("a", 0)],
        Vec::new(),
        SmtConfig::default(),
    );
    let certificate = base
        .solver()
        .check_equivalence(&sym("f", &[sym("a", &[])]), &sym("q", &[sym("a", &[])]))
        .expect("refuting certificate");
    match certificate.evidence() {
        EquivalenceEvidence::Refuted(summary) => *summary,
        other => panic!("expected a refuting model, got {other:?}"),
    }
}

/// The frozen 1 ms profile cannot decide 250 quantified axioms over a large
/// term, so one obligation is genuinely undecided.
///
/// Returns the admitted original validator, the target `n`, and the large
/// candidate term the completed system proposes.
#[cfg(feature = "completion")]
fn hard_original_and_candidate() -> (Z3RelationValidator, Term, Term) {
    let mut rules = Vec::new();
    for index in 0..250u32 {
        let variable = var(&format!("x{index}"));
        let mut body = vec![sym(&format!("c{index}"), &[])];
        body.extend(std::iter::repeat_n(variable, 7));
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
        (String::from("n"), 0),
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
    let original = validator(&declarations, rules, config);
    let target = sym("n", &[]);
    (original, target, huge)
}

/// Completion guidance whose only rule is `huge -> n`.
#[cfg(feature = "completion")]
fn hard_guidance(candidate: &Term) -> CompletionGuidance {
    guidance(vec![checked_rule(candidate.clone(), sym("n", &[]))])
}

// ---- U1: integration vocabulary and limits ------------------------------

#[test]
fn integration_limits_tighten_only() {
    assert_eq!(IntegrationLimits::new(1).expect("one").max_obligations(), 1);
    assert_eq!(
        IntegrationLimits::new(IntegrationLimits::MAX_OBLIGATIONS)
            .expect("hard ceiling")
            .max_obligations(),
        IntegrationLimits::MAX_OBLIGATIONS
    );
    assert_eq!(
        IntegrationLimits::default().max_obligations(),
        IntegrationLimits::DEFAULT_OBLIGATIONS
    );
    assert_eq!(IntegrationLimits::default().max_obligations(), 64);
    // Same value: equal, because the type is `Copy` and carries nothing else.
    assert!(!(IntegrationLimits::new(64).expect("64") != IntegrationLimits::default()));
    assert!(IntegrationLimits::new(65).expect("65") != IntegrationLimits::new(64).expect("64"));
}

#[test]
fn integration_limits_reject_zero_and_above_ceiling() {
    assert_eq!(
        IntegrationLimits::new(0),
        Err(SmtError::InvalidLimit {
            resource: "smt integration obligations",
            value: 0,
            ceiling: IntegrationLimits::MAX_OBLIGATIONS,
        })
    );
    assert_eq!(
        IntegrationLimits::new(IntegrationLimits::MAX_OBLIGATIONS + 1),
        Err(SmtError::InvalidLimit {
            resource: "smt integration obligations",
            value: IntegrationLimits::MAX_OBLIGATIONS + 1,
            ceiling: IntegrationLimits::MAX_OBLIGATIONS,
        })
    );
}

// ---- U2: candidate records in `completion::inverse` ---------------------

#[cfg(feature = "completion")]
#[test]
fn candidate_records_reproduce_the_core_outcome() {
    let original = system(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let target = sym("g", &[sym("a", &[])]);
    let config = search(4, 64);

    let mut bundle_resources = RelationResources::new(&RelationLimits::default());
    let bundle = guided_predecessors_with_candidates(
        &original,
        &guidance,
        &target,
        &config,
        &mut bundle_resources,
    )
    .expect("guided scan");
    let mut core_resources = RelationResources::new(&RelationLimits::default());
    let core = guided_predecessors(&original, &guidance, &target, &config, &mut core_resources)
        .expect("core scan");

    assert_eq!(bundle.core_outcome(), &core);
    assert_eq!(
        bundle.candidates(),
        &[GuidedCandidate {
            predecessor: sym("f", &[sym("a", &[])]),
            replay: CandidateReplay::Witness,
        }]
    );
}

#[cfg(feature = "completion")]
#[test]
fn candidate_records_tag_witness_rejection_and_cut() {
    // Witness.
    let original = system(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let target = sym("g", &[sym("a", &[])]);
    let config = search(4, 64);
    let witness_guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let witness = guided_predecessors_with_candidates(
        &original,
        &witness_guidance,
        &target,
        &config,
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("witness scan");
    assert_eq!(witness.candidates()[0].replay, CandidateReplay::Witness);
    assert_eq!(
        witness.core_outcome(),
        &GuidedSearchOutcome::VerifiedWitness {
            path: alloc_terms([sym("f", &[sym("a", &[])]), sym("g", &[sym("a", &[])])]),
            candidates_rejected: Vec::new(),
        }
    );

    // Rejection.
    let target = sym("f", &[sym("a", &[])]);
    let rejection_guidance = guidance(vec![checked_rule(
        sym("g", &[var("x")]),
        sym("f", &[var("x")]),
    )]);
    let rejection = guided_predecessors_with_candidates(
        &original,
        &rejection_guidance,
        &target,
        &config,
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("rejection scan");
    assert_eq!(
        rejection.candidates()[0].replay,
        CandidateReplay::NotDerivable
    );
    assert_eq!(
        rejection.core_outcome(),
        &GuidedSearchOutcome::NoVerifiedWitness {
            candidates_rejected: vec![
                amari_rewrite::completion::inverse::CandidateRejection::NotAnOriginalPredecessor {
                    predecessor: sym("g", &[sym("a", &[])]),
                },
            ],
        }
    );

    // Cut: the replay step bound prunes the frontier, so the candidate is
    // undecided and is never pushed into the rejection vector.
    let original = system(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("g", &[var("x")]), sym("h", &[var("x")])),
    ]);
    let target = sym("h", &[sym("a", &[])]);
    let cut_guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("h", &[var("x")]),
    )]);
    let cut = guided_predecessors_with_candidates(
        &original,
        &cut_guidance,
        &target,
        &search(1, 64),
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("cut scan");
    assert_eq!(cut.candidates()[0].replay, CandidateReplay::Undecided);
    assert_eq!(
        cut.core_outcome(),
        &GuidedSearchOutcome::Inconclusive {
            reason: InconclusiveReason::BudgetCut,
            candidates_rejected: Vec::new(),
        }
    );
}

#[cfg(feature = "completion")]
#[test]
fn candidate_records_are_ordered_and_deduplicated() {
    let original = system(vec![checked_rule(
        sym("k", &[var("x")]),
        sym("l", &[var("x")]),
    )]);
    let guidance = guidance(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("h", &[var("x")]), sym("g", &[var("x")])),
    ]);
    let target = sym("g", &[sym("a", &[])]);
    let config = search(4, 64);

    let first = guided_predecessors_with_candidates(
        &original,
        &guidance,
        &target,
        &config,
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("first scan");
    let second = guided_predecessors_with_candidates(
        &original,
        &guidance,
        &target,
        &config,
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("second scan");

    assert_eq!(first.candidates().len(), 2);
    assert!(first
        .candidates()
        .iter()
        .all(|record| record.replay == CandidateReplay::NotDerivable));
    assert_eq!(first.candidates(), second.candidates());
}

#[cfg(feature = "completion")]
#[test]
fn candidate_records_keep_the_core_budget_behaviour() {
    let original = system(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let target = sym("g", &[sym("a", &[])]);
    let config = search(4, 64);
    // The source-traced baseline is exactly six operations: four backward
    // rule attempts and two forward attempts. Pin both sides of the boundary.
    for (operations, succeeds) in [(6, true), (5, false)] {
        let limits = RelationLimits::new(4096, 64, 4096, operations).expect("tight limits");

        let detailed = guided_predecessors_with_candidates(
            &original,
            &guidance,
            &target,
            &config,
            &mut RelationResources::new(&limits),
        );
        let core = guided_predecessors(
            &original,
            &guidance,
            &target,
            &config,
            &mut RelationResources::new(&limits),
        );

        assert_eq!(detailed.is_ok(), succeeds);
        assert_eq!(core.is_ok(), succeeds);
        assert_eq!(
            detailed.ok().map(|bundle| bundle.into_core_outcome()),
            core.ok()
        );
    }
}

#[cfg(feature = "completion")]
#[test]
fn completion_admits_guidance_and_target_before_hashing() {
    let original = validator(
        &[("h", 1), ("a", 0), ("b", 0), ("c", 0)],
        vec![],
        SmtConfig::default(),
    );
    let deep = (0..70).fold(sym("c", &[]), |term, _| sym("h", &[term]));
    let bad_guidance = guidance(vec![checked_rule(sym("b", &[]), deep.clone())]);
    let error = integrate_completion_candidates(
        &original,
        &bad_guidance,
        &sym("a", &[]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("deep guidance must be rejected before hashing");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "term depth",
            ..
        })
    ));

    let error = integrate_completion_candidates(
        &original,
        &guidance(vec![]),
        &deep,
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("a zero-candidate scan still admits the target first");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "term depth",
            ..
        })
    ));
}

#[cfg(feature = "completion")]
#[test]
fn unused_guidance_still_requires_smt_admission() {
    let original = validator(&[("a", 0)], vec![], SmtConfig::default());
    let error = integrate_completion_candidates(
        &original,
        &guidance(vec![checked_rule(sym("z", &[]), sym("z", &[]))]),
        &sym("a", &[]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("undeclared guidance cannot receive a certificate hash");
    assert!(matches!(
        error,
        RelationError::Smt(SmtError::UndeclaredSymbol { .. })
    ));
}

#[cfg(feature = "completion")]
#[test]
fn zero_candidates_still_admit_the_target() {
    let original = validator(&[("a", 0)], vec![], SmtConfig::default());
    let error = integrate_completion_candidates(
        &original,
        &guidance(vec![]),
        &sym("z", &[]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("zero candidates do not bypass target admission");
    assert!(matches!(
        error,
        RelationError::Smt(SmtError::UndeclaredSymbol { .. })
    ));
}

#[cfg(feature = "completion")]
#[test]
fn target_admission_counts_one_term_at_the_exact_bound() {
    let original = validator(
        &[("a", 0), ("b", 0), ("f", 1)],
        vec![checked_rule(sym("a", &[]), sym("f", &[sym("b", &[])]))],
        SmtConfig::default()
            .with_term_nodes(3)
            .expect("three nodes"),
    );
    let integration = integrate_completion_candidates(
        &original,
        &guidance(vec![checked_rule(
            sym("a", &[]),
            sym("f", &[sym("b", &[])]),
        )]),
        &sym("f", &[sym("b", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("one target term and the real query both fit three nodes");
    assert!(integration.promotes());
}

#[cfg(feature = "completion")]
#[test]
fn literal_fingerprints_are_operation_bounded() {
    let run = |name: &str| {
        let original = validator(&[("a", 0), (name, 0)], vec![], SmtConfig::default());
        integrate_completion_candidates(
            &original,
            &guidance(vec![checked_rule(sym(name, &[]), sym(name, &[]))]),
            &sym("a", &[]),
            &search(4, 64),
            &mut RelationResources::new(
                &RelationLimits::new(4096, 64, 4096, 400).expect("400 operations"),
            ),
            &integration_limits(8),
        )
    };
    run("z").expect("the short-name fingerprint fits 400 operations");
    let large = "z".repeat(256);
    let error = run(&large).expect_err("the large-name fingerprint exceeds 400 operations");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
}

#[cfg(feature = "completion")]
#[test]
fn result_fingerprints_are_admitted_before_solver_work() {
    let original = validator(
        &[("a", 0), ("b", 0)],
        vec![checked_rule(sym("a", &[]), sym("b", &[]))],
        SmtConfig::default(),
    );
    let error = integrate_completion_candidates(
        &original,
        &guidance(vec![checked_rule(sym("a", &[]), sym("b", &[]))]),
        &sym("b", &[]),
        &search(2, 64),
        &mut RelationResources::new(
            &RelationLimits::new(4096, 64, 4096, 283).expect("283 operations"),
        ),
        &integration_limits(8),
    )
    .expect_err("all result fingerprints must be funded before solver entry");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        })
    ));
}

// ---- U3: completion candidate integration -------------------------------

#[cfg(feature = "completion")]
fn witness_fixture() -> CompletionIntegration {
    let original = validator(
        &[("f", 1), ("g", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    let guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    integrate_completion_candidates(
        &original,
        &guidance,
        &sym("g", &[sym("a", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("completion integration")
}

#[cfg(feature = "completion")]
#[test]
fn replayed_candidate_is_a_witness_with_proved_support() {
    let integration = witness_fixture();
    assert_eq!(
        integration.candidates(),
        &[CompletionCandidateVerdict::Witness {
            predecessor: sym("f", &[sym("a", &[])]),
            support: amari_rewrite::smt::SolverSupport::Proved,
        }]
    );
    assert!(integration.promotes());
    assert_eq!(
        integration.core_witness(),
        Some(&[sym("f", &[sym("a", &[])]), sym("g", &[sym("a", &[])])][..])
    );
    assert_eq!(integration.refuted_candidates(), 0);
    assert_eq!(integration.unknown_candidates(), 0);
    let certificate = integration.certificate();
    assert_eq!(certificate.candidates(), 1);
    assert_eq!(certificate.obligations(), 1);
    assert_eq!(certificate.proved(), 1);
    assert_eq!(certificate.refuted(), 0);
    assert_eq!(certificate.unknown(), 0);
}

#[cfg(feature = "completion")]
#[test]
fn theory_equal_candidate_without_derivation_is_not_a_witness() {
    let original = validator(
        &[("f", 1), ("g", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    // The completed system inverts the original equation, so `g(a)` is
    // theory-equal to the target `f(a)` while the ORIGINAL directed system
    // cannot derive it.
    let guidance = guidance(vec![checked_rule(
        sym("g", &[var("x")]),
        sym("f", &[var("x")]),
    )]);
    let integration = integrate_completion_candidates(
        &original,
        &guidance,
        &sym("f", &[sym("a", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("completion integration");

    assert_eq!(
        integration.candidates(),
        &[CompletionCandidateVerdict::TheoryEqualWithoutDerivation {
            predecessor: sym("g", &[sym("a", &[])]),
        }]
    );
    assert!(!integration.promotes());
    assert!(matches!(
        integration.core_outcome(),
        GuidedSearchOutcome::NoVerifiedWitness { .. }
    ));
    // The solver proved equality and that changed nothing.
    assert_eq!(integration.certificate().proved(), 1);
    assert_eq!(integration.certificate().refuted(), 0);
}

#[cfg(feature = "completion")]
#[test]
fn separating_model_refutes_only_the_affected_candidate() {
    let original = validator(
        &[("f", 1), ("g", 1), ("q", 1), ("h", 1), ("a", 0)],
        vec![
            checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
            checked_rule(sym("q", &[var("x")]), sym("h", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let guidance = guidance(vec![
        checked_rule(sym("f", &[var("x")]), sym("q", &[var("x")])),
        checked_rule(sym("h", &[var("x")]), sym("q", &[var("x")])),
    ]);
    let integration = integrate_completion_candidates(
        &original,
        &guidance,
        &sym("q", &[sym("a", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("completion integration");

    assert_eq!(integration.candidates().len(), 2);
    let refuted = integration
        .candidates()
        .iter()
        .find_map(|verdict| match verdict {
            CompletionCandidateVerdict::Refuted {
                predecessor,
                summary,
            } => Some((predecessor, summary)),
            _ => None,
        })
        .expect("one concrete refutation");
    assert_eq!(refuted.0, &sym("f", &[sym("a", &[])]));
    assert_eq!(refuted.1.free_variables(), 0);
    assert!(integration.candidates().iter().any(|verdict| matches!(
        verdict,
        CompletionCandidateVerdict::TheoryEqualWithoutDerivation { predecessor }
            if predecessor == &sym("h", &[sym("a", &[])])
    )));
    assert!(!integration.promotes());
    assert_eq!(integration.refuted_candidates(), 1);
    assert_eq!(integration.certificate().proved(), 1);
    // Core's own rejection list is untouched.
    assert_eq!(
        integration.core_outcome(),
        &GuidedSearchOutcome::NoVerifiedWitness {
            candidates_rejected: vec![
                amari_rewrite::completion::inverse::CandidateRejection::NotAnOriginalPredecessor {
                    predecessor: sym("f", &[sym("a", &[])]),
                },
                amari_rewrite::completion::inverse::CandidateRejection::NotAnOriginalPredecessor {
                    predecessor: sym("h", &[sym("a", &[])]),
                },
            ],
        }
    );
}

#[cfg(feature = "completion")]
#[test]
fn undecided_candidate_is_unverified_and_never_rejected() {
    let (original, target, candidate) = hard_original_and_candidate();
    let guidance = hard_guidance(&candidate);
    let integration = integrate_completion_candidates(
        &original,
        &guidance,
        &target,
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("completion integration");

    let [verdict] = integration.candidates() else {
        panic!("the 1 ms profile decided the candidate: {:?}", integration);
    };
    match verdict {
        CompletionCandidateVerdict::Unverified {
            predecessor,
            reason,
        } => {
            assert_eq!(predecessor, &candidate);
            assert!(matches!(
                reason,
                amari_rewrite::smt::UnknownReason::Timeout
                    | amari_rewrite::smt::UnknownReason::Incomplete
            ));
        }
        other => panic!("the frozen 1 ms profile decided the obligation: {other:?}"),
    }
    assert_eq!(integration.unknown_candidates(), 1);
    assert_eq!(integration.refuted_candidates(), 0);
    assert!(!integration.promotes());
    assert!(matches!(
        integration.core_outcome(),
        GuidedSearchOutcome::NoVerifiedWitness { .. }
    ));
}

#[cfg(feature = "completion")]
#[test]
fn completion_integration_preserves_the_core_outcome() {
    // Witness, rejected, and cut fixtures: equality of the FULL value.
    let witness_original = system(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let witness_guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let witness_target = sym("g", &[sym("a", &[])]);

    let rejected_guidance = guidance(vec![checked_rule(
        sym("g", &[var("x")]),
        sym("f", &[var("x")]),
    )]);
    let rejected_target = sym("f", &[sym("a", &[])]);

    let cut_original = system(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("g", &[var("x")]), sym("h", &[var("x")])),
    ]);
    let cut_guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("h", &[var("x")]),
    )]);
    let cut_target = sym("h", &[sym("a", &[])]);

    let cases: [(&TermSystem, &CompletionGuidance, &Term, InverseSearchConfig); 3] = [
        (
            &witness_original,
            &witness_guidance,
            &witness_target,
            search(4, 64),
        ),
        (
            &witness_original,
            &rejected_guidance,
            &rejected_target,
            search(4, 64),
        ),
        (&cut_original, &cut_guidance, &cut_target, search(1, 64)),
    ];
    let validators: [Z3RelationValidator; 3] = [
        validator(
            &[("f", 1), ("g", 1), ("a", 0)],
            witness_original.rules().to_vec(),
            SmtConfig::default(),
        ),
        validator(
            &[("f", 1), ("g", 1), ("a", 0)],
            witness_original.rules().to_vec(),
            SmtConfig::default(),
        ),
        validator(
            &[("f", 1), ("g", 1), ("h", 1), ("a", 0)],
            cut_original.rules().to_vec(),
            SmtConfig::default(),
        ),
    ];

    for ((original, guidance, target, config), validator) in cases.iter().zip(&validators) {
        let integration = integrate_completion_candidates(
            validator,
            guidance,
            target,
            config,
            &mut RelationResources::new(&RelationLimits::default()),
            &integration_limits(8),
        )
        .expect("completion integration");
        let core = guided_predecessors(
            original,
            guidance,
            target,
            config,
            &mut RelationResources::new(&RelationLimits::default()),
        )
        .expect("core scan");
        assert_eq!(integration.core_outcome(), &core);
    }
}

#[cfg(feature = "completion")]
#[test]
fn completion_integration_certificate_binds_every_identity() {
    let entries = [("f", 1), ("g", 1), ("h", 1), ("a", 0)];
    let base_rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let base_guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let target = sym("g", &[sym("a", &[])]);

    let run = |entries: &[(&str, usize)],
               rules: Vec<Rule>,
               guidance: &CompletionGuidance,
               config: SmtConfig,
               config_search: InverseSearchConfig|
     -> CompletionIntegration {
        let original = validator(entries, rules, config);
        integrate_completion_candidates(
            &original,
            guidance,
            &target,
            &config_search,
            &mut RelationResources::new(&RelationLimits::default()),
            &integration_limits(8),
        )
        .expect("completion integration")
    };

    let base = run(
        &entries,
        base_rules.clone(),
        &base_guidance,
        SmtConfig::default(),
        search(4, 64),
    );
    let extra_rule = run(
        &entries,
        vec![
            base_rules[0].clone(),
            checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")])),
        ],
        &base_guidance,
        SmtConfig::default(),
        search(4, 64),
    );
    let extra_completed = run(
        &entries,
        base_rules.clone(),
        &guidance(vec![
            checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
            checked_rule(sym("h", &[var("x")]), sym("g", &[var("x")])),
        ]),
        SmtConfig::default(),
        search(4, 64),
    );
    let other_profile = run(
        &entries,
        base_rules.clone(),
        &base_guidance,
        SmtConfig::new(5_000).expect("5 s"),
        search(4, 64),
    );
    let deeper = run(
        &entries,
        base_rules.clone(),
        &base_guidance,
        SmtConfig::default(),
        search(5, 64),
    );

    let base_certificate: &CompletionIntegrationCertificate = base.certificate();
    let extra_rule_certificate = extra_rule.certificate();
    let extra_completed_certificate = extra_completed.certificate();
    let other_profile_certificate = other_profile.certificate();

    assert_ne!(
        base_certificate.system_hash(),
        extra_rule_certificate.system_hash()
    );
    assert_ne!(
        base_certificate.completed_hash(),
        extra_completed_certificate.completed_hash()
    );
    assert_ne!(
        base_certificate.config_hash(),
        other_profile_certificate.config_hash()
    );
    assert_ne!(
        base_certificate.profile_hash(),
        other_profile_certificate.profile_hash()
    );
    for other in [
        extra_rule_certificate,
        extra_completed_certificate,
        other_profile_certificate,
    ] {
        assert_eq!(base_certificate.signature_hash(), other.signature_hash());
        assert_eq!(base_certificate.target_hash(), other.target_hash());
    }
    assert_eq!(base_certificate.max_depth(), 4);
    assert_eq!(deeper.certificate().max_depth(), 5);
    assert_ne!(base_certificate.digest(), deeper.certificate().digest());

    // A different candidate set changes the evidence digest, and the same
    // fixture run twice is stable.
    assert_ne!(
        base_certificate.evidence_hash(),
        extra_completed_certificate.evidence_hash()
    );
    let repeat = run(
        &entries,
        base_rules,
        &base_guidance,
        SmtConfig::default(),
        search(4, 64),
    );
    assert_eq!(
        base_certificate.evidence_hash(),
        repeat.certificate().evidence_hash()
    );
    assert_eq!(base_certificate.digest(), repeat.certificate().digest());
}

#[cfg(feature = "completion")]
#[test]
fn completion_integration_evidence_carries_no_raw_solver_text() {
    let integration = witness_fixture();
    for rendered in [
        format!("{integration:?}"),
        format!("{:?}", integration.certificate()),
        format!("{:?}", integration.candidates()),
    ] {
        for forbidden in [
            "define-fun",
            "declare-fun",
            "check-sat",
            "assert",
            "?",
            "\n",
        ] {
            assert!(
                !rendered.contains(forbidden),
                "integration debug output leaked {forbidden}: {rendered}"
            );
        }
    }
}

#[cfg(feature = "completion")]
#[test]
fn completion_integration_rejects_obligations_above_the_ceiling() {
    assert!(IntegrationLimits::new(0).is_err());

    let original = validator(
        &[("f", 1), ("g", 1), ("h", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    let guidance = guidance(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("h", &[var("x")]), sym("g", &[var("x")])),
    ]);
    let error = integrate_completion_candidates(
        &original,
        &guidance,
        &sym("g", &[sym("a", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(1),
    )
    .expect_err("two candidates exceed a one-obligation ceiling");
    assert_eq!(
        error,
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt integration obligations",
            limit: 1,
        })
    );
}

#[cfg(feature = "completion")]
#[test]
fn undeclared_candidate_symbols_are_a_typed_setup_error() {
    let original = validator(
        &[("f", 1), ("g", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    let guidance = guidance(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("z", &[var("x")]),
    )]);
    let error = integrate_completion_candidates(
        &original,
        &guidance,
        &sym("z", &[sym("a", &[])]),
        &search(4, 64),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("the candidate query applies an undeclared symbol");
    assert!(
        matches!(
            error,
            RelationError::Smt(SmtError::UndeclaredSymbol { arity: 1, .. })
        ),
        "expected a typed undeclared-symbol rejection, got {error:?}"
    );
}

#[cfg(feature = "completion")]
#[test]
fn completion_certificate_distinguishes_literal_guidance_and_budget_cut() {
    let original = validator(
        &[("f", 2), ("g", 2), ("h", 1)],
        vec![
            checked_rule(sym("f", &[var("x"), var("y")]), sym("h", &[var("x")])),
            checked_rule(sym("g", &[var("x"), var("y")]), sym("h", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let make_guidance = |erased: &str| {
        guidance(vec![
            checked_rule(
                sym("f", &[var("x"), var("y")]),
                sym("g", &[var("x"), var("y")]),
            ),
            checked_rule(
                sym("f", &[var("x"), var(erased)]),
                sym("g", &[var("x"), var("x")]),
            ),
            checked_rule(sym("g", &[var("x"), var("y")]), sym("h", &[var("x")])),
        ])
    };
    let target = sym("g", &[var("V"), var("V")]);
    let first = integrate_completion_candidates(
        &original,
        &make_guidance("V"),
        &target,
        &search(2, 1),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("first guidance");
    let second = integrate_completion_candidates(
        &original,
        &make_guidance("W"),
        &target,
        &search(2, 1),
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect("renamed guidance");

    assert!(matches!(
        first.core_outcome(),
        GuidedSearchOutcome::NoVerifiedWitness { .. }
    ));
    assert!(matches!(
        second.core_outcome(),
        GuidedSearchOutcome::Inconclusive {
            reason: InconclusiveReason::BudgetCut,
            ..
        }
    ));
    assert_ne!(
        first.certificate().guidance_fingerprint(),
        second.certificate().guidance_fingerprint()
    );
    assert_ne!(
        first.certificate().core_hash(),
        second.certificate().core_hash()
    );
    assert_ne!(first.certificate().digest(), second.certificate().digest());
}

#[cfg(feature = "completion")]
#[test]
fn completion_certificate_binds_literal_candidate_sharing() {
    let original = validator(
        &[("g", 2), ("k", 2), ("h", 1)],
        vec![
            checked_rule(sym("g", &[var("x"), var("y")]), sym("h", &[var("x")])),
            checked_rule(sym("k", &[var("x"), var("y")]), sym("h", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let guidance = guidance(vec![
        checked_rule(
            sym("g", &[var("x"), var("E")]),
            sym("g", &[var("x"), var("x")]),
        ),
        checked_rule(
            sym("g", &[var("x"), var("F")]),
            sym("g", &[var("x"), var("x")]),
        ),
        checked_rule(
            sym("k", &[var("x"), var("F")]),
            sym("g", &[var("x"), var("x")]),
        ),
    ]);
    let run = |target: &Term| {
        integrate_completion_candidates(
            &original,
            &guidance,
            target,
            &search(1, 64),
            &mut RelationResources::new(&RelationLimits::default()),
            &integration_limits(8),
        )
        .expect("literal candidate integration")
    };
    let first = run(&sym("g", &[var("E"), var("E")]));
    let second = run(&sym("g", &[var("T"), var("T")]));

    assert_ne!(
        first.candidates(),
        second.candidates(),
        "the ordered candidate lists differ in literal variable sharing"
    );
    assert_ne!(
        first.certificate().target_fingerprint(),
        second.certificate().target_fingerprint()
    );
    assert_ne!(
        first.certificate().evidence_hash(),
        second.certificate().evidence_hash()
    );
    assert_ne!(first.certificate().digest(), second.certificate().digest());
}

// ---- U4: completion relation preservation -------------------------------

#[cfg(feature = "completion")]
fn completed_system(original: &TermSystem, ordering: &[(&str, usize)]) -> Option<TermSystem> {
    prepare_guidance(
        original,
        precedence(ordering),
        &mut RelationResources::new(&RelationLimits::default()),
    )
    .expect("completion run")
    .map(|guidance| guidance.completed)
}

#[cfg(feature = "completion")]
#[test]
fn convergent_completion_preserves_the_equational_theory() {
    let original = system(vec![checked_rule(
        sym("f", &[var("x")]),
        sym("g", &[var("x")]),
    )]);
    let completed = completed_system(&original, &[("f", 1), ("g", 1)]).expect("convergent");
    assert_eq!(completed.rules().len(), 1);

    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let original_validator = validator(&entries, original.rules().to_vec(), SmtConfig::default());
    let completed_validator = validator(&entries, completed.rules().to_vec(), SmtConfig::default());
    let preservation = check_completion_preservation(
        &original_validator,
        &completed_validator,
        &integration_limits(8),
    )
    .expect("preservation check");

    assert_eq!(preservation.outcome(), &PreservationOutcome::Preserved);
    assert!(preservation.is_preserved());
    assert_eq!(preservation.rules().len(), 2);
    assert!(preservation
        .rules()
        .iter()
        .all(|rule| rule.support.is_proved()));
    let certificate = preservation.certificate();
    assert_eq!(certificate.obligations(), 2);
    assert_eq!(certificate.proved(), 2);
    assert_eq!(certificate.original_rules(), 1);
    assert_eq!(certificate.completed_rules(), 1);
}

#[cfg(feature = "completion")]
#[test]
fn added_rule_is_proved_under_the_original_axioms() {
    let original = system(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")])),
    ]);
    let completed = completed_system(&original, &[("f", 1), ("g", 1), ("h", 1)])
        .expect("convergent completion");
    // Completion adds the critical pair `g -> h`.
    assert_eq!(completed.rules().len(), 3);

    let entries = [("f", 1), ("g", 1), ("h", 1), ("a", 0)];
    let original_validator = validator(&entries, original.rules().to_vec(), SmtConfig::default());
    let completed_validator = validator(&entries, completed.rules().to_vec(), SmtConfig::default());
    let preservation = check_completion_preservation(
        &original_validator,
        &completed_validator,
        &integration_limits(8),
    )
    .expect("preservation check");

    assert!(preservation.is_preserved());
    assert_eq!(preservation.rules().len(), 5);
    assert!(preservation
        .rules()
        .iter()
        .all(|rule| rule.support.is_proved()));
}

#[cfg(feature = "completion")]
#[test]
fn unrelated_equation_is_refuted_with_a_concrete_counterexample() {
    let entries = [("f", 1), ("g", 1), ("h", 1), ("a", 0)];
    let original = validator(
        &entries,
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    let completed = validator(
        &entries,
        vec![checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")]))],
        SmtConfig::default(),
    );
    let preservation = check_completion_preservation(&original, &completed, &integration_limits(8))
        .expect("preservation check");

    let PreservationOutcome::Refuted {
        direction,
        rule_index,
        ..
    } = preservation.outcome()
    else {
        panic!(
            "expected a concrete counterexample, got {:?}",
            preservation.outcome()
        );
    };
    assert_eq!(*direction, PreservationDirection::CompletedUnderOriginal);
    assert_eq!(*rule_index, 0);
    assert!(preservation.rules()[0].support.is_refuted());
    assert!(!preservation.is_preserved());
    // Both directions separate `f`, `g`, and `h`.
    assert_eq!(preservation.certificate().refuted(), 2);
}

#[cfg(feature = "completion")]
#[test]
fn preservation_refutation_takes_precedence_over_unknown() {
    let entries = [
        ("f", 1),
        ("g", 1),
        ("h", 1),
        ("k", 1),
        ("l", 1),
        ("m", 1),
        ("a", 0),
    ];
    let original = validator(
        &entries,
        vec![
            checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
            checked_rule(sym("k", &[var("x")]), sym("l", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let completed = validator(
        &entries,
        vec![
            checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")])),
            checked_rule(sym("k", &[var("x")]), sym("m", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let preservation = check_completion_preservation(&original, &completed, &integration_limits(8))
        .expect("preservation check");

    assert_eq!(
        preservation.outcome(),
        &PreservationOutcome::Refuted {
            direction: PreservationDirection::CompletedUnderOriginal,
            rule_index: 0,
            summary: match preservation.rules()[0].support {
                amari_rewrite::smt::SolverSupport::Refuted(summary) => summary,
                other => panic!("expected a refuted first rule, got {other:?}"),
            },
        }
    );
    // Nothing is hidden: every obligation keeps its own support record.
    assert_eq!(preservation.rules().len(), 4);
    assert!(preservation
        .rules()
        .iter()
        .all(|rule| rule.support.is_refuted()));
}

#[cfg(feature = "completion")]
#[test]
fn preservation_certificate_binds_both_systems_and_profiles() {
    let entries = [("f", 1), ("g", 1), ("h", 1), ("k", 1), ("a", 0)];
    let base_original_rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let base_completed_rules = base_original_rules.clone();
    let build = |original_rules: Vec<Rule>,
                 completed_rules: Vec<Rule>,
                 original_config: SmtConfig,
                 completed_config: SmtConfig|
     -> CompletionPreservation {
        let original = validator(&entries, original_rules, original_config);
        let completed = validator(&entries, completed_rules, completed_config);
        check_completion_preservation(&original, &completed, &integration_limits(8))
            .expect("preservation check")
    };

    let base = build(
        base_original_rules.clone(),
        base_completed_rules.clone(),
        SmtConfig::default(),
        SmtConfig::default(),
    );
    let extra_completed = build(
        base_original_rules.clone(),
        vec![
            base_completed_rules[0].clone(),
            checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")])),
        ],
        SmtConfig::default(),
        SmtConfig::default(),
    );
    let extra_original = build(
        vec![
            base_original_rules[0].clone(),
            checked_rule(sym("k", &[var("x")]), sym("g", &[var("x")])),
        ],
        base_completed_rules.clone(),
        SmtConfig::default(),
        SmtConfig::default(),
    );
    let other_completed_profile = build(
        base_original_rules,
        base_completed_rules,
        SmtConfig::default(),
        SmtConfig::new(5_000).expect("5 s"),
    );

    assert_ne!(
        base.certificate().completed_system_hash(),
        extra_completed.certificate().completed_system_hash()
    );
    assert_eq!(
        base.certificate().original_system_hash(),
        extra_completed.certificate().original_system_hash()
    );
    assert_ne!(
        base.certificate().original_system_hash(),
        extra_original.certificate().original_system_hash()
    );
    assert_eq!(
        base.certificate().completed_system_hash(),
        extra_original.certificate().completed_system_hash()
    );
    // Only the reconfigured side's identity moves.
    assert_ne!(
        base.certificate().completed_config_hash(),
        other_completed_profile
            .certificate()
            .completed_config_hash()
    );
    assert_ne!(
        base.certificate().completed_profile_hash(),
        other_completed_profile
            .certificate()
            .completed_profile_hash()
    );
    assert_eq!(
        base.certificate().original_config_hash(),
        other_completed_profile.certificate().original_config_hash()
    );
    assert_eq!(
        base.certificate().original_profile_hash(),
        other_completed_profile
            .certificate()
            .original_profile_hash()
    );
    assert_ne!(
        base.certificate().digest(),
        other_completed_profile.certificate().digest()
    );
}

#[cfg(feature = "completion")]
#[test]
fn preservation_rejects_obligations_above_the_ceiling() {
    let entries = [("f", 1), ("g", 1), ("a", 0)];
    let rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let original = validator(&entries, rules.clone(), SmtConfig::default());
    let completed = validator(&entries, rules, SmtConfig::default());
    let error = check_completion_preservation(&original, &completed, &integration_limits(1))
        .expect_err("two obligations exceed a one-obligation ceiling");
    assert_eq!(
        error,
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt integration obligations",
            limit: 1,
        })
    );
}

#[cfg(feature = "completion")]
fn alloc_terms<const N: usize>(terms: [Term; N]) -> Vec<Term> {
    terms.into_iter().collect()
}

// ---- U5: synthesis integration ------------------------------------------

fn synthesis_config() -> InverseSynthesisConfig {
    let specialization = SpecializationConfig::new(16, 16, 16, RelationLimits::default())
        .expect("specialization config");
    InverseSynthesisConfig::new(specialization, InverseSynthesisConfig::MAX_RESIDUALS)
        .expect("synthesis config")
}

/// Lossless fixture: `k(X) -> m(X)` from two ground instances.
fn lossless_positives() -> Vec<(Term, Term)> {
    vec![
        (sym("k", &[sym("a", &[])]), sym("m", &[sym("a", &[])])),
        (sym("k", &[sym("b", &[])]), sym("m", &[sym("b", &[])])),
    ]
}

/// Erasing fixture: `pair(X, Y) -> snd(X)` erases `Y`.
fn erasing_positives() -> Vec<(Term, Term)> {
    vec![
        (
            sym("pair", &[sym("a", &[]), sym("b", &[])]),
            sym("snd", &[sym("a", &[])]),
        ),
        (
            sym("pair", &[sym("c", &[]), sym("d", &[])]),
            sym("snd", &[sym("c", &[])]),
        ),
    ]
}

const LOSSLESS_SIGNATURE: [(&str, usize); 4] = [("k", 1), ("m", 1), ("a", 0), ("b", 0)];
const FAMILY_SIGNATURE: [(&str, usize); 8] = [
    ("k", 1),
    ("m", 1),
    ("p", 1),
    ("q", 1),
    ("a", 0),
    ("b", 0),
    ("a2", 0),
    ("b2", 0),
];
const ERASING_SIGNATURE: [(&str, usize); 6] = [
    ("pair", 2),
    ("snd", 1),
    ("a", 0),
    ("b", 0),
    ("c", 0),
    ("d", 0),
];

fn attach<'a>(
    entries: &[(&str, usize)],
    config: SmtConfig,
    outcome: &'a InverseSynthesisOutcome,
    positives: &[(Term, Term)],
    negatives: &[(Term, Term)],
) -> SynthesisIntegration<'a> {
    initialized();
    attach_synthesis_evidence(
        signature(entries),
        config,
        outcome,
        positives,
        negatives,
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(64),
    )
    .expect("synthesis integration")
}

fn candidate_outcome(
    positives: &[(Term, Term)],
    negatives: &[(Term, Term)],
    residuals: &[(Term, Term)],
) -> InverseSynthesisOutcome {
    let outcome =
        synthesize_inverse_with_provenance(positives, negatives, residuals, &synthesis_config())
            .expect("synthesis run");
    assert!(
        matches!(outcome, InverseSynthesisOutcome::Candidate { .. }),
        "expected a core candidate, got {outcome:?}"
    );
    outcome
}

#[test]
fn validated_candidate_keeps_its_core_outcome() {
    let positives = lossless_positives();
    let outcome = candidate_outcome(&positives, &[], &[]);
    let integration = attach(
        &LOSSLESS_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
    );

    assert!(std::ptr::eq(integration.core_outcome(), &outcome));
    assert!(integration.promotes());
    assert_eq!(integration.contradictions(), 0);

    let InverseSynthesisOutcome::Candidate { evidence, .. } = integration.core_outcome() else {
        panic!("core outcome changed class");
    };
    assert_eq!(evidence.positives(), 2);
    assert!(evidence.forward_replays() >= 2);
    assert_eq!(evidence.reversible_clauses(), 1);
}

#[test]
fn synthesis_admits_examples_and_rules_before_comparison_or_clone() {
    let positives = lossless_positives();
    let outcome = candidate_outcome(&positives, &[], &[]);
    let tight = RelationLimits::new(4096, 1, 4096, 1_000_000).expect("depth one");
    let error = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
        &mut RelationResources::new(&tight),
        &integration_limits(8),
    )
    .expect_err("borrowed examples are admitted before canonical comparison");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "term depth",
            ..
        })
    ));

    let deep = (0..70).fold(sym("a", &[]), |term, _| sym("k", &[term]));
    let mut forged = outcome;
    let InverseSynthesisOutcome::Candidate { rules, .. } = &mut forged else {
        panic!("expected candidate");
    };
    rules[0] = Rule::new_unchecked(deep, sym("a", &[]));
    let error = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &forged,
        &positives,
        &[],
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("an unchecked deep public rule is rejected before clone");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "term depth",
            ..
        })
    ));
}

#[test]
fn synthesis_rejects_unbound_candidate_rules_and_examples() {
    let positives = lossless_positives();
    let outcome = candidate_outcome(&positives, &[], &[]);
    let mut forged = outcome;
    let InverseSynthesisOutcome::Candidate { rules, .. } = &mut forged else {
        panic!("expected candidate");
    };
    rules.clear();
    let error = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &forged,
        &positives,
        &[],
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("cleared public rules cannot inherit core provenance");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::InvalidRule { .. })
    ));

    let positives = lossless_positives();
    let negatives = vec![(sym("k", &[sym("a", &[])]), sym("m", &[sym("b", &[])]))];
    let outcome = candidate_outcome(&positives, &negatives, &[]);
    let error = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("omitting a core negative is a provenance mismatch");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::InvalidRule { .. })
    ));

    let family_positives = vec![
        (sym("k", &[sym("a", &[])]), sym("m", &[sym("a", &[])])),
        (sym("k", &[sym("b", &[])]), sym("m", &[sym("b", &[])])),
        (sym("p", &[sym("a2", &[])]), sym("q", &[sym("a2", &[])])),
        (sym("p", &[sym("b2", &[])]), sym("q", &[sym("b2", &[])])),
    ];
    let original_negatives = [(sym("m", &[sym("a", &[])]), sym("k", &[sym("a", &[])]))];
    let outcome = candidate_outcome(&family_positives, &original_negatives, &[]);
    let substituted = [(sym("k", &[sym("a", &[])]), sym("m", &[sym("b", &[])]))];
    let error = attach_synthesis_evidence(
        signature(&FAMILY_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &family_positives,
        &substituted,
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(8),
    )
    .expect_err("same-count negative substitution changes core provenance");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::InvalidRule { .. })
    ));
}

#[test]
fn base_synthesis_outcome_requires_opt_in_provenance() {
    let positives = lossless_positives();
    let outcome = synthesize_inverse(&positives, &[], &[], &synthesis_config())
        .expect("base synthesis candidate");
    let error = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
        &mut RelationResources::new(
            &RelationLimits::new(4096, 64, 4096, 100).expect("100 operations"),
        ),
        &integration_limits(8),
    )
    .expect_err("base outcomes do not carry integration provenance");
    assert!(matches!(
        error,
        RelationError::Core(amari_rewrite::RewriteError::InvalidRule { .. })
    ));
}

#[test]
fn synthesis_provenance_hashing_is_operation_bounded() {
    let positives = [(sym("a", &[]), sym("b", &[]))];
    let huge = sym(&"Z".repeat(1_000_001), &[]);
    let negatives = [(sym("c", &[]), huge)];
    let error = synthesize_inverse_with_provenance(
        &positives,
        &negatives,
        &[],
        &InverseSynthesisConfig::default(),
    )
    .expect_err("literal provenance cannot exceed the operation ceiling");
    assert!(matches!(
        error,
        amari_rewrite::RewriteError::RelationLimitExceeded {
            resource: "operations",
            ..
        }
    ));
}

#[test]
fn positive_examples_are_theory_consistent_after_forward_replay() {
    let positives = lossless_positives();
    let outcome = candidate_outcome(&positives, &[], &[]);
    let integration = attach(
        &LOSSLESS_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
    );

    // Exactly two positive records, in canonical index order.
    let positive_records: Vec<&SynthesisEvidence> = integration
        .evidence()
        .iter()
        .filter(|record| {
            matches!(
                record,
                SynthesisEvidence::PositiveProved { .. }
                    | SynthesisEvidence::PositiveSeparated { .. }
            )
        })
        .collect();
    assert_eq!(
        positive_records,
        vec![
            &SynthesisEvidence::PositiveProved { positive: 0 },
            &SynthesisEvidence::PositiveProved { positive: 1 },
        ]
    );
    assert!(integration
        .evidence()
        .iter()
        .all(|record| !matches!(record, SynthesisEvidence::PositiveSeparated { .. })));
    assert!(integration
        .evidence()
        .iter()
        .all(|record| !matches!(record, SynthesisEvidence::Undecided { .. })));
    let certificate = integration.certificate();
    assert_eq!(certificate.positives(), 2);
    assert!(certificate.proved() >= 2);
}

#[test]
fn negative_examples_are_separated_by_the_candidate_theory() {
    let positives = lossless_positives();
    let negatives = vec![(sym("k", &[sym("a", &[])]), sym("m", &[sym("b", &[])]))];
    let outcome = candidate_outcome(&positives, &negatives, &[]);
    let integration = attach(
        &LOSSLESS_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &negatives,
    );

    let separated = integration
        .evidence()
        .iter()
        .find_map(|record| match record {
            SynthesisEvidence::NegativeSeparated { negative, summary } => {
                Some((*negative, *summary))
            }
            _ => None,
        })
        .expect("the candidate axioms separate the negative");
    assert_eq!(separated.0, 0);
    assert_eq!(separated.1.free_variables(), 0);
    assert_eq!(integration.contradictions(), 0);
    assert!(integration.promotes());
}

#[test]
fn entailed_negative_rejects_only_the_attributed_clause() {
    let positives = vec![
        (sym("k", &[sym("a", &[])]), sym("m", &[sym("a", &[])])),
        (sym("k", &[sym("b", &[])]), sym("m", &[sym("b", &[])])),
        (sym("p", &[sym("a2", &[])]), sym("q", &[sym("a2", &[])])),
        (sym("p", &[sym("b2", &[])]), sym("q", &[sym("b2", &[])])),
    ];
    // The REVERSE of a positive: directed replay cannot reproduce it, while
    // the candidate's equations entail it.
    let negatives = vec![(sym("m", &[sym("a", &[])]), sym("k", &[sym("a", &[])]))];
    let outcome = candidate_outcome(&positives, &negatives, &[]);
    let clauses = match &outcome {
        InverseSynthesisOutcome::Candidate { clauses, .. } => clauses,
        other => panic!("expected a candidate, got {other:?}"),
    };
    let attributed = clauses
        .iter()
        .position(|clause| {
            matches!(clause.forward().lhs(), Term::Sym(symbol, _) if symbol.as_str() == "k")
        })
        .expect("one clause relates k and m");

    let integration = attach(
        &FAMILY_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &negatives,
    );

    let entailed: Vec<&SynthesisEvidence> = integration
        .evidence()
        .iter()
        .filter(|record| matches!(record, SynthesisEvidence::NegativeEntailed { .. }))
        .collect();
    assert_eq!(entailed.len(), 1);
    assert_eq!(
        entailed[0],
        &SynthesisEvidence::NegativeEntailed {
            negative: 0,
            clause: Some(attributed),
        }
    );
    assert_eq!(integration.contradictions(), 1);
    assert!(!integration.promotes());
    // The other clause carries no entailed-negative record.
    assert!(!integration.evidence().iter().any(|record| matches!(
        record,
        SynthesisEvidence::NegativeEntailed { clause: Some(index), .. } if *index != attributed
    )));
}

#[test]
fn reversible_clause_law_is_proved_from_the_candidate_axioms() {
    let positives = vec![(sym("k", &[sym("a", &[])]), sym("m", &[sym("a", &[])]))];
    let outcome = candidate_outcome(&positives, &[], &[]);
    let integration = attach(
        &LOSSLESS_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
    );

    assert_eq!(
        integration.evidence(),
        &[
            SynthesisEvidence::PositiveProved { positive: 0 },
            SynthesisEvidence::ReversibleLawProved { clause: 0 },
        ]
    );
    assert_eq!(integration.certificate().reversible_clauses(), 1);
}

#[test]
fn erasing_clause_gets_no_reversible_law_claim() {
    let positives = erasing_positives();
    let residuals = positives.clone();
    let outcome = candidate_outcome(&positives, &[], &residuals);
    match &outcome {
        InverseSynthesisOutcome::Candidate { clauses, .. } => {
            assert_eq!(clauses.len(), 1);
            assert!(!clauses[0].is_reversible());
        }
        other => panic!("expected a candidate, got {other:?}"),
    }
    let integration = attach(
        &ERASING_SIGNATURE,
        SmtConfig::default(),
        &outcome,
        &positives,
        &[],
    );

    assert!(!integration
        .evidence()
        .iter()
        .any(|record| matches!(record, SynthesisEvidence::ReversibleLawProved { .. })));
    let certificate = integration.certificate();
    assert_eq!(certificate.reversible_clauses(), 0);
    assert_eq!(certificate.clauses(), 1);
    assert!(integration.promotes());
}

#[test]
fn core_refuted_and_unknown_outcomes_attach_no_solver() {
    let positives = erasing_positives();

    // (a) core `Refuted`: the residual evidence disproves the schema.
    let refuting = vec![(sym("h", &[sym("a", &[])]), sym("snd", &[sym("a", &[])]))];
    let refuted =
        synthesize_inverse(&positives, &[], &refuting, &synthesis_config()).expect("synthesis run");
    assert!(matches!(refuted, InverseSynthesisOutcome::Refuted { .. }));

    // (b) core `Unknown`: an erasing clause with no residual evidence.
    let unknown =
        synthesize_inverse(&positives, &[], &[], &synthesis_config()).expect("synthesis run");
    assert!(matches!(unknown, InverseSynthesisOutcome::Unknown { .. }));

    for outcome in [&refuted, &unknown] {
        let integration = attach(
            &ERASING_SIGNATURE,
            SmtConfig::default(),
            outcome,
            &positives,
            &[],
        );
        assert!(integration.certificate().solver().is_none());
        assert_eq!(integration.certificate().obligations(), 0);
        assert!(integration.evidence().is_empty());
        assert!(!integration.promotes());
        assert!(std::ptr::eq(integration.core_outcome(), outcome));
    }
}

#[test]
fn synthesis_integration_certificate_binds_candidate_system_and_profile() {
    let lossless = lossless_positives();
    let single = candidate_outcome(&lossless, &[], &[]);

    let mut family = lossless.clone();
    family.extend([
        (sym("p", &[sym("a2", &[])]), sym("q", &[sym("a2", &[])])),
        (sym("p", &[sym("b2", &[])]), sym("q", &[sym("b2", &[])])),
    ]);
    let both = candidate_outcome(&family, &[], &[]);

    let base = attach(
        &FAMILY_SIGNATURE,
        SmtConfig::default(),
        &single,
        &lossless,
        &[],
    );
    let extra = attach(&FAMILY_SIGNATURE, SmtConfig::default(), &both, &family, &[]);
    let other_profile = attach(
        &FAMILY_SIGNATURE,
        SmtConfig::new(5_000).expect("5 s"),
        &single,
        &lossless,
        &[],
    );
    let negatives = [(sym("k", &[sym("a", &[])]), sym("m", &[sym("b", &[])]))];
    let negative_outcome = candidate_outcome(&lossless, &negatives, &[]);
    let other_negatives = attach(
        &FAMILY_SIGNATURE,
        SmtConfig::default(),
        &negative_outcome,
        &lossless,
        &negatives,
    );
    let repeat = attach(
        &FAMILY_SIGNATURE,
        SmtConfig::default(),
        &single,
        &lossless,
        &[],
    );

    assert_ne!(
        base.certificate().system_hash(),
        extra.certificate().system_hash()
    );
    assert_ne!(
        base.certificate().config_hash(),
        other_profile.certificate().config_hash()
    );
    assert_ne!(
        base.certificate().profile_hash(),
        other_profile.certificate().profile_hash()
    );
    assert_eq!(
        base.certificate().signature_hash(),
        other_profile.certificate().signature_hash()
    );
    assert_ne!(
        base.certificate().evidence_hash(),
        other_negatives.certificate().evidence_hash()
    );
    assert_eq!(
        base.certificate().system_hash(),
        other_negatives.certificate().system_hash()
    );
    assert_eq!(base.certificate().digest(), repeat.certificate().digest());
    assert_ne!(
        base.certificate().digest(),
        other_profile.certificate().digest()
    );
}

#[test]
fn synthesis_integration_rejects_obligations_above_the_ceiling() {
    let positives = vec![(sym("k", &[sym("a", &[])]), sym("m", &[sym("a", &[])]))];
    let negatives = vec![(sym("k", &[sym("a", &[])]), sym("m", &[sym("b", &[])]))];
    let outcome = candidate_outcome(&positives, &negatives, &[]);

    // One positive, one negative, and one reversible clause: three fixed
    // obligations, so a two-obligation ceiling is already over budget.
    let over = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &positives,
        &negatives,
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(2),
    );
    assert_eq!(
        over.expect_err("three obligations exceed a two-obligation ceiling"),
        RelationError::Smt(SmtError::LimitExceeded {
            resource: "smt integration obligations",
            limit: 2,
        })
    );

    // The ceiling is exact rather than conservative.
    let exact = attach_synthesis_evidence(
        signature(&LOSSLESS_SIGNATURE),
        SmtConfig::default(),
        &outcome,
        &positives,
        &negatives,
        &mut RelationResources::new(&RelationLimits::default()),
        &integration_limits(3),
    )
    .expect("three obligations fit a three-obligation ceiling");
    assert_eq!(exact.certificate().obligations(), 3);
    assert_eq!(exact.certificate().positives(), 1);
    assert_eq!(exact.certificate().negatives(), 1);
    assert_eq!(exact.certificate().reversible_clauses(), 1);
}
