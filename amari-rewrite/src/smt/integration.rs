// SPDX-License-Identifier: MIT OR Apache-2.0

//! Solver evidence attached to core completion and synthesis values (0.25,
//! Task 52).
//!
//! Every entry point here is opt-in and additive. It attaches a second,
//! independent claim to a value the core already decided, and it never acts
//! as an authority:
//!
//! * a completed-system candidate is a WITNESS only through the original
//!   system's replay; a solver proof of theory equality is supportive
//!   evidence, and is reported as
//!   `CompletionCandidateVerdict::TheoryEqualWithoutDerivation` when that
//!   replay found nothing, meaning the candidate → target derivation is absent;
//! * a separating model refutes exactly the candidate, rule, or clause it
//!   names and nothing else;
//! * an undecided obligation ([`SolverSupport::Unknown`]) never rejects and
//!   never promotes.
//!
//! Admission order is normative: the core work runs first under the caller's
//! [`RelationResources`](crate::relation::RelationResources), the obligation
//! count is checked against [`IntegrationLimits`], and only then is any
//! solver object constructed. Nothing here re-derives a candidate, re-runs a
//! replay, or relaxes a core gate.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::RewriteError;

use crate::relation::Sha256Digest;
use crate::trs::{Term, TermSystem};

#[cfg(feature = "completion")]
use super::config::push_text;
use super::config::{count_u64, SmtConfig, SolverProfile};
use super::relation::Z3RelationValidator;
use super::signature::Signature;
use super::{query_hash, system_hash, EquivalenceEvidence, RefutationSummary, SmtError};
use super::{SolverIdentity, UnknownReason};

/// Static resource name for every integration obligation ceiling.
const OBLIGATIONS_RESOURCE: &str = "smt integration obligations";

type AttributionAttempts = Vec<(usize, SolverSupport)>;

// ---- fixed ceilings -----------------------------------------------------

/// Caller-tightenable integration obligation ceiling.
///
/// [`IntegrationLimits::MAX_OBLIGATIONS`] bounds the solver calls one
/// integration entry point may make. [`IntegrationLimits::new`] accepts
/// `1..=512` only, and the ceiling is checked BEFORE any solver object
/// exists, so an over-ceiling call is a typed error rather than a truncated
/// or silently partial run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntegrationLimits {
    max_obligations: usize,
}

impl IntegrationLimits {
    /// Hard ceiling on solver obligations per integration call.
    pub const MAX_OBLIGATIONS: usize = 512;
    /// Default ceiling.
    pub const DEFAULT_OBLIGATIONS: usize = 64;

    /// Construct tightened limits; `0` and above-ceiling values are rejected.
    pub fn new(max_obligations: usize) -> Result<Self, SmtError> {
        if max_obligations == 0 || max_obligations > Self::MAX_OBLIGATIONS {
            return Err(SmtError::InvalidLimit {
                resource: OBLIGATIONS_RESOURCE,
                value: max_obligations,
                ceiling: Self::MAX_OBLIGATIONS,
            });
        }
        Ok(Self { max_obligations })
    }

    /// The configured ceiling.
    pub fn max_obligations(&self) -> usize {
        self.max_obligations
    }
}

impl Default for IntegrationLimits {
    fn default() -> Self {
        Self {
            max_obligations: Self::DEFAULT_OBLIGATIONS,
        }
    }
}

/// Count-only, sanitized solver support attached to one core-verified value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolverSupport {
    /// `axioms AND lhs != rhs` is unsatisfiable: the only supporting proof.
    Proved,
    /// `axioms AND lhs != rhs` is satisfiable: a separating model exists.
    Refuted(RefutationSummary),
    /// The frozen profile did not decide; never a proof, never a rejection.
    Unknown(UnknownReason),
}

impl SolverSupport {
    /// True only for [`Self::Proved`].
    pub fn is_proved(&self) -> bool {
        matches!(self, Self::Proved)
    }

    /// True only for [`Self::Refuted`].
    pub fn is_refuted(&self) -> bool {
        matches!(self, Self::Refuted(_))
    }

    /// True only for [`Self::Unknown`].
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown(_))
    }
}

// ---- frame labels and tags ---------------------------------------------

/// Frame label for the candidate-evidence digest.
#[cfg(feature = "completion")]
const CANDIDATES_FRAME: &str = "amari.smt.completion-candidates/v2";
/// Frame label for the completion-integration digest.
#[cfg(feature = "completion")]
const INTEGRATION_FRAME: &str = "amari.smt.completion-integration/v1";
/// Frame label for the canonical target digest.
#[cfg(feature = "completion")]
const TARGET_FRAME: &str = "amari.smt.integration-target/v1";
/// Frame label for the preservation digest.
#[cfg(feature = "completion")]
const PRESERVATION_FRAME: &str = "amari.smt.completion-preservation/v1";
/// Frame label for one preservation rule's canonical sides.
#[cfg(feature = "completion")]
const PRESERVATION_RULE_FRAME: &str = "amari.smt.preservation-rule/v1";
/// Frame label for the preservation rule-list digest.
#[cfg(feature = "completion")]
const PRESERVATION_RULES_FRAME: &str = "amari.smt.preservation-rules/v1";
/// Frame label for the synthesis-integration digest.
const SYNTHESIS_FRAME: &str = "amari.smt.synthesis-integration/v1";
/// Frame label for the synthesis-evidence digest.
const SYNTHESIS_EVIDENCE_FRAME: &str = "amari.smt.synthesis-evidence/v2";

/// Support tag for a proof.
const SUPPORT_PROVED: u8 = 0;
/// Support tag for a refutation.
const SUPPORT_REFUTED: u8 = 1;
/// Support tag for an undecided obligation.
const SUPPORT_UNKNOWN: u8 = 2;
/// Reason tag for a timeout.
const REASON_TIMEOUT: u8 = 0;
/// Reason tag for incompleteness.
const REASON_INCOMPLETE: u8 = 1;
/// Reason tag for evidence that carries no reason.
const REASON_NONE: u8 = 2;
/// Direction tag for completed-under-original.
#[cfg(feature = "completion")]
const DIRECTION_COMPLETED_UNDER_ORIGINAL: u8 = 0;
/// Direction tag for original-under-completed.
#[cfg(feature = "completion")]
const DIRECTION_ORIGINAL_UNDER_COMPLETED: u8 = 1;
/// Headline tag for a preserved completion.
#[cfg(feature = "completion")]
const PRESERVATION_PRESERVED: u8 = 0;
/// Headline tag for a refuted completion.
#[cfg(feature = "completion")]
const PRESERVATION_REFUTED: u8 = 1;
/// Headline tag for an undecided completion.
#[cfg(feature = "completion")]
const PRESERVATION_UNKNOWN: u8 = 2;
/// Verdict tag for a replayed candidate.
#[cfg(feature = "completion")]
const CANDIDATE_WITNESS: u8 = 0;
/// Verdict tag for a refuted candidate.
#[cfg(feature = "completion")]
const CANDIDATE_REFUTED: u8 = 1;
/// Verdict tag for a theory-equal but non-derivable candidate.
#[cfg(feature = "completion")]
const CANDIDATE_THEORY_EQUAL_WITHOUT_DERIVATION: u8 = 2;
/// Verdict tag for an unverified candidate.
#[cfg(feature = "completion")]
const CANDIDATE_UNVERIFIED: u8 = 3;
/// Verdict tag for an undecided candidate.
#[cfg(feature = "completion")]
const CANDIDATE_UNDECIDED: u8 = 4;
/// Evidence tag for a proved positive example.
const EVIDENCE_POSITIVE_PROVED: u8 = 0;
/// Evidence tag for a separated positive example.
const EVIDENCE_POSITIVE_SEPARATED: u8 = 1;
/// Evidence tag for a separated negative example.
const EVIDENCE_NEGATIVE_SEPARATED: u8 = 2;
/// Evidence tag for an entailed negative example.
const EVIDENCE_NEGATIVE_ENTAILED: u8 = 3;
/// Evidence tag for a proved reversible-clause law.
const EVIDENCE_REVERSIBLE_LAW_PROVED: u8 = 4;
/// Evidence tag for an undecided obligation.
const EVIDENCE_UNDECIDED: u8 = 5;
/// Evidence tag for a refuted reversible-clause law.
const EVIDENCE_REVERSIBLE_LAW_REFUTED: u8 = 6;
/// Kind tag for a positive example.
const KIND_POSITIVE: u8 = 0;
/// Kind tag for a negative example.
const KIND_NEGATIVE: u8 = 1;
/// Kind tag for a clause obligation.
const KIND_CLAUSE: u8 = 2;

/// Pure, total mapping from the frozen three-valued evidence.
///
/// Reused by every obligation, so no path invents a fourth outcome.
fn support_of(evidence: &EquivalenceEvidence) -> SolverSupport {
    match evidence {
        EquivalenceEvidence::Proved => SolverSupport::Proved,
        EquivalenceEvidence::Refuted(summary) => SolverSupport::Refuted(*summary),
        EquivalenceEvidence::Unknown(reason) => SolverSupport::Unknown(*reason),
    }
}

/// Admit a borrowed integration term before comparison, hashing, or clone.
///
/// The core iterative walker enforces node/depth ceilings. A second bounded
/// walk applies the SMT identifier ceiling without changing core synthesis
/// semantics for callers that do not opt into solver evidence.
fn admit_integration_term(
    term: &Term,
    resources: &mut crate::relation::RelationResources,
) -> Result<(), super::RelationError> {
    let limits = crate::relation::RelationLimits::new(
        resources.max_term_nodes(),
        resources.max_term_depth(),
        crate::relation::RelationLimits::MAX_CONSTRAINTS,
        resources.max_operations(),
    )
    .map_err(super::RelationError::Core)?;
    crate::synthesis::admit_term(term, &limits, resources).map_err(super::RelationError::Core)?;
    let mut stack = alloc::vec![term];
    while let Some(current) = stack.pop() {
        resources
            .record_operations(1)
            .map_err(super::RelationError::Core)?;
        let name = match current {
            Term::Var(name) => name.as_str(),
            Term::Sym(name, args) => {
                stack.extend(args.iter());
                name.as_str()
            }
        };
        if name.len() > Signature::MAX_IDENTIFIER_BYTES {
            return Err(super::RelationError::Smt(SmtError::LimitExceeded {
                resource: "identifier bytes",
                limit: Signature::MAX_IDENTIFIER_BYTES,
            }));
        }
    }
    Ok(())
}

#[cfg(feature = "completion")]
fn admit_completion_inputs(
    validator: &Z3RelationValidator,
    guidance: &crate::completion::inverse::CompletionGuidance,
    target: &Term,
    resources: &mut crate::relation::RelationResources,
) -> Result<(), super::RelationError> {
    let rules = guidance.completed.rules();
    if rules.len() > validator.config().max_rules() {
        return Err(super::RelationError::Smt(SmtError::LimitExceeded {
            resource: "rules",
            limit: validator.config().max_rules(),
        }));
    }
    resources
        .record_constraints(rules.len().saturating_add(1))
        .map_err(super::RelationError::Core)?;
    admit_integration_term(target, resources)?;
    for rule in rules {
        admit_integration_term(rule.lhs(), resources)?;
        admit_integration_term(rule.rhs(), resources)?;
    }
    Ok(())
}

#[cfg(feature = "completion")]
fn guidance_fingerprint(
    system: &TermSystem,
    resources: &mut crate::relation::RelationResources,
) -> Result<Sha256Digest, super::RelationError> {
    const FRAME: &str = "amari.smt.completion-guidance-literal/v1";
    let mut payload = Vec::new();
    for rule in system.rules() {
        for term in [rule.lhs(), rule.rhs()] {
            let digest = crate::relation::digest::literal_term_metered(term, resources)
                .map_err(super::RelationError::Core)?;
            payload.extend_from_slice(digest.as_bytes());
        }
    }
    resources
        .record_operations(FRAME.len().saturating_add(4).saturating_add(payload.len()))
        .map_err(super::RelationError::Core)?;
    Ok(Sha256Digest::framed(FRAME, &payload))
}

#[cfg(feature = "completion")]
fn core_outcome_fingerprint(
    outcome: &crate::completion::inverse::GuidedSearchOutcome,
    resources: &mut crate::relation::RelationResources,
) -> Result<Sha256Digest, super::RelationError> {
    use crate::completion::inverse::{CandidateRejection, GuidedSearchOutcome, InconclusiveReason};

    fn push_rejections(
        payload: &mut Vec<u8>,
        rejections: &[CandidateRejection],
        resources: &mut crate::relation::RelationResources,
    ) -> Result<(), super::RelationError> {
        payload.extend_from_slice(&count_u64(rejections.len()).to_le_bytes());
        for rejection in rejections {
            match rejection {
                CandidateRejection::NotAnOriginalPredecessor { predecessor } => {
                    payload.push(0);
                    let digest =
                        crate::relation::digest::literal_term_metered(predecessor, resources)
                            .map_err(super::RelationError::Core)?;
                    payload.extend_from_slice(digest.as_bytes());
                }
            }
        }
        Ok(())
    }

    let mut payload = Vec::new();
    match outcome {
        GuidedSearchOutcome::VerifiedWitness {
            path,
            candidates_rejected,
        } => {
            payload.push(0);
            payload.extend_from_slice(&count_u64(path.len()).to_le_bytes());
            for term in path {
                let digest = crate::relation::digest::literal_term_metered(term, resources)
                    .map_err(super::RelationError::Core)?;
                payload.extend_from_slice(digest.as_bytes());
            }
            push_rejections(&mut payload, candidates_rejected, resources)?;
        }
        GuidedSearchOutcome::NoVerifiedWitness {
            candidates_rejected,
        } => {
            payload.push(1);
            push_rejections(&mut payload, candidates_rejected, resources)?;
        }
        GuidedSearchOutcome::Inconclusive {
            reason,
            candidates_rejected,
        } => {
            payload.push(2);
            payload.push(match reason {
                InconclusiveReason::NoCandidatesGenerated => 0,
                InconclusiveReason::BudgetCut => 1,
            });
            push_rejections(&mut payload, candidates_rejected, resources)?;
        }
    }
    resources
        .record_operations(
            "amari.smt.completion-core-outcome/v1"
                .len()
                .saturating_add(4)
                .saturating_add(payload.len()),
        )
        .map_err(super::RelationError::Core)?;
    Ok(Sha256Digest::framed(
        "amari.smt.completion-core-outcome/v1",
        &payload,
    ))
}

fn invalid_synthesis_provenance(message: &'static str) -> super::RelationError {
    super::RelationError::Core(RewriteError::InvalidRule {
        message: String::from(message),
    })
}

/// Append a support tag, plus the reason tag when the support is undecided.
fn push_support(payload: &mut Vec<u8>, support: SolverSupport) {
    let (tag, reason) = match support {
        SolverSupport::Proved => (SUPPORT_PROVED, REASON_NONE),
        SolverSupport::Refuted(_) => (SUPPORT_REFUTED, REASON_NONE),
        SolverSupport::Unknown(reason) => (SUPPORT_UNKNOWN, reason_tag(reason)),
    };
    payload.push(tag);
    payload.push(reason);
}

fn reason_tag(reason: UnknownReason) -> u8 {
    match reason {
        UnknownReason::Timeout => REASON_TIMEOUT,
        UnknownReason::Incomplete => REASON_INCOMPLETE,
    }
}

/// Direction tag of a preservation obligation.
#[cfg(feature = "completion")]
fn direction_tag(direction: PreservationDirection) -> u8 {
    match direction {
        PreservationDirection::CompletedUnderOriginal => DIRECTION_COMPLETED_UNDER_ORIGINAL,
        PreservationDirection::OriginalUnderCompleted => DIRECTION_ORIGINAL_UNDER_COMPLETED,
    }
}

/// Charge one obligation against the ceiling, before the work it meters.
fn reserve_obligation(obligations: usize, limits: &IntegrationLimits) -> Result<(), SmtError> {
    if obligations >= limits.max_obligations() {
        return Err(SmtError::LimitExceeded {
            resource: OBLIGATIONS_RESOURCE,
            limit: limits.max_obligations(),
        });
    }
    Ok(())
}

fn tally(support: SolverSupport, proved: &mut usize, refuted: &mut usize, unknown: &mut usize) {
    match support {
        SolverSupport::Proved => *proved = proved.saturating_add(1),
        SolverSupport::Refuted(_) => *refuted = refuted.saturating_add(1),
        SolverSupport::Unknown(_) => *unknown = unknown.saturating_add(1),
    }
}

/// The four identity digests of an admitted validator.
///
/// `system_hash` is [`system_hash`] over the validator's OWN admitted
/// signature and rule system, never a recomputation from a raw system, so a
/// certificate cannot be issued over an unadmitted system.
#[cfg(feature = "completion")]
#[derive(Clone, Copy, Debug)]
struct ValidatorIdentity {
    signature: Sha256Digest,
    system: Sha256Digest,
    config: Sha256Digest,
    profile: Sha256Digest,
}

#[cfg(feature = "completion")]
fn validator_identity(validator: &Z3RelationValidator) -> ValidatorIdentity {
    ValidatorIdentity {
        signature: validator.signature().digest(),
        system: system_hash(validator.signature(), validator.system()),
        config: validator.config().digest(),
        profile: SolverProfile::digest(validator.config().timeout_ms()),
    }
}

// ---- completion candidate evidence --------------------------------------

/// One per-candidate verdict. Core replay is the only witness authority.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub enum CompletionCandidateVerdict {
    /// Core original-system replay found the derivation; solver support may
    /// be `Proved`, `Unknown`, or (defensively) `Refuted`.
    Witness {
        /// The candidate predecessor.
        predecessor: Term,
        /// Sanitized solver support.
        support: SolverSupport,
    },
    /// Core replay failed within its bound AND the solver produced a
    /// separating model: a concrete refutation of THIS candidate only.
    Refuted {
        /// The rejected candidate predecessor.
        predecessor: Term,
        /// Count-only model summary.
        summary: RefutationSummary,
    },
    /// Core replay failed within its bound while the solver proved theory
    /// equality: supportive evidence, but NOT a witness.
    TheoryEqualWithoutDerivation {
        /// The theory-equal candidate.
        predecessor: Term,
    },
    /// Core replay failed within its bound and the solver did not decide.
    Unverified {
        /// The undecided candidate.
        predecessor: Term,
        /// Why the profile did not decide.
        reason: UnknownReason,
    },
    /// Core replay itself was cut: undecided, never a rejection.
    Undecided {
        /// The undecided candidate.
        predecessor: Term,
        /// Sanitized solver support for the same candidate.
        support: SolverSupport,
    },
}

#[cfg(feature = "completion")]
impl CompletionCandidateVerdict {
    /// The candidate predecessor term.
    pub fn predecessor(&self) -> &Term {
        match self {
            Self::Witness { predecessor, .. }
            | Self::Refuted { predecessor, .. }
            | Self::TheoryEqualWithoutDerivation { predecessor }
            | Self::Unverified { predecessor, .. }
            | Self::Undecided { predecessor, .. } => predecessor,
        }
    }

    /// Solver support when the verdict carries any.
    pub fn support(&self) -> Option<SolverSupport> {
        match self {
            Self::Witness { support, .. } | Self::Undecided { support, .. } => Some(*support),
            Self::Refuted { summary, .. } => Some(SolverSupport::Refuted(*summary)),
            Self::Unverified { reason, .. } => Some(SolverSupport::Unknown(*reason)),
            Self::TheoryEqualWithoutDerivation { .. } => Some(SolverSupport::Proved),
        }
    }

    /// The evidence tag this verdict contributes to the evidence digest.
    fn tag(&self) -> u8 {
        match self {
            Self::Witness { .. } => CANDIDATE_WITNESS,
            Self::Refuted { .. } => CANDIDATE_REFUTED,
            Self::TheoryEqualWithoutDerivation { .. } => CANDIDATE_THEORY_EQUAL_WITHOUT_DERIVATION,
            Self::Unverified { .. } => CANDIDATE_UNVERIFIED,
            Self::Undecided { .. } => CANDIDATE_UNDECIDED,
        }
    }
}

/// Completion candidates with their core replay and solver evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub struct CompletionIntegration {
    core: crate::completion::inverse::GuidedSearchOutcome,
    candidates: Vec<CompletionCandidateVerdict>,
    certificate: CompletionIntegrationCertificate,
}

#[cfg(feature = "completion")]
impl CompletionIntegration {
    /// The unchanged core outcome for the same inputs and budget.
    pub fn core_outcome(&self) -> &crate::completion::inverse::GuidedSearchOutcome {
        &self.core
    }

    /// The core witness derivation, when core found one.
    pub fn core_witness(&self) -> Option<&[Term]> {
        match &self.core {
            crate::completion::inverse::GuidedSearchOutcome::VerifiedWitness { path, .. } => {
                Some(path.as_slice())
            }
            crate::completion::inverse::GuidedSearchOutcome::NoVerifiedWitness { .. }
            | crate::completion::inverse::GuidedSearchOutcome::Inconclusive { .. } => None,
        }
    }

    /// Per-candidate verdicts, in canonical candidate order.
    pub fn candidates(&self) -> &[CompletionCandidateVerdict] {
        &self.candidates
    }

    /// How many candidates a separating model concretely refuted.
    pub fn refuted_candidates(&self) -> usize {
        self.candidates
            .iter()
            .filter(|verdict| matches!(verdict, CompletionCandidateVerdict::Refuted { .. }))
            .count()
    }

    /// How many candidates the profile left undecided.
    pub fn unknown_candidates(&self) -> usize {
        self.candidates
            .iter()
            .filter(|verdict| verdict.support().map(|s| s.is_unknown()).unwrap_or(false))
            .count()
    }

    /// True ONLY when the core outcome is `VerifiedWitness`.
    pub fn promotes(&self) -> bool {
        matches!(
            self.core,
            crate::completion::inverse::GuidedSearchOutcome::VerifiedWitness { .. }
        )
    }

    /// The identity/count certificate.
    pub fn certificate(&self) -> &CompletionIntegrationCertificate {
        &self.certificate
    }
}

/// Counts, tags, and framed digests only: no term text, no model text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub struct CompletionIntegrationCertificate {
    solver: SolverIdentity,
    signature_hash: Sha256Digest,
    system_hash: Sha256Digest,
    completed_hash: Sha256Digest,
    guidance_fingerprint: Sha256Digest,
    core_hash: Sha256Digest,
    config_hash: Sha256Digest,
    profile_hash: Sha256Digest,
    target_hash: Sha256Digest,
    target_fingerprint: Sha256Digest,
    evidence_hash: Sha256Digest,
    candidates: usize,
    obligations: usize,
    proved: usize,
    refuted: usize,
    unknown: usize,
    max_depth: u64,
    max_states: u64,
}

#[cfg(feature = "completion")]
impl CompletionIntegrationCertificate {
    /// The frozen solver selection.
    pub fn solver(&self) -> &SolverIdentity {
        &self.solver
    }

    /// Signature identity of the admitted original system.
    pub fn signature_hash(&self) -> Sha256Digest {
        self.signature_hash
    }

    /// The original (witness-authority) rule-system identity.
    pub fn system_hash(&self) -> Sha256Digest {
        self.system_hash
    }

    /// The completed (candidate-generation) rule-system identity.
    pub fn completed_hash(&self) -> Sha256Digest {
        self.completed_hash
    }

    /// Name-sensitive identity of the guidance used by the search.
    pub fn guidance_fingerprint(&self) -> Sha256Digest {
        self.guidance_fingerprint
    }

    /// Full core outcome identity, including cut reason and replay evidence.
    pub fn core_hash(&self) -> Sha256Digest {
        self.core_hash
    }

    /// Configuration identity.
    pub fn config_hash(&self) -> Sha256Digest {
        self.config_hash
    }

    /// Frozen profile identity.
    pub fn profile_hash(&self) -> Sha256Digest {
        self.profile_hash
    }

    /// Canonical target identity.
    pub fn target_hash(&self) -> Sha256Digest {
        self.target_hash
    }

    /// Literal target identity, preserving variable names and sharing.
    pub fn target_fingerprint(&self) -> Sha256Digest {
        self.target_fingerprint
    }

    /// Ordered digest of `(candidate query digest, verdict tag)` records.
    pub fn evidence_hash(&self) -> Sha256Digest {
        self.evidence_hash
    }

    /// Candidates enumerated by the core scan.
    pub fn candidates(&self) -> usize {
        self.candidates
    }

    /// Solver obligations actually run.
    pub fn obligations(&self) -> usize {
        self.obligations
    }

    /// Obligations whose support was `Proved`.
    pub fn proved(&self) -> usize {
        self.proved
    }

    /// Obligations whose support was `Refuted`.
    pub fn refuted(&self) -> usize {
        self.refuted
    }

    /// Obligations whose support was `Unknown`.
    pub fn unknown(&self) -> usize {
        self.unknown
    }

    /// The search depth bound that generated the candidate set.
    pub fn max_depth(&self) -> u64 {
        self.max_depth
    }

    /// The search state bound that generated the candidate set.
    pub fn max_states(&self) -> u64 {
        self.max_states
    }

    /// Identity and outcome digest.
    ///
    /// Model-dependent witness data is excluded, so two runs with the same
    /// identities and the same verdict classes share a digest.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::new();
        for digest in [
            self.signature_hash,
            self.system_hash,
            self.completed_hash,
            self.guidance_fingerprint,
            self.core_hash,
            self.config_hash,
            self.profile_hash,
            self.target_hash,
            self.target_fingerprint,
            self.evidence_hash,
        ] {
            payload.extend_from_slice(digest.as_bytes());
        }
        for count in [
            self.candidates,
            self.obligations,
            self.proved,
            self.refuted,
            self.unknown,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        for bound in [self.max_depth, self.max_states] {
            payload.extend_from_slice(&bound.to_le_bytes());
        }
        push_text(&mut payload, self.solver.tactic);
        push_text(&mut payload, self.solver.profile);
        push_text(&mut payload, self.solver.z3_version);
        Sha256Digest::framed(INTEGRATION_FRAME, &payload)
    }
}

/// Attach solver evidence to a completion-guided predecessor search.
///
/// Admission order is normative: the core scan runs first under the caller's
/// [`RelationResources`](crate::relation::RelationResources), the candidate
/// count is then checked against `limits`, and only then is any solver
/// obligation run. `validator` must be admitted over the ORIGINAL system — it
/// is the witness authority's system and the two are never separated.
#[cfg(feature = "completion")]
pub fn integrate_completion_candidates(
    validator: &Z3RelationValidator,
    guidance: &crate::completion::inverse::CompletionGuidance,
    target: &Term,
    search: &crate::inverse::InverseSearchConfig,
    resources: &mut crate::relation::RelationResources,
    limits: &IntegrationLimits,
) -> Result<CompletionIntegration, super::RelationError> {
    use crate::completion::inverse::{
        guided_predecessors_with_candidates, CandidateReplay, GuidedSearchOutcome,
    };

    let original = validator.system();
    admit_completion_inputs(validator, guidance, target, resources)?;
    let scan = guided_predecessors_with_candidates(original, guidance, target, search, resources)
        .map_err(super::RelationError::Core)?;
    let records = scan.candidates();
    if records.len() > limits.max_obligations() {
        return Err(super::RelationError::Smt(SmtError::LimitExceeded {
            resource: OBLIGATIONS_RESOURCE,
            limit: limits.max_obligations(),
        }));
    }
    let mut target_smt = super::SmtResources::new(validator.config());
    super::translate::admit_query_term(validator.signature(), target, &mut target_smt)?;
    let target_fingerprint = crate::relation::digest::literal_term_metered(target, resources)
        .map_err(super::RelationError::Core)?;
    resources
        .record_operations(guidance.completed.rules().len())
        .map_err(super::RelationError::Core)?;
    let completed_validator = Z3RelationValidator::new(
        validator.signature().clone(),
        guidance.completed.clone(),
        *validator.config(),
    )?;
    let completed_hash = system_hash(
        completed_validator.signature(),
        completed_validator.system(),
    );
    let guidance_fingerprint = guidance_fingerprint(completed_validator.system(), resources)?;
    let mut literal_predecessors = Vec::with_capacity(records.len());
    for record in records {
        literal_predecessors.push(
            crate::relation::digest::literal_term_metered(&record.predecessor, resources)
                .map_err(super::RelationError::Core)?,
        );
    }
    // All result fingerprints are admitted before native solver work. The
    // core value is still borrowed through the scan at this point.
    let core_hash = core_outcome_fingerprint(scan.core_outcome(), resources)?;

    let mut verdicts: Vec<CompletionCandidateVerdict> = Vec::with_capacity(records.len());
    let mut proved = 0usize;
    let mut refuted = 0usize;
    let mut unknown = 0usize;
    for record in records {
        let certificate = validator
            .solver()
            .check_equivalence(&record.predecessor, target)?;
        let support = support_of(certificate.evidence());
        tally(support, &mut proved, &mut refuted, &mut unknown);
        // Exhaustive over the (replay, support) product: a future variant is
        // a compile error, never a silently dropped candidate.
        let verdict = match (record.replay, support) {
            (CandidateReplay::Witness, support) => CompletionCandidateVerdict::Witness {
                predecessor: record.predecessor.clone(),
                support,
            },
            (CandidateReplay::NotDerivable, SolverSupport::Refuted(summary)) => {
                CompletionCandidateVerdict::Refuted {
                    predecessor: record.predecessor.clone(),
                    summary,
                }
            }
            (CandidateReplay::NotDerivable, SolverSupport::Proved) => {
                CompletionCandidateVerdict::TheoryEqualWithoutDerivation {
                    predecessor: record.predecessor.clone(),
                }
            }
            (CandidateReplay::NotDerivable, SolverSupport::Unknown(reason)) => {
                CompletionCandidateVerdict::Unverified {
                    predecessor: record.predecessor.clone(),
                    reason,
                }
            }
            (CandidateReplay::Undecided, support) => CompletionCandidateVerdict::Undecided {
                predecessor: record.predecessor.clone(),
                support,
            },
        };
        verdicts.push(verdict);
    }

    let mut evidence_payload = Vec::new();
    for (verdict, literal) in verdicts.iter().zip(literal_predecessors) {
        push_completion_record(&mut evidence_payload, verdict, target, literal);
    }
    let evidence_hash = Sha256Digest::framed(CANDIDATES_FRAME, &evidence_payload);
    let core: GuidedSearchOutcome = scan.into_core_outcome();

    let identity = validator_identity(validator);
    let certificate = CompletionIntegrationCertificate {
        solver: SolverIdentity::fixed(),
        signature_hash: identity.signature,
        system_hash: identity.system,
        completed_hash,
        guidance_fingerprint,
        core_hash,
        config_hash: identity.config,
        profile_hash: identity.profile,
        target_hash: Sha256Digest::canonical_term(TARGET_FRAME, target),
        target_fingerprint,
        evidence_hash,
        candidates: verdicts.len(),
        obligations: verdicts.len(),
        proved,
        refuted,
        unknown,
        max_depth: search.max_depth(),
        max_states: search.max_states(),
    };
    Ok(CompletionIntegration {
        core,
        candidates: verdicts,
        certificate,
    })
}

// ---- completion relation preservation -----------------------------------

/// Which system's axioms an obligation proves under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub enum PreservationDirection {
    /// The completed rule is a consequence of the original axioms.
    CompletedUnderOriginal,
    /// The original rule is a consequence of the completed axioms.
    OriginalUnderCompleted,
}

/// One rule's preservation obligation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub struct RulePreservation {
    /// The direction checked.
    pub direction: PreservationDirection,
    /// Rule ordinal within that direction's system.
    pub rule_index: usize,
    /// Sanitized solver support.
    pub support: SolverSupport,
}

/// What the two-direction check established.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub enum PreservationOutcome {
    /// Every rule of either system is a consequence of the other's axioms.
    Preserved,
    /// At least one rule is refuted by a separating model. `Refuted` dominates
    /// `Unknown`; the named rule is the first in canonical order.
    Refuted {
        /// Direction of the refuted obligation.
        direction: PreservationDirection,
        /// Rule ordinal in that direction.
        rule_index: usize,
        /// Count-only model summary.
        summary: RefutationSummary,
    },
    /// No refutation, at least one undecided obligation: no claim.
    Unknown {
        /// Direction of the first undecided obligation.
        direction: PreservationDirection,
        /// Rule ordinal in that direction.
        rule_index: usize,
        /// Why the profile did not decide.
        reason: UnknownReason,
    },
}

/// The two-direction preservation report.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub struct CompletionPreservation {
    outcome: PreservationOutcome,
    rules: Vec<RulePreservation>,
    certificate: CompletionPreservationCertificate,
}

#[cfg(feature = "completion")]
impl CompletionPreservation {
    /// The three-valued headline.
    pub fn outcome(&self) -> &PreservationOutcome {
        &self.outcome
    }

    /// One record per obligation: completed-under-original first, then
    /// original-under-completed, each in rule order.
    pub fn rules(&self) -> &[RulePreservation] {
        &self.rules
    }

    /// True only for [`PreservationOutcome::Preserved`].
    pub fn is_preserved(&self) -> bool {
        matches!(self.outcome, PreservationOutcome::Preserved)
    }

    /// The identity/count certificate.
    pub fn certificate(&self) -> &CompletionPreservationCertificate {
        &self.certificate
    }
}

/// Both systems' identities, both solver profiles, and framed counts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(feature = "completion")]
pub struct CompletionPreservationCertificate {
    original_solver: SolverIdentity,
    completed_solver: SolverIdentity,
    original_signature_hash: Sha256Digest,
    original_system_hash: Sha256Digest,
    completed_signature_hash: Sha256Digest,
    completed_system_hash: Sha256Digest,
    original_config_hash: Sha256Digest,
    completed_config_hash: Sha256Digest,
    original_profile_hash: Sha256Digest,
    completed_profile_hash: Sha256Digest,
    rules_hash: Sha256Digest,
    original_rules: usize,
    completed_rules: usize,
    outcome: PreservationOutcome,
    obligations: usize,
    proved: usize,
    refuted: usize,
    unknown: usize,
}

#[cfg(feature = "completion")]
impl CompletionPreservationCertificate {
    /// The original system's solver selection.
    pub fn original_solver(&self) -> &SolverIdentity {
        &self.original_solver
    }

    /// The completed system's solver selection.
    pub fn completed_solver(&self) -> &SolverIdentity {
        &self.completed_solver
    }

    /// The original system's signature identity.
    pub fn original_signature_hash(&self) -> Sha256Digest {
        self.original_signature_hash
    }

    /// The original system's rule-system identity.
    pub fn original_system_hash(&self) -> Sha256Digest {
        self.original_system_hash
    }

    /// The completed system's signature identity.
    pub fn completed_signature_hash(&self) -> Sha256Digest {
        self.completed_signature_hash
    }

    /// The completed system's rule-system identity.
    pub fn completed_system_hash(&self) -> Sha256Digest {
        self.completed_system_hash
    }

    /// The original system's configuration identity.
    pub fn original_config_hash(&self) -> Sha256Digest {
        self.original_config_hash
    }

    /// The completed system's configuration identity.
    pub fn completed_config_hash(&self) -> Sha256Digest {
        self.completed_config_hash
    }

    /// The original system's frozen-profile identity.
    pub fn original_profile_hash(&self) -> Sha256Digest {
        self.original_profile_hash
    }

    /// The completed system's frozen-profile identity.
    pub fn completed_profile_hash(&self) -> Sha256Digest {
        self.completed_profile_hash
    }

    /// Ordered digest of `(direction, rule side digests, support)` records.
    pub fn rules_hash(&self) -> Sha256Digest {
        self.rules_hash
    }

    /// Rules in the original system.
    pub fn original_rules(&self) -> usize {
        self.original_rules
    }

    /// Rules in the completed system.
    pub fn completed_rules(&self) -> usize {
        self.completed_rules
    }

    /// Obligations actually run.
    pub fn obligations(&self) -> usize {
        self.obligations
    }

    /// Obligations whose support was `Proved`.
    pub fn proved(&self) -> usize {
        self.proved
    }

    /// Obligations whose support was `Refuted`.
    pub fn refuted(&self) -> usize {
        self.refuted
    }

    /// Obligations whose support was `Unknown`.
    pub fn unknown(&self) -> usize {
        self.unknown
    }

    /// Identity and outcome digest.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::new();
        match self.outcome {
            PreservationOutcome::Preserved => payload.push(PRESERVATION_PRESERVED),
            PreservationOutcome::Refuted {
                direction,
                rule_index,
                summary,
            } => {
                payload.push(PRESERVATION_REFUTED);
                payload.push(direction_tag(direction));
                payload.extend_from_slice(&count_u64(rule_index).to_le_bytes());
                payload.extend_from_slice(&count_u64(summary.free_variables()).to_le_bytes());
                payload.extend_from_slice(&count_u64(summary.distinct_classes()).to_le_bytes());
            }
            PreservationOutcome::Unknown {
                direction,
                rule_index,
                reason,
            } => {
                payload.push(PRESERVATION_UNKNOWN);
                payload.push(direction_tag(direction));
                payload.extend_from_slice(&count_u64(rule_index).to_le_bytes());
                payload.push(reason_tag(reason));
            }
        }
        for digest in [
            self.original_signature_hash,
            self.original_system_hash,
            self.completed_signature_hash,
            self.completed_system_hash,
            self.original_config_hash,
            self.completed_config_hash,
            self.original_profile_hash,
            self.completed_profile_hash,
            self.rules_hash,
        ] {
            payload.extend_from_slice(digest.as_bytes());
        }
        for count in [
            self.original_rules,
            self.completed_rules,
            self.obligations,
            self.proved,
            self.refuted,
            self.unknown,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        for identity in [self.original_solver, self.completed_solver] {
            push_text(&mut payload, identity.tactic);
            push_text(&mut payload, identity.profile);
            push_text(&mut payload, identity.z3_version);
        }
        Sha256Digest::framed(PRESERVATION_FRAME, &payload)
    }
}

/// Check both directions of the completion's equational-theory preservation.
///
/// The completed system's every rule must be a consequence of the original
/// axioms, and the original system's every rule must be a consequence of the
/// completed axioms. `Preserved` requires every obligation to be `Proved`: a
/// separating model refutes that rule's claim only, and an undecided
/// obligation never establishes preservation.
#[cfg(feature = "completion")]
pub fn check_completion_preservation(
    original: &Z3RelationValidator,
    completed: &Z3RelationValidator,
    limits: &IntegrationLimits,
) -> Result<CompletionPreservation, super::RelationError> {
    let original_rules = original.system().rules().len();
    let completed_rules = completed.system().rules().len();
    let obligations = original_rules.saturating_add(completed_rules);
    if obligations > limits.max_obligations() {
        return Err(super::RelationError::Smt(SmtError::LimitExceeded {
            resource: OBLIGATIONS_RESOURCE,
            limit: limits.max_obligations(),
        }));
    }

    let mut rules: Vec<RulePreservation> = Vec::with_capacity(obligations);
    let mut rules_payload = Vec::new();
    let mut counts = Counts::default();

    // Direction 1: every completed rule under the original axioms.
    for (rule_index, rule) in completed.system().rules().iter().enumerate() {
        record_preservation(
            &mut rules,
            &mut rules_payload,
            &mut counts,
            PreservationDirection::CompletedUnderOriginal,
            rule_index,
            rule,
            check_rule(original, rule)?,
        );
    }
    // Direction 2: every original rule under the completed axioms.
    for (rule_index, rule) in original.system().rules().iter().enumerate() {
        record_preservation(
            &mut rules,
            &mut rules_payload,
            &mut counts,
            PreservationDirection::OriginalUnderCompleted,
            rule_index,
            rule,
            check_rule(completed, rule)?,
        );
    }

    let outcome = preservation_headline(&rules);

    let original_identity = validator_identity(original);
    let completed_identity = validator_identity(completed);
    let certificate = CompletionPreservationCertificate {
        original_solver: SolverIdentity::fixed(),
        completed_solver: SolverIdentity::fixed(),
        original_signature_hash: original_identity.signature,
        original_system_hash: original_identity.system,
        completed_signature_hash: completed_identity.signature,
        completed_system_hash: completed_identity.system,
        original_config_hash: original_identity.config,
        completed_config_hash: completed_identity.config,
        original_profile_hash: original_identity.profile,
        completed_profile_hash: completed_identity.profile,
        rules_hash: Sha256Digest::framed(PRESERVATION_RULES_FRAME, &rules_payload),
        original_rules,
        completed_rules,
        outcome,
        obligations: rules.len(),
        proved: counts.proved,
        refuted: counts.refuted,
        unknown: counts.unknown,
    };
    Ok(CompletionPreservation {
        outcome,
        rules,
        certificate,
    })
}

/// Obligation counters shared by the integration passes.
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    proved: usize,
    refuted: usize,
    unknown: usize,
}

#[cfg(feature = "completion")]
fn check_rule(
    validator: &Z3RelationValidator,
    rule: &crate::trs::Rule,
) -> Result<SolverSupport, super::RelationError> {
    let certificate = validator
        .solver()
        .check_equivalence(rule.lhs(), rule.rhs())?;
    Ok(support_of(certificate.evidence()))
}

/// The three-valued headline of a preservation record list.
///
/// Crate-private (the single constructor of [`PreservationOutcome`]): a
/// separating model disproves the conjunction outright, so `Refuted`
/// dominates and names the first refuted record in canonical order; an
/// undecided record only fails to establish preservation, so `Unknown` is
/// the headline exactly when nothing is refuted. An empty list is
/// `Preserved` vacuously, which two empty systems alone can produce.
#[cfg(feature = "completion")]
fn preservation_headline(rules: &[RulePreservation]) -> PreservationOutcome {
    let mut first_unknown: Option<(PreservationDirection, usize, UnknownReason)> = None;
    for record in rules {
        match record.support {
            SolverSupport::Refuted(summary) => {
                return PreservationOutcome::Refuted {
                    direction: record.direction,
                    rule_index: record.rule_index,
                    summary,
                }
            }
            SolverSupport::Unknown(reason) => {
                if first_unknown.is_none() {
                    first_unknown = Some((record.direction, record.rule_index, reason));
                }
            }
            SolverSupport::Proved => {}
        }
    }
    match first_unknown {
        Some((direction, rule_index, reason)) => PreservationOutcome::Unknown {
            direction,
            rule_index,
            reason,
        },
        None => PreservationOutcome::Preserved,
    }
}

#[cfg(feature = "completion")]
fn record_preservation(
    rules: &mut Vec<RulePreservation>,
    payload: &mut Vec<u8>,
    counts: &mut Counts,
    direction: PreservationDirection,
    rule_index: usize,
    rule: &crate::trs::Rule,
    support: SolverSupport,
) {
    tally(
        support,
        &mut counts.proved,
        &mut counts.refuted,
        &mut counts.unknown,
    );
    rules.push(RulePreservation {
        direction,
        rule_index,
        support,
    });
    let sides = Sha256Digest::canonical_terms(PRESERVATION_RULE_FRAME, &[rule.lhs(), rule.rhs()]);
    payload.push(direction_tag(direction));
    payload.extend_from_slice(&count_u64(rule_index).to_le_bytes());
    for digest in &sides {
        payload.extend_from_slice(digest.as_bytes());
    }
    push_support(payload, support);
}

// ---- synthesis candidate evidence ---------------------------------------

/// The canonical list a [`SynthesisEvidence`] record refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceKind {
    /// Canonical (sorted, deduplicated) positive example.
    Positive,
    /// Canonical negative example.
    Negative,
    /// Candidate clause.
    Clause,
}

/// One sanitized synthesis obligation outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynthesisEvidence {
    /// A positive example the candidate axioms equate (the expected case).
    PositiveProved {
        /// Canonical positive index.
        positive: usize,
    },
    /// A positive example the candidate axioms do NOT equate. Defensive:
    /// forward replay already entails equality, so this is reachable only
    /// through a mismatched candidate system, and it never promotes.
    PositiveSeparated {
        /// Canonical positive index.
        positive: usize,
        /// Count-only model summary.
        summary: RefutationSummary,
    },
    /// A negative example the candidate axioms separate (the honest case).
    NegativeSeparated {
        /// Canonical negative index.
        negative: usize,
        /// Count-only model summary.
        summary: RefutationSummary,
    },
    /// A negative example the candidate axioms EQUATE: a concrete refutation
    /// of the candidate. `clause` names the single clause whose axioms
    /// already entail it, when one does.
    NegativeEntailed {
        /// Canonical negative index.
        negative: usize,
        /// Attributed clause ordinal, when one clause alone suffices.
        clause: Option<usize>,
    },
    /// A reversible clause's reverse law is entailed by the candidate axioms
    /// (the claimed residual law holds).
    ReversibleLawProved {
        /// Clause ordinal.
        clause: usize,
    },
    /// A reversible clause's own axiom is separated from its claimed law.
    /// This is contradictory evidence, not an invented unknown reason.
    ReversibleLawRefuted {
        /// Clause ordinal.
        clause: usize,
        /// Count-only model summary.
        summary: RefutationSummary,
    },
    /// The frozen profile did not decide this obligation: never a promotion,
    /// never a rejection.
    Undecided {
        /// Which list the index refers to.
        kind: EvidenceKind,
        /// Ordinal within that list.
        index: usize,
        /// Why the profile did not decide.
        reason: UnknownReason,
    },
}

impl SynthesisEvidence {
    fn tag(&self) -> u8 {
        match self {
            Self::PositiveProved { .. } => EVIDENCE_POSITIVE_PROVED,
            Self::PositiveSeparated { .. } => EVIDENCE_POSITIVE_SEPARATED,
            Self::NegativeSeparated { .. } => EVIDENCE_NEGATIVE_SEPARATED,
            Self::NegativeEntailed { .. } => EVIDENCE_NEGATIVE_ENTAILED,
            Self::ReversibleLawProved { .. } => EVIDENCE_REVERSIBLE_LAW_PROVED,
            Self::ReversibleLawRefuted { .. } => EVIDENCE_REVERSIBLE_LAW_REFUTED,
            Self::Undecided { .. } => EVIDENCE_UNDECIDED,
        }
    }

    fn index(&self) -> usize {
        match self {
            Self::PositiveProved { positive } | Self::PositiveSeparated { positive, .. } => {
                *positive
            }
            Self::NegativeSeparated { negative, .. } | Self::NegativeEntailed { negative, .. } => {
                *negative
            }
            Self::ReversibleLawProved { clause } | Self::ReversibleLawRefuted { clause, .. } => {
                *clause
            }
            Self::Undecided { index, .. } => *index,
        }
    }

    fn support(&self) -> SolverSupport {
        match self {
            Self::PositiveProved { .. }
            | Self::NegativeEntailed { .. }
            | Self::ReversibleLawProved { .. } => SolverSupport::Proved,
            Self::PositiveSeparated { summary, .. }
            | Self::NegativeSeparated { summary, .. }
            | Self::ReversibleLawRefuted { summary, .. } => SolverSupport::Refuted(*summary),
            Self::Undecided { reason, .. } => SolverSupport::Unknown(*reason),
        }
    }
}

/// Core synthesis outcome plus per-obligation solver evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesisIntegration<'a> {
    core: &'a crate::synthesis::InverseSynthesisOutcome,
    evidence: Vec<SynthesisEvidence>,
    certificate: SynthesisIntegrationCertificate,
}

impl<'a> SynthesisIntegration<'a> {
    /// The unchanged core outcome (the same value, not a copy).
    pub fn core_outcome(&self) -> &'a crate::synthesis::InverseSynthesisOutcome {
        self.core
    }

    /// Obligation records in canonical order: positives, negatives,
    /// reversible clauses.
    pub fn evidence(&self) -> &[SynthesisEvidence] {
        &self.evidence
    }

    /// How many records contradict the core candidate's claimed laws.
    pub fn contradictions(&self) -> usize {
        self.evidence
            .iter()
            .filter(|record| {
                matches!(
                    record,
                    SynthesisEvidence::PositiveSeparated { .. }
                        | SynthesisEvidence::NegativeEntailed { .. }
                        | SynthesisEvidence::ReversibleLawRefuted { .. }
                )
            })
            .count()
    }

    /// True only when the core outcome is `Candidate` and no solver
    /// obligation contradicts its positive, negative, or reversible laws.
    pub fn promotes(&self) -> bool {
        matches!(
            self.core,
            crate::synthesis::InverseSynthesisOutcome::Candidate { .. }
        ) && self.contradictions() == 0
    }

    /// The identity/count certificate.
    pub fn certificate(&self) -> &SynthesisIntegrationCertificate {
        &self.certificate
    }
}

/// Candidate system, configuration, and framed counts only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesisIntegrationCertificate {
    solver: Option<SolverIdentity>,
    signature_hash: Sha256Digest,
    system_hash: Sha256Digest,
    config_hash: Sha256Digest,
    profile_hash: Sha256Digest,
    evidence_hash: Sha256Digest,
    clauses: usize,
    reversible_clauses: usize,
    positives: usize,
    negatives: usize,
    obligations: usize,
    proved: usize,
    refuted: usize,
    unknown: usize,
}

impl SynthesisIntegrationCertificate {
    /// The frozen solver selection, when any solver ran.
    pub fn solver(&self) -> Option<&SolverIdentity> {
        self.solver.as_ref()
    }

    /// The candidate system's signature identity.
    pub fn signature_hash(&self) -> Sha256Digest {
        self.signature_hash
    }

    /// The admitted candidate rule-system identity.
    pub fn system_hash(&self) -> Sha256Digest {
        self.system_hash
    }

    /// Configuration identity.
    pub fn config_hash(&self) -> Sha256Digest {
        self.config_hash
    }

    /// Frozen profile identity.
    pub fn profile_hash(&self) -> Sha256Digest {
        self.profile_hash
    }

    /// Ordered digest of the per-obligation evidence records.
    pub fn evidence_hash(&self) -> Sha256Digest {
        self.evidence_hash
    }

    /// Clauses in the candidate.
    pub fn clauses(&self) -> usize {
        self.clauses
    }

    /// Clauses whose reverse direction is itself a checked rule.
    pub fn reversible_clauses(&self) -> usize {
        self.reversible_clauses
    }

    /// Canonical positive examples.
    pub fn positives(&self) -> usize {
        self.positives
    }

    /// Canonical negative examples.
    pub fn negatives(&self) -> usize {
        self.negatives
    }

    /// Obligations actually run.
    pub fn obligations(&self) -> usize {
        self.obligations
    }

    /// Obligations whose support was `Proved`.
    pub fn proved(&self) -> usize {
        self.proved
    }

    /// Obligations whose support was `Refuted`.
    pub fn refuted(&self) -> usize {
        self.refuted
    }

    /// Obligations whose support was `Unknown`.
    pub fn unknown(&self) -> usize {
        self.unknown
    }

    /// Identity and outcome digest.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::new();
        for digest in [
            self.signature_hash,
            self.system_hash,
            self.config_hash,
            self.profile_hash,
            self.evidence_hash,
        ] {
            payload.extend_from_slice(digest.as_bytes());
        }
        for count in [
            self.clauses,
            self.reversible_clauses,
            self.positives,
            self.negatives,
            self.obligations,
            self.proved,
            self.refuted,
            self.unknown,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        payload.push(u8::from(self.solver.is_some()));
        Sha256Digest::framed(SYNTHESIS_FRAME, &payload)
    }
}

/// Attach solver evidence to a synthesis outcome.
///
/// For a `Candidate`, `signature` must declare every symbol of the candidate
/// rules and supplied examples, and the example slices must be the ones passed
/// to [`synthesize_inverse_with_provenance`](crate::synthesis::synthesize_inverse_with_provenance).
/// Integration re-canonicalizes them with the same canonicalizer and checks
/// exact core-issued literal provenance before any solver construction. A base
/// `synthesize_inverse` candidate has no provenance and is rejected as a typed
/// mismatch rather than being promoted heuristically.
///
/// A core `Refuted` or `Unknown` outcome passes through unchanged with no
/// solver identity and zero obligations. On that early path the examples are
/// not inspected and `signature` need not describe them.
pub fn attach_synthesis_evidence<'a>(
    signature: Signature,
    config: SmtConfig,
    outcome: &'a crate::synthesis::InverseSynthesisOutcome,
    positives: &[(Term, Term)],
    negatives: &[(Term, Term)],
    resources: &mut crate::relation::RelationResources,
    limits: &IntegrationLimits,
) -> Result<SynthesisIntegration<'a>, super::RelationError> {
    use crate::synthesis::InverseSynthesisOutcome;

    let (candidate_rules, clauses, core_evidence) = match outcome {
        InverseSynthesisOutcome::Refuted { .. } | InverseSynthesisOutcome::Unknown { .. } => {
            // No core candidate, no solver work, no solver identity: the
            // certificate marks the empty-system hash and records nothing.
            let signature_hash = signature.digest();
            let config_hash = config.digest();
            let profile_hash = SolverProfile::digest(config.timeout_ms());
            let certificate = SynthesisIntegrationCertificate {
                solver: None,
                signature_hash,
                system_hash: system_hash(&signature, &TermSystem::default()),
                config_hash,
                profile_hash,
                evidence_hash: Sha256Digest::framed(SYNTHESIS_EVIDENCE_FRAME, &[]),
                clauses: 0,
                reversible_clauses: 0,
                positives: 0,
                negatives: 0,
                obligations: 0,
                proved: 0,
                refuted: 0,
                unknown: 0,
            };
            return Ok(SynthesisIntegration {
                core: outcome,
                evidence: Vec::new(),
                certificate,
            });
        }
        InverseSynthesisOutcome::Candidate {
            rules,
            clauses,
            evidence,
        } => (rules, clauses, evidence),
    };

    if core_evidence.positive_provenance().is_none()
        || core_evidence.negative_provenance().is_none()
        || core_evidence.candidate_provenance().is_none()
    {
        return Err(invalid_synthesis_provenance(
            "synthesis candidate lacks opt-in integration provenance",
        ));
    }

    let signature_hash = signature.digest();
    let config_hash = config.digest();
    let profile_hash = SolverProfile::digest(config.timeout_ms());

    // Admit every borrowed value before canonical comparison, hashing, or
    // recursive clone. The candidate's public enum fields are caller-editable,
    // so shape admission alone is not enough: the exact core bindings are
    // checked below before any solver object is constructed.
    if candidate_rules.len() != clauses.len() {
        return Err(invalid_synthesis_provenance(
            "synthesis candidate rules and clauses have different lengths",
        ));
    }
    if candidate_rules.len() > config.max_rules() {
        return Err(super::RelationError::Smt(SmtError::LimitExceeded {
            resource: "rules",
            limit: config.max_rules(),
        }));
    }
    resources
        .record_constraints(
            candidate_rules
                .len()
                .saturating_add(positives.len())
                .saturating_add(negatives.len()),
        )
        .map_err(super::RelationError::Core)?;
    for example in positives.iter().chain(negatives) {
        admit_integration_term(&example.0, resources)?;
        admit_integration_term(&example.1, resources)?;
    }
    for (rule, clause) in candidate_rules.iter().zip(clauses) {
        admit_integration_term(rule.lhs(), resources)?;
        admit_integration_term(rule.rhs(), resources)?;
        admit_integration_term(clause.forward().lhs(), resources)?;
        admit_integration_term(clause.forward().rhs(), resources)?;
        if let Some(reverse) = clause.reverse_rule() {
            admit_integration_term(reverse.lhs(), resources)?;
            admit_integration_term(reverse.rhs(), resources)?;
        }
    }

    // Canonicalize with the SAME canonicalizer core used, so evidence
    // indices equal core's canonical indices.
    let positive_examples = crate::synthesis::canonical_examples(positives, resources)
        .map_err(super::RelationError::Core)?;
    let negative_examples = crate::synthesis::canonical_examples(negatives, resources)
        .map_err(super::RelationError::Core)?;
    let reversible_clauses = clauses
        .iter()
        .filter(|clause| clause.is_reversible())
        .count();
    let positive_provenance = crate::synthesis::examples_provenance(
        "amari.synthesis.positive-provenance/v1",
        &positive_examples,
        resources,
    )
    .map_err(super::RelationError::Core)?;
    let negative_provenance = crate::synthesis::examples_provenance(
        "amari.synthesis.negative-provenance/v1",
        &negative_examples,
        resources,
    )
    .map_err(super::RelationError::Core)?;
    let candidate_provenance =
        crate::synthesis::candidate_provenance(candidate_rules, clauses, resources)
            .map_err(super::RelationError::Core)?;
    if core_evidence.positives() != positive_examples.len()
        || core_evidence.negatives() != negative_examples.len()
        || core_evidence.reversible_clauses() != reversible_clauses
        || core_evidence.residual_clauses() != clauses.len().saturating_sub(reversible_clauses)
        || core_evidence.negative_rejections()
            != negative_examples.len().saturating_mul(clauses.len())
        || core_evidence.positive_provenance() != Some(positive_provenance)
        || core_evidence.negative_provenance() != Some(negative_provenance)
        || core_evidence.candidate_provenance() != Some(candidate_provenance)
        || candidate_rules
            .iter()
            .zip(clauses)
            .any(|(rule, clause)| rule != clause.forward())
    {
        return Err(invalid_synthesis_provenance(
            "synthesis candidate does not match its core rules, clauses, or examples",
        ));
    }
    let fixed_obligations = positive_examples
        .len()
        .saturating_add(negative_examples.len())
        .saturating_add(reversible_clauses);
    if fixed_obligations > limits.max_obligations() {
        return Err(super::RelationError::Smt(SmtError::LimitExceeded {
            resource: OBLIGATIONS_RESOURCE,
            limit: limits.max_obligations(),
        }));
    }

    // Retention cost of the candidate system: one operation per rule,
    // charged before the clone, exactly like the core retention it mirrors.
    for _ in 0..candidate_rules.len() {
        resources
            .record_operations(1)
            .map_err(super::RelationError::Core)?;
    }
    let validator = Z3RelationValidator::new(
        signature.clone(),
        TermSystem::new(candidate_rules.clone()),
        config,
    )?;

    let mut evidence: Vec<SynthesisEvidence> = Vec::new();
    let mut evidence_payload = Vec::new();
    let mut counts = Counts::default();
    let mut obligations = 0usize;

    // Positives, in canonical order.
    for (index, example) in positive_examples.iter().enumerate() {
        let (lhs, rhs) = *example;
        reserve_obligation(obligations, limits)?;
        let certificate = validator.solver().check_equivalence(lhs, rhs)?;
        obligations = obligations.saturating_add(1);
        let support = support_of(certificate.evidence());
        tally(
            support,
            &mut counts.proved,
            &mut counts.refuted,
            &mut counts.unknown,
        );
        let record = match support {
            SolverSupport::Proved => SynthesisEvidence::PositiveProved { positive: index },
            SolverSupport::Refuted(summary) => SynthesisEvidence::PositiveSeparated {
                positive: index,
                summary,
            },
            SolverSupport::Unknown(reason) => SynthesisEvidence::Undecided {
                kind: EvidenceKind::Positive,
                index,
                reason,
            },
        };
        push_synthesis_evidence_entry(&mut evidence_payload, &record, lhs, rhs, &[]);
        evidence.push(record);
    }

    // Negatives, in canonical order.
    for (index, example) in negative_examples.iter().enumerate() {
        let (lhs, rhs) = *example;
        reserve_obligation(obligations, limits)?;
        let certificate = validator.solver().check_equivalence(lhs, rhs)?;
        obligations = obligations.saturating_add(1);
        let support = support_of(certificate.evidence());
        tally(
            support,
            &mut counts.proved,
            &mut counts.refuted,
            &mut counts.unknown,
        );
        let mut attribution = Vec::new();
        let record = match support {
            SolverSupport::Proved => {
                let (clause, attempts) = attribute_negative(
                    &signature,
                    config,
                    clauses,
                    lhs,
                    rhs,
                    limits,
                    &mut obligations,
                    &mut counts,
                )?;
                attribution = attempts;
                SynthesisEvidence::NegativeEntailed {
                    negative: index,
                    clause,
                }
            }
            SolverSupport::Refuted(summary) => SynthesisEvidence::NegativeSeparated {
                negative: index,
                summary,
            },
            SolverSupport::Unknown(reason) => SynthesisEvidence::Undecided {
                kind: EvidenceKind::Negative,
                index,
                reason,
            },
        };
        push_synthesis_evidence_entry(&mut evidence_payload, &record, lhs, rhs, &attribution);
        evidence.push(record);
    }

    // Reversible clauses, in clause order.
    for (index, clause) in clauses.iter().enumerate() {
        let Some(reverse) = clause.reverse_rule() else {
            // An erasing clause claims no reverse rule, so it gets no
            // reversible-law obligation.
            continue;
        };
        reserve_obligation(obligations, limits)?;
        let certificate = validator
            .solver()
            .check_equivalence(reverse.lhs(), reverse.rhs())?;
        obligations = obligations.saturating_add(1);
        let support = support_of(certificate.evidence());
        tally(
            support,
            &mut counts.proved,
            &mut counts.refuted,
            &mut counts.unknown,
        );
        let record = match support {
            SolverSupport::Proved => SynthesisEvidence::ReversibleLawProved { clause: index },
            SolverSupport::Refuted(summary) => SynthesisEvidence::ReversibleLawRefuted {
                clause: index,
                summary,
            },
            SolverSupport::Unknown(reason) => SynthesisEvidence::Undecided {
                kind: EvidenceKind::Clause,
                index,
                reason,
            },
        };
        push_synthesis_evidence_entry(
            &mut evidence_payload,
            &record,
            reverse.lhs(),
            reverse.rhs(),
            &[],
        );
        evidence.push(record);
    }

    let certificate = SynthesisIntegrationCertificate {
        solver: Some(SolverIdentity::fixed()),
        signature_hash,
        system_hash: system_hash(&signature, validator.system()),
        config_hash,
        profile_hash,
        evidence_hash: Sha256Digest::framed(SYNTHESIS_EVIDENCE_FRAME, &evidence_payload),
        clauses: clauses.len(),
        reversible_clauses,
        positives: positive_examples.len(),
        negatives: negative_examples.len(),
        obligations,
        proved: counts.proved,
        refuted: counts.refuted,
        unknown: counts.unknown,
    };
    Ok(SynthesisIntegration {
        core: outcome,
        evidence,
        certificate,
    })
}

#[cfg(feature = "completion")]
fn push_completion_record(
    payload: &mut Vec<u8>,
    verdict: &CompletionCandidateVerdict,
    target: &Term,
    literal_predecessor: Sha256Digest,
) {
    payload.push(verdict.tag());
    payload.extend_from_slice(query_hash(verdict.predecessor(), target).as_bytes());
    payload.extend_from_slice(literal_predecessor.as_bytes());
    push_support(
        payload,
        verdict
            .support()
            .expect("every completion verdict carries support"),
    );
}

fn push_attribution(payload: &mut Vec<u8>, attribution: &[(usize, SolverSupport)]) {
    payload.extend_from_slice(&count_u64(attribution.len()).to_le_bytes());
    for (clause, support) in attribution {
        payload.extend_from_slice(&count_u64(*clause).to_le_bytes());
        push_support(payload, *support);
    }
}

fn push_synthesis_evidence_entry(
    payload: &mut Vec<u8>,
    record: &SynthesisEvidence,
    lhs: &Term,
    rhs: &Term,
    attribution: &[(usize, SolverSupport)],
) {
    push_synthesis_record(payload, record, lhs, rhs);
    if matches!(record, SynthesisEvidence::NegativeEntailed { .. }) {
        push_attribution(payload, attribution);
    }
}

fn push_synthesis_record(
    payload: &mut Vec<u8>,
    record: &SynthesisEvidence,
    lhs: &Term,
    rhs: &Term,
) {
    payload.push(record.tag());
    if let SynthesisEvidence::Undecided { kind, .. } = record {
        payload.push(match kind {
            EvidenceKind::Positive => KIND_POSITIVE,
            EvidenceKind::Negative => KIND_NEGATIVE,
            EvidenceKind::Clause => KIND_CLAUSE,
        });
    }
    payload.extend_from_slice(&count_u64(record.index()).to_le_bytes());
    payload.extend_from_slice(query_hash(lhs, rhs).as_bytes());
    if let SynthesisEvidence::NegativeEntailed { clause, .. } = record {
        payload.push(u8::from(clause.is_some()));
        if let Some(clause) = clause {
            payload.extend_from_slice(&count_u64(*clause).to_le_bytes());
        }
    }
    push_support(payload, record.support());
}

/// Attribute an entailed negative to the single clause whose axioms already
/// entail it, when one does.
#[allow(clippy::too_many_arguments)]
fn attribute_negative(
    signature: &Signature,
    config: SmtConfig,
    clauses: &[crate::synthesis::InverseClause],
    lhs: &Term,
    rhs: &Term,
    limits: &IntegrationLimits,
    obligations: &mut usize,
    counts: &mut Counts,
) -> Result<(Option<usize>, AttributionAttempts), super::RelationError> {
    let mut attempts = Vec::new();
    for (index, clause) in clauses.iter().enumerate() {
        reserve_obligation(*obligations, limits)?;
        let validator = Z3RelationValidator::new(
            signature.clone(),
            TermSystem::new(alloc::vec![clause.forward().clone()]),
            config,
        )?;
        let certificate = validator.solver().check_equivalence(lhs, rhs)?;
        *obligations = obligations.saturating_add(1);
        let support = support_of(certificate.evidence());
        tally(
            support,
            &mut counts.proved,
            &mut counts.refuted,
            &mut counts.unknown,
        );
        attempts.push((index, support));
        if support.is_proved() {
            return Ok((Some(index), attempts));
        }
    }
    Ok((None, attempts))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "completion")]
    use crate::completion::inverse::CompletionGuidance;
    #[cfg(feature = "completion")]
    use crate::completion::CompletionTrace;
    #[cfg(feature = "completion")]
    use crate::inverse::InverseSearchConfig;
    use crate::relation::RankedSymbol;
    #[cfg(feature = "completion")]
    use crate::relation::{RelationLimits, RelationResources};
    use crate::smt::Z3RewriteSolver;
    #[cfg(feature = "completion")]
    use crate::smt::Z3_BOUNDARY;
    #[cfg(feature = "completion")]
    use crate::synthesis::{InverseSynthesisOutcome, InverseUnknownReason};
    use crate::trs::Rule;

    fn sym(name: &str, args: &[Term]) -> Term {
        Term::sym(name, args.iter().cloned())
    }

    fn var(name: &str) -> Term {
        Term::var(name)
    }

    fn checked_rule(lhs: Term, rhs: Term) -> Rule {
        Rule::new(lhs, rhs).expect("checked rule")
    }

    fn signature(entries: &[(&str, usize)]) -> Signature {
        Signature::new(
            entries
                .iter()
                .map(|(name, arity)| RankedSymbol::new(*name, *arity))
                .collect(),
        )
        .expect("valid signature")
    }

    fn validator(
        entries: &[(&str, usize)],
        rules: Vec<Rule>,
        config: SmtConfig,
    ) -> Z3RelationValidator {
        Z3RewriteSolver::initialize().expect("initialize Amari-owned Z3 globals");
        Z3RelationValidator::new(signature(entries), TermSystem::new(rules), config)
            .expect("admitted validator")
    }

    #[cfg(feature = "completion")]
    fn search(max_depth: u64) -> InverseSearchConfig {
        let defaults = InverseSearchConfig::default();
        InverseSearchConfig::new(
            max_depth,
            defaults.max_states(),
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

    /// The frozen 1 ms profile cannot decide 250 quantified axioms over a
    /// large term.
    fn undecided_certificate() -> crate::smt::EquivalenceCertificate {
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
        let base = validator(&declarations, rules, config);
        base.solver()
            .check_equivalence(&huge, &var("Y"))
            .expect("certificate")
    }

    #[test]
    fn support_mapping_is_total_and_sanitized() {
        let entries = [("f", 1), ("g", 1), ("q", 1), ("a", 0)];
        let base = validator(
            &entries,
            vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
            SmtConfig::default(),
        );
        let lhs = sym("f", &[sym("a", &[])]);
        let proved = base
            .solver()
            .check_equivalence(&lhs, &sym("g", &[sym("a", &[])]))
            .expect("certificate");
        let refuted = base
            .solver()
            .check_equivalence(&lhs, &sym("q", &[sym("a", &[])]))
            .expect("certificate");
        let unknown = undecided_certificate();

        let supports = [
            support_of(proved.evidence()),
            support_of(refuted.evidence()),
            support_of(unknown.evidence()),
        ];
        assert!(supports[0].is_proved());
        assert!(supports[1].is_refuted());
        assert!(supports[2].is_unknown());
        for support in supports {
            // Mutually exclusive and exhaustive.
            assert_eq!(
                usize::from(support.is_proved())
                    + usize::from(support.is_refuted())
                    + usize::from(support.is_unknown()),
                1
            );
            let rendered = format!("{support:?}");
            for forbidden in ["define-fun", "declare-fun", "check-sat", "\n", "?"] {
                assert!(
                    !rendered.contains(forbidden),
                    "support debug output leaked {forbidden}: {rendered}"
                );
            }
        }

        // The refutation summary is carried verbatim: same counts.
        let EquivalenceEvidence::Refuted(expected) = refuted.evidence() else {
            panic!("expected a refuting model");
        };
        assert_eq!(supports[1], SolverSupport::Refuted(*expected));
        assert_eq!(
            expected.free_variables(),
            refuted.resources().free_variables
        );
    }

    #[cfg(feature = "completion")]
    #[test]
    fn admission_precedes_solver_construction() {
        let base = validator(
            &[("f", 1), ("g", 1), ("h", 1), ("a", 0)],
            vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
            SmtConfig::default(),
        );
        let guidance = CompletionGuidance {
            completed: TermSystem::new(vec![
                checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
                checked_rule(sym("h", &[var("x")]), sym("g", &[var("x")])),
            ]),
            trace: CompletionTrace::default(),
        };
        let target = sym("g", &[sym("a", &[])]);
        let limits = IntegrationLimits::new(1).expect("one obligation");
        let outcome = InverseSynthesisOutcome::Unknown {
            reason: InverseUnknownReason::ResidualUnderdetermined { clause: 0 },
        };

        // No mutex is held here: accidental solver entry returns or errors
        // normally instead of deadlocking on the solver's own boundary.
        let error = integrate_completion_candidates(
            &base,
            &guidance,
            &target,
            &search(4),
            &mut RelationResources::new(&RelationLimits::default()),
            &limits,
        )
        .expect_err("two candidates exceed a one-obligation ceiling");
        assert_eq!(
            error,
            super::super::RelationError::Smt(SmtError::LimitExceeded {
                resource: "smt integration obligations",
                limit: 1,
            })
        );

        // A non-`Candidate` core outcome performs no solve at all.
        let integration = attach_synthesis_evidence(
            signature(&[("k", 1), ("m", 1), ("a", 0)]),
            SmtConfig::default(),
            &outcome,
            &[],
            &[],
            &mut RelationResources::new(&RelationLimits::default()),
            &IntegrationLimits::default(),
        )
        .expect("no solver work for a non-candidate outcome");
        assert!(integration.certificate().solver().is_none());
        assert_eq!(integration.certificate().obligations(), 0);
    }

    #[cfg(feature = "completion")]
    #[test]
    fn result_fingerprints_precede_the_solver_boundary() {
        let base = validator(
            &[("a", 0), ("b", 0)],
            vec![checked_rule(sym("a", &[]), sym("b", &[]))],
            SmtConfig::default(),
        );
        let guidance = CompletionGuidance {
            completed: TermSystem::new(vec![checked_rule(sym("a", &[]), sym("b", &[]))]),
            trace: CompletionTrace::default(),
        };
        let success_base = base.clone();
        let success_guidance = guidance.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let guard = Z3_BOUNDARY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let worker = std::thread::spawn(move || {
            let result = integrate_completion_candidates(
                &base,
                &guidance,
                &sym("b", &[]),
                &search(2),
                &mut RelationResources::new(
                    &RelationLimits::new(4096, 64, 4096, 568).expect("568 operations"),
                ),
                &IntegrationLimits::new(8).expect("eight obligations"),
            );
            sender.send(result).expect("send integration result");
        });

        // The tested call does not hold the boundary lock. If it attempts a
        // solve, it blocks here; fingerprint exhaustion returns immediately.
        let received = receiver.recv_timeout(std::time::Duration::from_secs(5));
        drop(guard);
        let joined = worker.join();
        let result = received.expect("worker entered the solver boundary instead of rejecting");
        joined.expect("integration worker");
        assert!(matches!(
            result,
            Err(super::super::RelationError::Core(
                crate::RewriteError::RelationLimitExceeded {
                    resource: "operations",
                    ..
                }
            ))
        ));

        let success = integrate_completion_candidates(
            &success_base,
            &success_guidance,
            &sym("b", &[]),
            &search(2),
            &mut RelationResources::new(
                &RelationLimits::new(4096, 64, 4096, 569).expect("569 operations"),
            ),
            &IntegrationLimits::new(8).expect("eight obligations"),
        )
        .expect("569 operations fund both fingerprints and the solver");
        assert!(success.promotes());
    }

    #[cfg(feature = "completion")]
    #[test]
    fn evidence_frames_bind_support_and_attribution() {
        let target = sym("a", &[]);
        let predecessor = sym("b", &[]);
        let timeout = CompletionCandidateVerdict::Unverified {
            predecessor: predecessor.clone(),
            reason: UnknownReason::Timeout,
        };
        let incomplete = CompletionCandidateVerdict::Unverified {
            predecessor: predecessor.clone(),
            reason: UnknownReason::Incomplete,
        };
        let literal = Sha256Digest::framed("test.literal", &[]);
        let mut timeout_payload = Vec::new();
        let mut incomplete_payload = Vec::new();
        push_completion_record(&mut timeout_payload, &timeout, &target, literal);
        push_completion_record(&mut incomplete_payload, &incomplete, &target, literal);
        assert_ne!(timeout_payload, incomplete_payload);

        let proved = CompletionCandidateVerdict::Undecided {
            predecessor: predecessor.clone(),
            support: SolverSupport::Proved,
        };
        let unknown = CompletionCandidateVerdict::Undecided {
            predecessor,
            support: SolverSupport::Unknown(UnknownReason::Timeout),
        };
        let mut proved_payload = Vec::new();
        let mut unknown_payload = Vec::new();
        push_completion_record(&mut proved_payload, &proved, &target, literal);
        push_completion_record(&mut unknown_payload, &unknown, &target, literal);
        assert_ne!(proved_payload, unknown_payload);

        let lhs = sym("k", &[sym("a", &[])]);
        let rhs = sym("m", &[sym("a", &[])]);
        let first = SynthesisEvidence::NegativeEntailed {
            negative: 0,
            clause: Some(0),
        };
        let second = SynthesisEvidence::NegativeEntailed {
            negative: 0,
            clause: Some(1),
        };
        let first_attempts = [
            (0, SolverSupport::Unknown(UnknownReason::Timeout)),
            (1, SolverSupport::Proved),
        ];
        let reversed_attempts = [
            (1, SolverSupport::Proved),
            (0, SolverSupport::Unknown(UnknownReason::Timeout)),
        ];
        let other_reason_attempts = [
            (0, SolverSupport::Unknown(UnknownReason::Incomplete)),
            (1, SolverSupport::Proved),
        ];
        let mut first_payload = Vec::new();
        let mut second_payload = Vec::new();
        push_synthesis_evidence_entry(&mut first_payload, &first, &lhs, &rhs, &first_attempts);
        push_synthesis_evidence_entry(&mut second_payload, &second, &lhs, &rhs, &first_attempts);
        assert_ne!(first_payload, second_payload);

        let mut reversed_payload = Vec::new();
        push_synthesis_evidence_entry(
            &mut reversed_payload,
            &first,
            &lhs,
            &rhs,
            &reversed_attempts,
        );
        assert_ne!(first_payload, reversed_payload);

        let mut other_reason_payload = Vec::new();
        push_synthesis_evidence_entry(
            &mut other_reason_payload,
            &first,
            &lhs,
            &rhs,
            &other_reason_attempts,
        );
        assert_ne!(first_payload, other_reason_payload);
    }

    #[cfg(feature = "completion")]
    #[test]
    fn preservation_outcome_is_three_valued() {
        let proved = |rule_index: usize| RulePreservation {
            direction: PreservationDirection::CompletedUnderOriginal,
            rule_index,
            support: SolverSupport::Proved,
        };
        let summary = RefutationSummary::new(0, 0);

        assert_eq!(
            preservation_headline(&[proved(0), proved(1)]),
            PreservationOutcome::Preserved
        );

        let refuted = preservation_headline(&[
            proved(0),
            RulePreservation {
                direction: PreservationDirection::CompletedUnderOriginal,
                rule_index: 1,
                support: SolverSupport::Refuted(summary),
            },
        ]);
        assert_eq!(
            refuted,
            PreservationOutcome::Refuted {
                direction: PreservationDirection::CompletedUnderOriginal,
                rule_index: 1,
                summary,
            }
        );

        let unknown = preservation_headline(&[
            proved(0),
            RulePreservation {
                direction: PreservationDirection::OriginalUnderCompleted,
                rule_index: 1,
                support: SolverSupport::Unknown(UnknownReason::Timeout),
            },
        ]);
        assert_eq!(
            unknown,
            PreservationOutcome::Unknown {
                direction: PreservationDirection::OriginalUnderCompleted,
                rule_index: 1,
                reason: UnknownReason::Timeout,
            }
        );

        // Refutation dominates an earlier undecided obligation.
        let dominated = preservation_headline(&[
            RulePreservation {
                direction: PreservationDirection::CompletedUnderOriginal,
                rule_index: 0,
                support: SolverSupport::Unknown(UnknownReason::Timeout),
            },
            RulePreservation {
                direction: PreservationDirection::CompletedUnderOriginal,
                rule_index: 1,
                support: SolverSupport::Refuted(summary),
            },
        ]);
        assert_eq!(
            dominated,
            PreservationOutcome::Refuted {
                direction: PreservationDirection::CompletedUnderOriginal,
                rule_index: 1,
                summary,
            }
        );

        // Vacuously preserved, reachable only through two empty systems.
        assert_eq!(preservation_headline(&[]), PreservationOutcome::Preserved);
    }
}
