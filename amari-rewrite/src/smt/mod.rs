// SPDX-License-Identifier: MIT OR Apache-2.0

//! Experimental, `std`-gated rewrite validation with vendored Z3 (0.25,
//! Task 50).
//!
//! `smt` is a non-default feature: a default build exposes no solver
//! surface and links no solver library. When enabled, the feature links
//! the `z3` Rust binding built against the vendored `z3-src` sources — this
//! module never starts an external process and never fetches a solver
//! binary at run time.
//!
//! # Supported fragment (frozen)
//!
//! Exactly one uninterpreted sort `T`, named by the signature digest;
//! exactly one uninterpreted function `T^n -> T` per ranked symbol
//! (arity 0 is a constant); one universally quantified flat equation
//! `forall b0..bk. lhs = rhs` per checked rule of the supplied
//! [`crate::trs::TermSystem`], with rule variables bound by that axiom
//! alone; and one ground disequality query over free variables of `T`.
//! There is no arithmetic, arrays, bitvectors, strings, sets, datatypes,
//! or nesting of quantifiers. Anything inside the fragment is supported
//! as written; ceilings ([`SmtConfig`]) and signature well-formedness
//! ([`Signature`]) are the only rejection boundaries.
//!
//! # Outcome discipline (non-negotiable)
//!
//! A certificate's evidence is one of three cases, and only one of them
//! is a proof:
//!
//! 1. `unsat` of `axioms AND lhs != rhs` is the ONLY proof of
//!    equivalence;
//! 2. `sat` is a refutation — a separating model exists, so the terms are
//!    NOT equivalent under the axioms — and is never a proof;
//! 3. `unknown` is never a proof either: it means the frozen profile
//!    could not decide, and the honest answer is "no claim".
//!
//! Raw model text is never public evidence. Model text, unknown-reason
//! strings, statistics, and native build details stay inside this module;
//! the public vocabulary is counts, static tags, and framed digests.
//!
//! ```
//! # use amari_rewrite::smt::{
//! #     EquivalenceEvidence, RankedSymbol, Signature, SmtConfig, Z3RewriteSolver,
//! # };
//! # use amari_rewrite::trs::{Rule, Term, TermSystem};
//! # use amari_rewrite::RewriteResult;
//! # fn main() -> RewriteResult<()> {
//! // Exclusive process-global ownership: initialize before solving.
//! Z3RewriteSolver::initialize().expect("exclusive Z3 ownership");
//! let signature = Signature::new(vec![
//!     RankedSymbol::new("f", 1),
//!     RankedSymbol::new("g", 1),
//!     RankedSymbol::new("a", 0),
//!     RankedSymbol::new("b", 0),
//! ])
//! .expect("valid signature");
//! let system = TermSystem::new(vec![Rule::new(
//!     Term::sym("f", [Term::var("x")]),
//!     Term::sym("g", [Term::var("x")]),
//! )?]);
//! let solver = Z3RewriteSolver::new(signature, system, SmtConfig::default())
//!     .expect("admitted system");
//!
//! // unsat of the disequality: the only proof.
//! let proved = solver
//!     .check_equivalence(
//!         &Term::sym("f", [Term::constant("a")]),
//!         &Term::sym("g", [Term::constant("a")]),
//!     )
//!     .expect("admitted obligation");
//! assert_eq!(proved.evidence(), &EquivalenceEvidence::Proved);
//!
//! // sat is a refutation, and unknown is a no-claim. Neither proves.
//! let other = solver
//!     .check_equivalence(
//!         &Term::sym("f", [Term::constant("a")]),
//!         &Term::sym("f", [Term::constant("b")]),
//!     )
//!     .expect("admitted obligation");
//! assert!(matches!(
//!     other.evidence(),
//!     EquivalenceEvidence::Refuted(_) | EquivalenceEvidence::Unknown(_)
//! ));
//! # Ok(())
//! # }
//! ```
//!
//! # Integration evidence (0.25, Task 52)
//!
//! `integrate_completion_candidates`, `check_completion_preservation`, and
//! [`attach_synthesis_evidence`] attach solver evidence to core completion and
//! synthesis values. They are opt-in and they never act as an authority:
//!
//! | core value | integration role |
//! | --- | --- |
//! | `completion::inverse::GuidedSearchOutcome` | the required original-system derivation, unchanged |
//! | `completion::inverse::CompletionGuidance` | candidate generation only (equational evidence) |
//! | `synthesis::InverseSynthesisOutcome` | the promotion verdict, unchanged |
//! | [`SolverSupport`] | supporting evidence: `Proved`, `Refuted(counts)`, `Unknown(tag)` |
//!
//! Three-valued discipline, exhaustively:
//!
//! 1. `Proved` (`unsat` of the disequality) is the only supporting proof.
//! 2. `Refuted` (a separating model) is a **concrete** refutation and rejects
//!    the specific candidate, rule, or clause it names. It never redefines a
//!    core verdict and never rejects anything else.
//! 3. `Unknown` never rejects and never promotes. A candidate whose solver
//!    obligation is undecided is reported as visibility only.
//!
//! A solver proof of theory equality **never** substitutes for a required
//! directed derivation: a completed-system candidate that is theory-equal to
//! the target but cannot reach the target under the original directed rules is
//! reported as `CompletionCandidateVerdict::TheoryEqualWithoutDerivation`,
//! not as a witness: the missing directed derivation is candidate → target.
//! Likewise a synthesis candidate whose equations separate the supplied
//! negatives is still `Candidate` only through core replay.
//!
//! Raw model text, diagnostics, paths, and native build details never appear
//! in any value here: the public vocabulary is counts, static tags, and framed
//! digests.
//!
//! # Frozen profile
//!
//! [`SolverProfile`] fixes the tactic (`smt`), the parameter vector
//! (`auto_config`, `timeout`, `random_seed`, `smt.mbqi`,
//! `smt.ematching`), the profile version tag, and the linked Z3 version.
//! The timeout is the only caller-tunable solver parameter, and it is
//! bound into both the configuration digest and the profile digest, so a
//! certificate cannot be replayed against a different timeout without
//! changing identity.
//!
//! # Relation and residual obligations (0.25, Task 51)
//!
//! [`Z3RelationValidator`] adds two solver-backed obligations over the
//! existing core authority. Neither one redefines a core verdict:
//!
//! | core `normalize` | verdict | `solver()` |
//! | --- | --- | --- |
//! | `Unsatisfiable` | `CoreUnsatisfiable` | `None` |
//! | `UnsupportedTheory` | `CoreUnsupportedTheory` | `None` |
//! | `Satisfiable` + `sat` | `Solver(Satisfiable(..))` | `Some` |
//! | `Satisfiable` + `unsat` | `Solver(Refuted)` | `Some` |
//! | `Satisfiable` + `unknown` | `Solver(Unknown(..))` | `Some` |
//!
//! A core verdict is reported as a core verdict with no solver identity:
//! no Z3 object is constructed and no caller constraint term is hashed,
//! encoded, or counted. A solver
//! refutation of the residual obligation is a separate value
//! ([`ConstraintEvidence::Refuted`]) and never becomes
//! `ConstraintOutcome::Unsatisfiable`; core normalization stays
//! authoritative for "this set is contradictory". `unknown` never proves,
//! is never satisfiable, and is never refuted. The round-trip obligation
//! reuses core replay as its exact authority and only decides whether the
//! reconstructed source is theory-equal to the step target.

mod certificate;
mod config;
mod integration;
mod relation;
mod signature;
mod solver;
mod translate;

pub use crate::relation::RankedSymbol;
pub use certificate::{
    query_hash, system_hash, EquivalenceCertificate, EquivalenceEvidence, RefutationSummary,
    ResourceObservation, SolverIdentity, UnknownReason,
};
pub use config::{SmtConfig, SmtResources, SolverProfile};
pub use integration::{
    attach_synthesis_evidence, EvidenceKind, IntegrationLimits, SolverSupport, SynthesisEvidence,
    SynthesisIntegration, SynthesisIntegrationCertificate,
};
#[cfg(feature = "completion")]
pub use integration::{
    check_completion_preservation, integrate_completion_candidates, CompletionCandidateVerdict,
    CompletionIntegration, CompletionIntegrationCertificate, CompletionPreservation,
    CompletionPreservationCertificate, PreservationDirection, PreservationOutcome,
    RulePreservation,
};
pub use relation::{
    classify_constraint_outcome, encode_constraints, relation_hash, ConstraintCertificate,
    ConstraintClass, ConstraintEvidence, ConstraintObservation, ConstraintVerdict,
    EncodedConstraintSide, EncodedConstraints, RelationError, RoundTripCertificate,
    RoundTripEvidence, RoundTripObservation, SatisfiabilitySummary, Z3RelationValidator,
};
pub use signature::Signature;
#[cfg(test)]
pub(crate) use solver::Z3_BOUNDARY;
pub use solver::{classify_unknown_reason, Z3RewriteSolver};
pub use translate::{
    bound_variable_name, encode_query, encode_rule, free_variable_name, function_name,
    function_name_checked, term_sort_name, CanonicalName, EncodedQuery, EncodedRule, EncodedTerm,
    Variables, MAX_TERM_DEPTH,
};

/// Interface for solver-backed rewrite validation.
pub trait RewriteSolver {
    /// Solver term representation.
    type Term;
    /// Proof or validation certificate.
    type Certificate;
    /// Solver error.
    type Error;

    /// Prove or validate equivalence of two terms.
    fn prove_equivalent(
        &self,
        lhs: &Self::Term,
        rhs: &Self::Term,
    ) -> Result<Self::Certificate, Self::Error>;
}

/// Typed, sanitized SMT failure.
///
/// Static resource names, counts, and ceilings only: no caller symbol
/// text, no paths, and no Z3 diagnostic strings ever appear in a value of
/// this type.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SmtError {
    /// A caller-supplied ceiling is zero or above its hard maximum.
    #[error("invalid smt limit: {resource} (value {value}, ceiling {ceiling})")]
    InvalidLimit {
        /// Static resource name.
        resource: &'static str,
        /// Rejected value.
        value: usize,
        /// Hard ceiling for the resource.
        ceiling: usize,
    },
    /// An obligation exceeded a validated ceiling.
    #[error("smt resource exhausted: {resource} (limit {limit})")]
    LimitExceeded {
        /// Static resource name.
        resource: &'static str,
        /// The ceiling that was exceeded.
        limit: usize,
    },
    /// The signature declares no symbols.
    #[error("empty smt signature")]
    EmptySignature,
    /// The signature repeats one ranked symbol.
    #[error("duplicate smt signature symbol at canonical ordinal {ordinal}")]
    DuplicateSymbol {
        /// Canonical ordinal of the later duplicate.
        ordinal: usize,
    },
    /// The signature declares one name with two arities.
    #[error(
        "smt signature rank conflict at canonical ordinal {ordinal}: arity {arity} after {declared}"
    )]
    RankConflict {
        /// Canonical ordinal of the offending entry.
        ordinal: usize,
        /// The offending entry's arity.
        arity: usize,
        /// The arity declared first for that name.
        declared: usize,
    },
    /// A signature symbol's arity is above the rank ceiling.
    #[error("smt signature symbol {ordinal} has arity {arity} above the rank ceiling")]
    RankTooLarge {
        /// Input ordinal of the offending symbol.
        ordinal: usize,
        /// The offending arity.
        arity: usize,
    },
    /// A rule RHS introduces a variable absent from its LHS.
    #[error("smt rule RHS introduces an unbound variable at canonical ordinal {ordinal}")]
    UnboundRuleVariable {
        /// First RHS-only variable's canonical ordinal.
        ordinal: usize,
    },
    /// An identifier exceeds the borrowed-byte admission ceiling.
    #[error("identifier at node {node} has {value} bytes (limit {limit})")]
    IdentifierTooLong {
        /// Input/canonical node ordinal.
        node: usize,
        /// Identifier length in bytes.
        value: usize,
        /// Fixed identifier-byte ceiling.
        limit: usize,
    },
    /// A term applies a symbol the signature does not declare.
    #[error("term node {node} applies an undeclared symbol of arity {arity}")]
    UndeclaredSymbol {
        /// Preorder node index of the offending application.
        node: usize,
        /// The applied arity.
        arity: usize,
    },
    /// A term applies a declared symbol at the wrong arity.
    #[error("term node {node} applies a symbol of arity {found} declared with arity {declared}")]
    ArityMismatch {
        /// Preorder node index of the offending application.
        node: usize,
        /// Declared arity.
        declared: usize,
        /// Applied arity.
        found: usize,
    },
    /// A backend outcome the module cannot represent as evidence.
    #[error("smt backend failure: {kind}")]
    Backend {
        /// The observable failure.
        kind: BackendFailureKind,
    },
}

/// Observable backend or setup failure. `InitializationRequired` and
/// `AmbientConfiguration` are pre-solver setup rejections; `ModelUnavailable`
/// means a reported-`sat` result supplied no usable separating model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BackendFailureKind {
    /// Amari has not been explicitly initialized for exclusive Z3 ownership.
    #[error("Z3RewriteSolver::initialize() is required before solving")]
    InitializationRequired,
    /// The initialized Z3 global profile changed or setup was otherwise
    /// unsupported. First initialization writes the baseline; later calls only
    /// verify it and never reset drift.
    #[error("Z3 global profile drift or unsupported setup")]
    AmbientConfiguration,
    /// The solver reported satisfiable but supplied no usable separating model.
    #[error("the solver reported satisfiable but supplied no model")]
    ModelUnavailable,
}
