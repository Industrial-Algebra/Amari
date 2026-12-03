// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed residuals for exact backward replay (0.25 Cohort 2).
//!
//! A normal rewrite may erase information. Exact reversal uses a
//! [`RewriteResidual`] produced during forward execution: rule
//! identity, position, erased bindings (LHS variables absent from the
//! RHS), and source/target authority hashes. Replay validates every
//! field, reconstructs privately, compares the literal, name-sensitive source
//! digest (distinct from an alpha-canonical relation digest),
//! and returns only on exact match. This is a consistency check, not source
//! authentication: trusting the original source requires a trusted residual
//! or an independently trusted source digest.
//!
//! ```
//! # use amari_rewrite::relation::RelationLimits;
//! # use amari_rewrite::reversible::ReversibleStep;
//! # use amari_rewrite::trs::{Rule, Term, TermSystem};
//! # use amari_rewrite::{Path, RewriteError, RewriteResult};
//! # fn main() -> RewriteResult<()> {
//! let rule = Rule::new(
//!     Term::sym("f", [Term::var("X"), Term::var("Y")]),
//!     Term::sym("g", [Term::var("X")]),
//! )?;
//! let system = TermSystem::new(vec![rule.clone()]);
//! let source = Term::sym("f", [Term::constant("a"), Term::constant("b")]);
//! let step = ReversibleStep::apply(
//!     &system,
//!     &source,
//!     &rule,
//!     &Path::root(),
//!     &RelationLimits::default(),
//! )?;
//! // The erased binding is recorded; replay recovers the exact source.
//! assert_eq!(step.residual.erased_bindings.len(), 1);
//! assert_eq!(
//!     step.residual.replay(&system, &step.target, &RelationLimits::default())?,
//!     source,
//! );
//! // Changing the binding without its digest creates an inconsistent pair.
//! let mut forged = step.residual.clone();
//! forged.erased_bindings[0].1 = Term::constant("c");
//! assert!(matches!(
//!     forged.replay(&system, &step.target, &RelationLimits::default()),
//!     Err(RewriteError::ResidualMismatch { .. })
//! ));
//! # Ok(())
//! # }
//! ```

mod residual;
mod step;
mod system;

pub(crate) use crate::relation::digest::literal_term_digest;
#[cfg(feature = "smt")]
pub(crate) use crate::relation::digest::literal_term_metered;
#[cfg(feature = "smt")]
pub(crate) use residual::ReplayShapes;
pub use residual::RewriteResidual;
pub use step::{ForwardTransition, ReversibleStep};
pub use system::{BidirectionalRule, BidirectionalStep, BidirectionalSystem};
