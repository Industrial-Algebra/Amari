//! Bounded inverse rewriting for term rewriting systems.
//!
//! Inverse rewriting is predecessor generation, not a true functional inverse.
//! `symbolic_predecessors` explores a rule `lhs -> rhs` backward by freshening
//! its variables, unifying `rhs` with a target subterm, and instantiating
//! `lhs`. A rule/position pair emits at most one result; non-unifying pairs
//! emit none. The legacy matcher-based `predecessors` API is distinct.
//!
//! # Relational, not functional
//!
//! Two rules with the same right-hand side can give one target multiple
//! distinct predecessors. There is no "the" inverse image:
//!
//! ```
//! # use amari_rewrite::inverse::symbolic_predecessors;
//! # use amari_rewrite::relation::RelationLimits;
//! # use amari_rewrite::trs::{Rule, Term, TermSystem};
//! # use amari_rewrite::RewriteResult;
//! # fn main() -> RewriteResult<()> {
//! let system = TermSystem::new(vec![
//!     Rule::new(Term::constant("a"), Term::constant("b"))?,
//!     Rule::new(Term::constant("c"), Term::constant("b"))?,
//! ]);
//! let predecessors = symbolic_predecessors(
//!     &system,
//!     &Term::constant("b"),
//!     &RelationLimits::default(),
//!     0,
//! )?;
//! let terms: Vec<Term> = predecessors.iter().map(|p| p.term.clone()).collect();
//! assert_eq!(terms, [Term::constant("a"), Term::constant("c")]);
//! # Ok(())
//! # }
//! ```
//!
//! # Existential holes
//!
//! A left-hand-side variable that the right-hand side erases becomes a
//! scoped existential hole, not a guessed ground term. Backward application
//! yields ONE symbolic predecessor; every grounding of the hole is a distinct
//! concrete predecessor:
//!
//! ```
//! # use amari_rewrite::inverse::symbolic_predecessors;
//! # use amari_rewrite::relation::RelationLimits;
//! # use amari_rewrite::trs::{Rule, Term, TermSystem};
//! # use amari_rewrite::RewriteResult;
//! # fn main() -> RewriteResult<()> {
//! let system = TermSystem::new(vec![Rule::new(
//!     Term::sym("f", [Term::var("X"), Term::var("Y")]),
//!     Term::sym("g", [Term::var("X")]),
//! )?]);
//! let holes = symbolic_predecessors(
//!     &system,
//!     &Term::sym("g", [Term::constant("a")]),
//!     &RelationLimits::default(),
//!     0,
//! )?;
//! assert_eq!(holes.len(), 1);
//! assert_eq!(holes[0].existentials.len(), 1);
//! # Ok(())
//! # }
//! ```

use alloc::collections::{BTreeSet, VecDeque};
use alloc::string::ToString;
use alloc::vec::Vec;

mod backward;
mod bidirectional;
mod bounded;
mod config;
pub(crate) mod guidance;
// The hybrid combination of the symbolic, neural, geometric, and recall lanes
// needs at least one of those lanes compiled; a default build exposes no hybrid
// surface at all (0.25, Task 48).
#[cfg(any(feature = "neural", feature = "holographic-guidance"))]
pub mod hybrid;
mod outcome;
mod replay;
mod state;

pub use backward::{BackwardExplorer, SearchMode};
pub use bidirectional::{
    BidirectionalDerivation, BidirectionalExplorer, BidirectionalFrontier,
    BidirectionalSearchOutcome, ForwardStep,
};
pub use config::InverseSearchConfig;
pub use guidance::{
    guidance_hash, score_candidate, scorer_hash, scorer_hash_with, validate_ranking,
    GuidanceCandidate, GuidanceFailure, GuidanceFailureKind, GuidanceMode, GuidanceRequest,
    GuidanceStrategy, GuidedSearchOutcome, SymbolicScore,
};
pub use outcome::{
    ApproximateSearchEvidence, BackwardDerivation, BackwardFrontier, BackwardSearchOutcome,
    CertifiedExhaustion, ExhaustionAuthority, UnsupportedRelation,
};
pub use replay::{
    config_hash, query_hash, system_hash, ReplayCertificate, ReplayDerivation, ReplayQuery,
    ResourceObservation,
};
// The bounded borrowed-shape walk is shared by the trace-recall admission
// boundary and by unification's borrowed admission preflight (F24, PR #384
// round 5), so it is always available crate-internally.
pub(crate) use bounded::{
    apply_checked, apply_matcher_with_measure, measure_borrowed, measure_matcher_detailed,
    shape_after_replacement, TermShape,
};
#[cfg(feature = "holographic-guidance")]
pub(crate) use replay::{preflight_and_admit, CertificateRejection};
pub use state::{SearchResources, SymbolicState};

use crate::analysis::unify;
use crate::error::RewriteResult;
use crate::relation::{
    BackwardClause, ConstraintSet, LogicVar, LogicVarNamespace, RelationLimits, RelationResources,
    RuleId, Sha256Digest,
};
use crate::rewritable::Path;
use crate::trs::{match_pattern, Substitution, Term, TermSystem};

/// Convenience helper returning all bounded predecessors as a vector.
pub fn predecessors(system: &TermSystem, target: Term, max_depth: usize) -> alloc::vec::Vec<Term> {
    BackwardSearch::new(system, target)
        .max_depth(max_depth)
        .collect()
}

/// Bounded breadth-first backward search over a `TermSystem`.
pub struct BackwardSearch<'a> {
    system: &'a TermSystem,
    queue: VecDeque<(Term, usize)>,
    visited: BTreeSet<Term>,
    max_depth: usize,
    max_nodes: usize,
    emitted: usize,
}

impl<'a> BackwardSearch<'a> {
    /// Create a search rooted at `target`.
    pub fn new(system: &'a TermSystem, target: Term) -> Self {
        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        visited.insert(target.clone());
        queue.push_back((target, 0));

        Self {
            system,
            queue,
            visited,
            max_depth: 1,
            max_nodes: 1024,
            emitted: 0,
        }
    }

    /// Set the maximum backward depth.
    pub fn max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Set the maximum number of emitted predecessor nodes.
    pub fn max_nodes(mut self, max_nodes: usize) -> Self {
        self.max_nodes = max_nodes;
        self
    }

    fn one_step_predecessors(&self, term: &Term) -> alloc::vec::Vec<Term> {
        let mut out = alloc::vec::Vec::new();
        for path in term.positions() {
            let Some(subterm) = term.subterm(&path) else {
                continue;
            };

            for rule in self.system.rules() {
                if let Some(subst) = match_pattern(rule.rhs(), subterm) {
                    let predecessor_subterm = subst.apply_matcher(rule.lhs());
                    if let Ok(predecessor) = term.replace_at(&path, predecessor_subterm) {
                        if predecessor != *term {
                            out.push(predecessor);
                        }
                    }
                }
            }
        }
        out
    }
}

impl Iterator for BackwardSearch<'_> {
    type Item = Term;

    fn next(&mut self) -> Option<Self::Item> {
        if self.emitted >= self.max_nodes {
            return None;
        }

        while let Some((term, depth)) = self.queue.pop_front() {
            if depth >= self.max_depth {
                continue;
            }

            for predecessor in self.one_step_predecessors(&term) {
                if self.visited.insert(predecessor.clone()) {
                    self.queue.push_back((predecessor.clone(), depth + 1));
                    self.emitted += 1;
                    return Some(predecessor);
                }
            }
        }

        None
    }
}

/// Provenance of one symbolic backward step: stable rule identity,
/// target position, freshening scope, and authority hashes. Contains
/// no source text, filesystem paths, or backend diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct BackwardProvenance {
    /// The checked rule's stable identity.
    pub rule_id: RuleId,
    /// Position of the replaced subterm in the target.
    pub position: Path,
    /// Freshening namespace scope of the query.
    pub scope: u32,
    /// Canonical digest of the target term.
    pub target_hash: Sha256Digest,
    /// Canonical digest of the predecessor term.
    pub predecessor_hash: Sha256Digest,
}

/// One symbolic backward transition: a predecessor term together with
/// its existentials, constraints, unifying substitution, provenance,
/// and the resources consumed while deriving it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct SymbolicPredecessor {
    /// The predecessor term (with freshened logic variables).
    pub term: Term,
    /// Existential logic variables (LHS variables erased forward).
    pub existentials: Vec<LogicVar>,
    /// Constraints on this predecessor (empty until grounding and
    /// bidirectional analysis introduce them).
    pub constraints: ConstraintSet,
    /// The unifying substitution over freshened variables.
    pub substitution: Substitution,
    /// Step provenance.
    pub provenance: BackwardProvenance,
    /// Resource usage snapshot at the point this predecessor was
    /// derived.
    pub resources: RelationResources,
}

/// Symbolic one-step predecessors of `target` under `system`.
///
/// Enumerates target positions in preorder (position-major) and rules
/// in system order; each attempt freshens its clause from one
/// query-scoped namespace, so results are deterministic per
/// `(system, target, scope)`. Self-loop predecessors (equal to the
/// target) are excluded. Unification clashes skip the attempt;
/// resource breaches are typed errors.
pub fn symbolic_predecessors(
    system: &TermSystem,
    target: &Term,
    limits: &RelationLimits,
    scope: u32,
) -> RewriteResult<alloc::vec::Vec<SymbolicPredecessor>> {
    let mut resources = RelationResources::new(limits);
    resources.record_term(term_nodes(target), term_depth(target))?;
    // Reserve the target's variable names so freshened clause
    // variables can never collide with query variables.
    let mut namespace =
        LogicVarNamespace::with_reserved(scope, target.variables().iter().map(ToString::to_string));
    let target_hash = Sha256Digest::canonical_term("amari.relation.term/v1", target);
    let mut out = alloc::vec::Vec::new();
    for path in target.positions() {
        let Some(subterm) = target.subterm(&path) else {
            continue;
        };
        for rule in system.rules() {
            let clause = BackwardClause::compile(rule)?;
            let fresh = clause.freshen(&mut namespace)?;
            let substitution = match unify(&fresh.rhs, subterm, &mut resources) {
                Ok(substitution) => substitution,
                Err(crate::error::RewriteError::UnificationFailure { .. }) => continue,
                Err(error) => return Err(error),
            };
            let predecessor_subterm = substitution.apply(&fresh.lhs);
            let predecessor = target.replace_at(&path, predecessor_subterm)?;
            if predecessor == *target {
                continue;
            }
            let predecessor_hash =
                Sha256Digest::canonical_term("amari.relation.term/v1", &predecessor);
            out.push(SymbolicPredecessor {
                term: predecessor,
                existentials: fresh.erased.clone(),
                constraints: ConstraintSet::new(),
                substitution,
                provenance: BackwardProvenance {
                    rule_id: clause.rule_id(),
                    position: path.clone(),
                    scope,
                    target_hash,
                    predecessor_hash,
                },
                resources: resources.clone(),
            });
        }
    }
    Ok(out)
}

fn term_nodes(term: &Term) -> usize {
    match term {
        Term::Var(_) => 1,
        Term::Sym(_, args) => 1 + args.iter().map(term_nodes).sum::<usize>(),
    }
}

fn term_depth(term: &Term) -> usize {
    match term {
        Term::Var(_) => 1,
        Term::Sym(_, args) => 1 + args.iter().map(term_depth).max().unwrap_or(0),
    }
}
