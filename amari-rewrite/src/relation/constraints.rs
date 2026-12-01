// SPDX-License-Identifier: MIT OR Apache-2.0

//! Normalized first-order constraint sets.
//!
//! Normalization solves equalities through the deterministic unifier,
//! applies the resulting substitution to disequalities, drops
//! tautologies, detects contradictions, and retains canonical
//! residuals. Canonical order and side order use the alpha-canonical
//! encoding, so results are insertion-order- and name-independent.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use crate::analysis::unify_with;
use crate::error::{RewriteError, RewriteResult};
use crate::inverse::apply_checked;
use crate::relation::digest::{
    dedup_unordered_constraints, encode_term_metered, structural_eq_metered,
};
use crate::relation::{RelationLimits, RelationResources, Sha256Digest};
use crate::trs::{Substitution, Term};

/// A first-order term constraint.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub enum TermConstraint {
    /// Two terms must be equal.
    Equal(Term, Term),
    /// Two terms must remain distinct.
    NotEqual(Term, Term),
}

impl TermConstraint {
    /// Canonical alpha-invariant digest: the constraint is encoded as
    /// one structure so variables renumber consistently across both
    /// sides.
    pub fn canonical_digest(&self) -> Sha256Digest {
        let mut variables = Vec::new();
        let mut encoding = Vec::new();
        match self {
            Self::Equal(left, right) => {
                encoding.push(0x10);
                crate::relation::digest::encode_term(left, &mut variables, &mut encoding);
                crate::relation::digest::encode_term(right, &mut variables, &mut encoding);
            }
            Self::NotEqual(left, right) => {
                encoding.push(0x11);
                crate::relation::digest::encode_term(left, &mut variables, &mut encoding);
                crate::relation::digest::encode_term(right, &mut variables, &mut encoding);
            }
        }
        Sha256Digest::framed("amari.relation.constraint/v1", &encoding)
    }

    /// Metered side ordering with borrowed identifier-byte admission.
    fn canonical_side_order_metered(
        self,
        resources: &mut RelationResources,
    ) -> RewriteResult<Self> {
        match self {
            Self::NotEqual(left, right) => {
                let total = term_emission_len(&left, resources)?
                    .saturating_add(term_emission_len(&right, resources)?);
                resources.record_operations(total)?;
                let mut unbounded = RelationResources::unbounded();
                let mut variables = Vec::new();
                let mut indices = BTreeMap::new();
                let mut left_bytes = Vec::with_capacity(total);
                encode_term_metered(
                    &left,
                    &mut variables,
                    &mut indices,
                    &mut left_bytes,
                    &mut unbounded,
                )?;
                let mut variables = Vec::new();
                let mut indices = BTreeMap::new();
                let mut right_bytes = Vec::new();
                encode_term_metered(
                    &right,
                    &mut variables,
                    &mut indices,
                    &mut right_bytes,
                    &mut unbounded,
                )?;
                resources.record_operations(left_bytes.len().saturating_add(right_bytes.len()))?;
                if right_bytes < left_bytes {
                    Ok(Self::NotEqual(right, left))
                } else {
                    Ok(Self::NotEqual(left, right))
                }
            }
            other => Ok(other),
        }
    }

    /// One metered canonical key, cached by the caller before sorting.
    fn canonical_digest_metered(
        &self,
        resources: &mut RelationResources,
    ) -> RewriteResult<Sha256Digest> {
        let total = match self {
            Self::Equal(left, right) | Self::NotEqual(left, right) => 1usize
                .saturating_add(term_emission_len(left, resources)?)
                .saturating_add(term_emission_len(right, resources)?),
        };
        resources.record_operations(total)?;
        let mut unbounded = RelationResources::unbounded();
        let mut variables = Vec::new();
        let mut indices = BTreeMap::new();
        let mut encoding = Vec::with_capacity(total);
        match self {
            Self::Equal(left, right) => {
                encoding.push(0x10);
                encode_term_metered(
                    left,
                    &mut variables,
                    &mut indices,
                    &mut encoding,
                    &mut unbounded,
                )?;
                encode_term_metered(
                    right,
                    &mut variables,
                    &mut indices,
                    &mut encoding,
                    &mut unbounded,
                )?;
            }
            Self::NotEqual(left, right) => {
                encoding.push(0x11);
                encode_term_metered(
                    left,
                    &mut variables,
                    &mut indices,
                    &mut encoding,
                    &mut unbounded,
                )?;
                encode_term_metered(
                    right,
                    &mut variables,
                    &mut indices,
                    &mut encoding,
                    &mut unbounded,
                )?;
            }
        }
        debug_assert_eq!(encoding.len(), total);
        resources.record_operations(
            "amari.relation.constraint/v1"
                .len()
                .saturating_add(4)
                .saturating_add(encoding.len()),
        )?;
        Ok(Sha256Digest::framed(
            "amari.relation.constraint/v1",
            &encoding,
        ))
    }
}

/// The result of normalizing a constraint set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstraintOutcome {
    /// Equalities solved; residuals are canonical disequalities.
    Satisfiable {
        /// The solving substitution.
        substitution: Substitution,
        /// Canonical residual disequalities (alpha-canonically
        /// ordered, sides canonicalized).
        residuals: Vec<TermConstraint>,
    },
    /// The set is contradictory.
    Unsatisfiable,
    /// A constraint requires a theory this engine does not support.
    /// Reserved for theory constraints (SMT bridge cohort); no term
    /// constraint is ever unsupported.
    UnsupportedTheory,
}

/// A set of first-order term constraints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct ConstraintSet {
    constraints: Vec<TermConstraint>,
}

impl ConstraintSet {
    /// An empty constraint set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a constraint.
    pub fn insert(&mut self, constraint: TermConstraint) {
        self.constraints.push(constraint);
    }

    /// Borrow the raw constraints (insertion order).
    pub fn constraints(&self) -> &[TermConstraint] {
        &self.constraints
    }

    /// Number of constraints.
    pub fn len(&self) -> usize {
        self.constraints.len()
    }

    /// Canonical alpha-invariant digest of the WHOLE set.
    ///
    /// Every constraint is encoded under one variable-renaming environment
    /// shared across the set, so variables are renumbered by first structural
    /// occurrence over the whole set (preorder, in set order) and
    /// co-occurrence relationships are part of the identity. Per-constraint
    /// digests cannot express the identity of a *set*: each restarts
    /// renumbering at zero, so `{X != a, X != b}` and `{X != a, Y != b}` —
    /// different sets, because only the first shares one variable across its
    /// two constraints — hashed identically (PR #357 round 3 P2a).
    ///
    /// Alpha-equivalent sets still share a digest: a consistently renamed set
    /// produces the same index sequence. The frame is distinct from the
    /// single-constraint frame, so a set digest never stands in for one.
    pub fn canonical_digest(&self) -> Sha256Digest {
        let mut variables = Vec::new();
        let mut encoding = Vec::new();
        encoding.extend_from_slice(&(self.constraints.len() as u32).to_le_bytes());
        for constraint in &self.constraints {
            match constraint {
                TermConstraint::Equal(left, right) => {
                    encoding.push(0x10);
                    crate::relation::digest::encode_term(left, &mut variables, &mut encoding);
                    crate::relation::digest::encode_term(right, &mut variables, &mut encoding);
                }
                TermConstraint::NotEqual(left, right) => {
                    encoding.push(0x11);
                    crate::relation::digest::encode_term(left, &mut variables, &mut encoding);
                    crate::relation::digest::encode_term(right, &mut variables, &mut encoding);
                }
            }
        }
        Sha256Digest::framed("amari.relation.constraints/v1", &encoding)
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.constraints.is_empty()
    }

    /// Normalize: solve equalities, apply the substitution, drop
    /// tautologies, detect contradictions, and retain canonical
    /// disequality residuals.
    pub fn normalize(&self, limits: &RelationLimits) -> RewriteResult<ConstraintOutcome> {
        let mut resources = RelationResources::new(limits);
        resources.record_constraints(self.constraints.len())?;
        self.normalize_with_resources(&mut resources)
    }

    /// Normalize with the caller's existing operation meter. Task 51 shares
    /// one budget from borrowed admission through canonicalization and hash
    /// preparation instead of restarting the allowance here.
    pub(crate) fn normalize_with_resources(
        &self,
        resources: &mut RelationResources,
    ) -> RewriteResult<ConstraintOutcome> {
        let mut substitution = Substitution::new();
        let mut disequalities: Vec<(&Term, &Term)> = Vec::new();
        for constraint in &self.constraints {
            match constraint {
                TermConstraint::Equal(left, right) => {
                    match unify_with(&mut substitution, left, right, resources) {
                        Ok(()) => {}
                        Err(RewriteError::UnificationFailure { .. }) => {
                            return Ok(ConstraintOutcome::Unsatisfiable);
                        }
                        Err(error) => return Err(error),
                    }
                }
                TermConstraint::NotEqual(left, right) => {
                    disequalities.push((left, right));
                }
            }
        }

        let mut residuals: Vec<TermConstraint> = Vec::new();
        for (left, right) in disequalities {
            let left = apply_checked(&substitution, left, resources)?;
            let right = apply_checked(&substitution, right, resources)?;
            if structural_eq_metered(&left, &right, resources)? {
                return Ok(ConstraintOutcome::Unsatisfiable);
            }
            // Structural tautology check: sides that can never unify
            // (disjoint heads/arity at every corresponding position)
            // make the disequality vacuously true. This is a
            // conservative syntactic check — it never binds variables
            // and never spends the operation budget on probes.
            if definitely_distinct(&left, &right, resources)? {
                continue;
            }
            residuals.push(
                TermConstraint::NotEqual(left, right).canonical_side_order_metered(resources)?,
            );
        }
        // Deduplicate exact unordered rows before decorating or sorting.
        let retained = dedup_unordered_constraints(&residuals, true, resources)?;
        let keep: BTreeSet<usize> = retained.into_iter().map(|(index, _)| index).collect();
        let residuals: Vec<TermConstraint> = residuals
            .into_iter()
            .enumerate()
            .filter(|(index, _)| keep.contains(index))
            .map(|(_, residual)| residual)
            .collect();
        // Admit one key encoding per residual, then sort the cached keys;
        // `sort_by_key` may otherwise recompute a full digest per comparison.
        resources.record_operations(residuals.len())?;
        let mut digested: Vec<(Sha256Digest, TermConstraint)> = Vec::new();
        for residual in residuals {
            let digest = residual.canonical_digest_metered(resources)?;
            digested.push((digest, residual));
        }
        digested.sort_by_key(|(digest, _)| *digest);
        let mut seen = BTreeSet::new();
        let mut deduped = Vec::new();
        for (_, residual) in &digested {
            resources.record_operations(1)?;
            if seen.insert(residual) {
                deduped.push(residual.clone());
            }
        }
        let residuals = deduped;
        Ok(ConstraintOutcome::Satisfiable {
            substitution,
            residuals,
        })
    }
}

fn term_emission_len(term: &Term, resources: &mut RelationResources) -> RewriteResult<usize> {
    let mut bytes = 0usize;
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        resources.record_operations(1)?;
        match node {
            Term::Var(_) => bytes = bytes.saturating_add(5),
            Term::Sym(symbol, args) => {
                bytes = bytes
                    .saturating_add(9)
                    .saturating_add(symbol.as_str().len());
                let pending = stack.len().saturating_add(args.len());
                if pending > resources.remaining_operations() {
                    return Err(RewriteError::RelationLimitExceeded {
                        resource: "operations",
                        limit: resources.max_operations(),
                    });
                }
                stack.extend(args.iter().rev());
            }
        }
    }
    Ok(bytes)
}

/// Conservative structural check: true when the terms can never unify
/// (disjoint symbol heads or arities at a corresponding position).
/// Either side being a variable means "not definitely distinct".
fn definitely_distinct(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let mut stack = Vec::from([(left, right)]);
    while let Some((left, right)) = stack.pop() {
        resources.record_operations(1)?;
        if let (Term::Sym(left, left_args), Term::Sym(right, right_args)) = (left, right) {
            if left_args.len() != right_args.len()
                || !crate::relation::digest::literal_name_eq_metered(
                    left.as_str(),
                    right.as_str(),
                    resources,
                )?
            {
                return Ok(true);
            }
            let pending = stack.len().saturating_add(left_args.len());
            if pending > resources.remaining_operations() {
                return Err(RewriteError::RelationLimitExceeded {
                    resource: "operations",
                    limit: resources.max_operations(),
                });
            }
            stack.extend(left_args.iter().zip(right_args.iter()));
        }
    }
    Ok(false)
}
