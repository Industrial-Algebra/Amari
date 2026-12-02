//! Lightweight rule synthesis helpers.

mod anti_unify;
mod inference;
mod inverse;
mod refinement;

pub use anti_unify::{anti_unify, anti_unify_all, anti_unify_iter, VarGen};
pub use inference::{infer_rule, infer_rules};
#[cfg(feature = "smt")]
pub use inverse::synthesize_inverse_with_provenance;
pub use inverse::{
    synthesize_inverse, InverseClause, InverseEvidence, InverseRefutation, InverseSynthesisConfig,
    InverseSynthesisOutcome, InverseUnknownReason, InverseWitness, ResidualSchema,
};
pub use refinement::{
    specialize_rules, CoverageReport, InconclusiveReason, RuleCoverage, SpecializationConfig,
    SpecializationOutcome,
};

/// Crate-internal reuse of the exact example canonicalization core uses.
///
/// `smt::integration` attaches solver evidence at the same canonical
/// indices `synthesize_inverse` reports, so it must not fork the
/// ordering rule; the function itself stays private to the crate.
#[cfg(feature = "smt")]
pub(crate) use inverse::{candidate_provenance, examples_provenance};
#[cfg(feature = "smt")]
pub(crate) use refinement::{admit_term, canonical_examples};
