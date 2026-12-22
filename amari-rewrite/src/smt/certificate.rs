// SPDX-License-Identifier: MIT OR Apache-2.0

//! Digests, sanitized evidence, and equivalence certificates.
//!
//! A certificate binds five identities — signature, rule system,
//! configuration, frozen profile, and query — plus a solver identity and a
//! count-only resource observation. Evidence is exhaustive and sanitized:
//! `Proved` carries nothing, `Refuted` carries model counts, and `Unknown`
//! carries one of two static tags. No model text, no solver diagnostic, and
//! no caller symbol text ever appears in a certificate.

use alloc::vec::Vec;

use crate::relation::Sha256Digest;
use crate::trs::{Term, TermSystem};

use super::config::{count_u64, push_text};
use super::signature::Signature;
use super::SolverProfile;

/// Frame label for one rule's canonical side digests.
const AXIOM_TERM_FRAME: &str = "amari.smt.axiom-term/v1";
/// Frame label for one query's canonical side digests.
const QUERY_TERM_FRAME: &str = "amari.smt.query-term/v1";
/// Frame label for the rule-system digest.
const SYSTEM_FRAME: &str = "amari.smt.system/v1";
/// Frame label for the query digest.
const QUERY_FRAME: &str = "amari.smt.query/v1";
/// Frame label for the certificate digest.
const CERTIFICATE_FRAME: &str = "amari.smt.certificate/v1";

/// Outcome tag for a proof.
const OUTCOME_PROVED: u8 = 0;
/// Outcome tag for a refutation.
const OUTCOME_REFUTED: u8 = 1;
/// Outcome tag for an undecided obligation.
const OUTCOME_UNKNOWN: u8 = 2;
/// Reason tag for evidence with no reason.
const REASON_NONE: u8 = 0;
/// Reason tag for a timeout.
const REASON_TIMEOUT: u8 = 1;
/// Reason tag for incompleteness.
const REASON_INCOMPLETE: u8 = 2;

/// Why the frozen profile could not decide an obligation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownReason {
    /// The solver reached the timeout.
    Timeout,
    /// The solver reported an incomplete result.
    Incomplete,
}

/// The solver selection a certificate was issued under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolverIdentity {
    /// The one tactic this module instantiates.
    pub tactic: &'static str,
    /// The frozen profile version tag.
    pub profile: &'static str,
    /// The linked Z3 version string.
    pub z3_version: &'static str,
}

impl SolverIdentity {
    /// The only identity this module can issue: the frozen profile.
    pub(crate) fn fixed() -> Self {
        Self {
            tactic: SolverProfile::TACTIC,
            profile: SolverProfile::ID,
            z3_version: SolverProfile::z3_version(),
        }
    }
}

/// Why a refutation is not a proof: a model separates the two sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefutationSummary {
    free_variables: usize,
    distinct_classes: usize,
}

impl RefutationSummary {
    /// Count the free variables and the distinct model classes.
    pub(crate) fn new(free_variables: usize, distinct_classes: usize) -> Self {
        Self {
            free_variables,
            distinct_classes,
        }
    }

    /// How many free variables the query had.
    pub fn free_variables(&self) -> usize {
        self.free_variables
    }

    /// How many distinct values the model assigned them.
    pub fn distinct_classes(&self) -> usize {
        self.distinct_classes
    }
}

/// What a solver run established: at most one of these is a proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquivalenceEvidence {
    /// `axioms AND lhs != rhs` is unsatisfiable: equivalence is proved.
    Proved,
    /// `axioms AND lhs != rhs` is satisfiable: a separating model exists.
    Refuted(RefutationSummary),
    /// The frozen profile could not decide; never a proof.
    Unknown(UnknownReason),
}

/// The five identity digests a certificate binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CertificateBindings {
    /// The signature identity.
    pub(crate) signature: Sha256Digest,
    /// The rule-system identity.
    pub(crate) system: Sha256Digest,
    /// The configuration identity.
    pub(crate) config: Sha256Digest,
    /// The frozen-profile identity.
    pub(crate) profile: Sha256Digest,
    /// The query identity.
    pub(crate) query: Sha256Digest,
}

/// Counts only: no term text, no model text, no diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceObservation {
    /// Term nodes metered for the whole obligation.
    pub term_nodes: usize,
    /// Distinct free variables of the query.
    pub free_variables: usize,
    /// Rule axioms asserted.
    pub rules: usize,
    /// Assertions made (the axioms plus the disequality).
    pub assertions: usize,
}

/// A certificate an equivalence proof, refutation, or unknown outcome was
/// issued under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquivalenceCertificate {
    evidence: EquivalenceEvidence,
    solver: SolverIdentity,
    bindings: CertificateBindings,
    resources: ResourceObservation,
}

impl EquivalenceCertificate {
    /// The sanitized outcome.
    pub fn evidence(&self) -> &EquivalenceEvidence {
        &self.evidence
    }

    /// The solver selection the outcome was produced under.
    pub fn solver(&self) -> &SolverIdentity {
        &self.solver
    }

    /// The signature identity.
    pub fn signature_hash(&self) -> Sha256Digest {
        self.bindings.signature
    }

    /// The rule-system identity.
    pub fn system_hash(&self) -> Sha256Digest {
        self.bindings.system
    }

    /// The configuration identity.
    pub fn config_hash(&self) -> Sha256Digest {
        self.bindings.config
    }

    /// The frozen-profile identity.
    pub fn profile_hash(&self) -> Sha256Digest {
        self.bindings.profile
    }

    /// The query identity.
    pub fn query_hash(&self) -> Sha256Digest {
        self.bindings.query
    }

    /// The count-only resource observation.
    pub fn resources(&self) -> &ResourceObservation {
        &self.resources
    }

    /// Identity and outcome digest.
    ///
    /// Model-dependent witness data is NOT included, so identity-equal,
    /// outcome-equal runs share a digest.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::new();
        let (outcome, reason) = match self.evidence {
            EquivalenceEvidence::Proved => (OUTCOME_PROVED, REASON_NONE),
            EquivalenceEvidence::Refuted(_) => (OUTCOME_REFUTED, REASON_NONE),
            EquivalenceEvidence::Unknown(UnknownReason::Timeout) => {
                (OUTCOME_UNKNOWN, REASON_TIMEOUT)
            }
            EquivalenceEvidence::Unknown(UnknownReason::Incomplete) => {
                (OUTCOME_UNKNOWN, REASON_INCOMPLETE)
            }
        };
        payload.push(outcome);
        payload.push(reason);
        for digest in [
            self.bindings.signature,
            self.bindings.system,
            self.bindings.config,
            self.bindings.profile,
            self.bindings.query,
        ] {
            payload.extend_from_slice(digest.as_bytes());
        }
        push_text(&mut payload, self.solver.tactic);
        push_text(&mut payload, self.solver.profile);
        push_text(&mut payload, self.solver.z3_version);
        for count in [
            self.resources.term_nodes,
            self.resources.free_variables,
            self.resources.rules,
            self.resources.assertions,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        Sha256Digest::framed(CERTIFICATE_FRAME, &payload)
    }

    /// True only for [`EquivalenceEvidence::Proved`].
    ///
    /// A refutation and an unknown outcome never prove equivalence.
    pub fn proves_equivalence(&self) -> bool {
        matches!(self.evidence, EquivalenceEvidence::Proved)
    }

    /// Issue a certificate. Crate-private: certificates are obtainable only
    /// from a solver run, never by construction.
    pub(crate) fn issue(
        evidence: EquivalenceEvidence,
        identity: SolverIdentity,
        bindings: CertificateBindings,
        resources: ResourceObservation,
    ) -> Self {
        Self {
            evidence,
            solver: identity,
            bindings,
            resources,
        }
    }
}

/// Alpha-canonical digest of a rule system under this signature.
///
/// **Unbounded pure helper:** raw caller terms are not admitted here. The
/// bounded authority is a validated [`Z3RewriteSolver`](crate::smt::Z3RewriteSolver):
/// call this with its `signature()` and `system()` accessors.
///
/// Each rule's two sides are canonicalized under a namespace shared across
/// that rule only, so rule-variable renaming is invisible while the rule
/// order remains bound.
pub fn system_hash(signature: &Signature, system: &TermSystem) -> Sha256Digest {
    let mut payload = Vec::new();
    payload.extend_from_slice(signature.digest().as_bytes());
    let count = u32::try_from(system.rules().len()).unwrap_or(u32::MAX);
    payload.extend_from_slice(&count.to_le_bytes());
    for rule in system.rules() {
        let sides = Sha256Digest::canonical_terms(AXIOM_TERM_FRAME, &[rule.lhs(), rule.rhs()]);
        for digest in &sides {
            payload.extend_from_slice(digest.as_bytes());
        }
    }
    Sha256Digest::framed(SYSTEM_FRAME, &payload)
}

/// Alpha-canonical digest of one ordered query under a shared namespace.
///
/// **Unbounded pure helper:** raw caller terms are not admitted here and the
/// canonical side payloads may be large. Use [`encode_query`](crate::smt::encode_query)
/// with an [`SmtResources`](crate::smt::SmtResources) budget before hashing,
/// or use the fully admitted [`Z3RewriteSolver`](crate::smt::Z3RewriteSolver)
/// certificate path.
pub fn query_hash(lhs: &Term, rhs: &Term) -> Sha256Digest {
    let sides = Sha256Digest::canonical_terms(QUERY_TERM_FRAME, &[lhs, rhs]);
    let mut payload = Vec::new();
    for digest in &sides {
        payload.extend_from_slice(digest.as_bytes());
    }
    Sha256Digest::framed(QUERY_FRAME, &payload)
}

#[cfg(test)]
mod tests {
    use super::{
        CertificateBindings, EquivalenceCertificate, EquivalenceEvidence, ResourceObservation,
        SolverIdentity, UnknownReason,
    };
    use crate::relation::Sha256Digest;

    fn certificate(evidence: EquivalenceEvidence) -> EquivalenceCertificate {
        let digest = Sha256Digest::from_bytes([0u8; 32]);
        EquivalenceCertificate::issue(
            evidence,
            SolverIdentity::fixed(),
            CertificateBindings {
                signature: digest,
                system: digest,
                config: digest,
                profile: digest,
                query: digest,
            },
            ResourceObservation {
                term_nodes: 0,
                free_variables: 0,
                rules: 0,
                assertions: 1,
            },
        )
    }

    #[test]
    fn unknown_evidence_never_proves() {
        for reason in [UnknownReason::Timeout, UnknownReason::Incomplete] {
            let certificate = certificate(EquivalenceEvidence::Unknown(reason));
            assert!(!certificate.proves_equivalence());
            assert_eq!(
                certificate.evidence(),
                &EquivalenceEvidence::Unknown(reason)
            );
        }
        assert!(certificate(EquivalenceEvidence::Proved).proves_equivalence());
    }

    #[test]
    fn unknown_reasons_change_the_outcome_digest() {
        let timeout = certificate(EquivalenceEvidence::Unknown(UnknownReason::Timeout));
        let incomplete = certificate(EquivalenceEvidence::Unknown(UnknownReason::Incomplete));
        assert_ne!(timeout.digest(), incomplete.digest());
    }
}
