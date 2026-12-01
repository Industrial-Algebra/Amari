// SPDX-License-Identifier: MIT OR Apache-2.0

//! Deterministic first-order unification with occurs check.
//!
//! The worklist algorithm resolves both sides through the
//! accumulating substitution before every step, so bindings stay
//! idempotent by construction. Canonical binding order comes from the
//! substitution's `BTreeMap`; operation and term limits are enforced
//! through [`RelationResources`].
//!
//! ## Metered, borrowed traversal (F16, PR #384 round 4)
//!
//! Resolution and the occurs check never materialize an expansion. Both walk
//! the binding graph by reference, charge one operation per inspected node
//! against the caller's budget, and keep a per-walk visited set of variables, so
//! each reachable binding is inspected at most once. That is what bounds the
//! doubling chain `X20 |-> a`, `X19 |-> pair(X20,X20)`, ... : the old resolve
//! cloned a term fragment at every level of the unfold (millions of allocations
//! for a 21-link chain) and the old occurs check was recursive and unmetered,
//! unfolding 2,097,151 nodes for a single answer. A budget that cannot pay for
//! the walk is a typed [`RewriteError::RelationLimitExceeded`].
//!
//! ## Borrowed admission before any clone (F24, PR #384 round 5)
//!
//! [`unify_with`] is a public entry point over caller-supplied, unbounded terms
//! and a caller-supplied substitution, so nothing proportional to that input may
//! be cloned before it is admitted:
//!
//! 1. both borrowed input shapes are measured by the iterative, metered
//!    [`crate::inverse::measure_borrowed`] walk, which abandons the walk at the
//!    node or depth ceiling instead of allocating first;
//! 2. every pre-existing substitution range is measured the same way under the
//!    SAME [`RelationResources`] meter, so the aggregate admission is bounded
//!    rather than one fresh walk per binding;
//! 3. the pre-existing binding graph is admitted only if it is acyclic (see
//!    below);
//! 4. only then is an owned worklist built. Every child equation is charged one
//!    operation BEFORE its terms are cloned and enqueued, so a budget that
//!    cannot pay for its own pending work rejects the unification instead of
//!    growing a worklist without bound.
//!
//! `Term::clone` is recursive, so a depth-unbounded caller term used to overflow
//! the call stack here even with `max_operations = 1`. Admission is metered and
//! iterative, so the typed limit is observed before the clone.
//!
//! ## Reflective equations and duplicate pairs (F25, PR #384 round 5)
//!
//! Two equations are skipped before they cost anything beyond their own pop:
//!
//! - a **reflexive** equation `X = X` (the same variable on both sides) is
//!   decided before resolution, so a reflexive goal over a doubling substitution
//!   costs one operation instead of attempting `2^21 - 1` duplicate child pairs;
//! - an equation pair whose resolution is **stable** — the pair was already
//!   decided and the substitution has not changed since — is skipped before it
//!   is resolved again. The cache is invalidated on EVERY binding mutation, so
//!   no decision is ever reused across a mutation. The key is the equation pair
//!   the worklist already owns (moved into the cache, not cloned); a key derived
//!   from the resolved pair could only be built after paying the resolution walk
//!   the cache exists to avoid.
//!
//! ## Supported cyclic inputs (F23, PR #384 round 5)
//!
//! A successful [`unify`] / [`unify_with`] satisfies
//! `substitution.apply(left) == substitution.apply(right)` — the returned
//! substitution is an actual unifier, not merely a set of bindings that
//! resolves. A caller-supplied substitution may therefore only be **acyclic in
//! the binding graph**, with one exception:
//!
//! - an **identity** binding `X |-> X` is supported. [`Substitution::apply`]
//!   leaves `X` in place at its own fixed point, so `X` and `X` denote the same
//!   term and the identity is sound;
//! - any **non-identity cycle** reachable through the pre-existing bindings
//!   (for example `Y |-> g(Y)`, or `X |-> g(Y)` with `Y |-> X`) is NOT
//!   supported: [`Substitution::apply`] would report two distinct fixed points
//!   for the same instance, so no substitution could satisfy the postcondition
//!   above. Such input is rejected with a typed
//!   [`RewriteError::InvalidSubstitution`] BEFORE any binding is made.
//!
//! The rejection is a property of the caller's substitution, not of the
//! equation: an acyclic substitution always either unifies or fails with a typed
//! [`RewriteError::UnificationFailure`] (head/arity clash or occurs-check
//! violation), and the ordinary occurs-check semantics for NEW bindings are
//! unchanged.

use alloc::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::error::{RewriteError, RewriteResult};
use crate::inverse::measure_borrowed;
use crate::relation::digest::{
    literal_name_eq_metered, measure_literal_emission, structural_eq_metered,
};
use crate::relation::{RelationResources, Sha256Digest};
use crate::trs::{Substitution, Term, Variable};

fn parent_name_matches_metered(
    parent: &Variable,
    variable: &Variable,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    literal_name_eq_metered(parent.as_str(), variable.as_str(), resources)
}

fn contains_variable<'a>(
    set: &BTreeSet<&'a Variable>,
    variable: &'a Variable,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let comparisons = set.len().max(1);
    resources.record_operations(variable.as_str().len().max(1).saturating_mul(comparisons))?;
    Ok(set.contains(variable))
}

fn insert_variable<'a>(
    set: &mut BTreeSet<&'a Variable>,
    variable: &'a Variable,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let comparisons = set.len().max(1);
    resources.record_operations(variable.as_str().len().max(1).saturating_mul(comparisons))?;
    Ok(set.insert(variable))
}

fn remove_variable<'a>(
    set: &mut BTreeSet<&'a Variable>,
    variable: &'a Variable,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let comparisons = set.len().max(1);
    resources.record_operations(variable.as_str().len().max(1).saturating_mul(comparisons))?;
    Ok(set.remove(variable))
}

/// Most-general unifier of two terms under a fresh substitution.
pub fn unify(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Substitution> {
    let mut substitution = Substitution::new();
    unify_with(&mut substitution, left, right, resources)?;
    Ok(substitution)
}

/// Extend an existing substitution so `left` and `right` become equal.
///
/// On success the returned (extended) substitution is a genuine unifier:
/// `substitution.apply(left) == substitution.apply(right)`.
///
/// A pre-existing non-identity cycle in the binding graph cannot satisfy that
/// postcondition and is rejected with
/// [`RewriteError::InvalidSubstitution`]; an identity binding `X |-> X` is a
/// supported fixed point. See the module documentation.
///
/// On error the substitution may be partially extended; callers treat
/// failure as terminal for the current goal.
pub fn unify_with(
    substitution: &mut Substitution,
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    // F24: admit every borrowed input BEFORE it is cloned. Nothing in this
    // function clones a caller term or range until this returns Ok.
    admit_borrowed_inputs(substitution, left, right, resources)?;
    unify_with_admitted(substitution, left, right, resources)
}

/// Unify two certificate terms whose borrowed admission was already performed
/// by the shared certificate preflight. The fresh substitution has no ranges
/// to admit; the worklist, resolution, and occurs work remains fully metered.
pub(crate) fn unify_admitted(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Substitution> {
    let mut substitution = Substitution::new();
    unify_with_admitted(&mut substitution, left, right, resources)?;
    Ok(substitution)
}

/// Worklist continuation shared by public and pre-admitted unification.
fn unify_with_admitted(
    substitution: &mut Substitution,
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    let mut worklist: Vec<(Term, Term)> = Vec::new();
    push_pair(&mut worklist, left, right, resources)?;
    let mut seen = SeenEquations::new();
    while let Some(pair) = worklist.pop() {
        resources.record_operations(1)?;
        // F25: reflexive fast path, decided BEFORE resolution. A doubling
        // substitution makes the resolved pair `pair(X{k+1},X{k+1})` twice, so
        // resolving first used to enqueue both children and attempt
        // `2^21 - 1` duplicate pairs for `X0 = X0`.
        if same_variable(&pair.0, &pair.1, resources)? {
            continue;
        }
        // F25: an equation pair whose resolution is still stable — the
        // substitution has not changed since it was processed — is not
        // processed again. Every decision below is a pure function of the pair
        // and the substitution, so a remembered pair would only repeat the
        // resolution walk and re-push children that were already pushed.
        if seen.contains(&pair, resources)? {
            continue;
        }
        match resolve_pair(substitution, &pair.0, &pair.1, resources)? {
            Decision::Equal => {
                // Nothing to bind and nothing to decompose: remember the pair.
                seen.remember(pair, resources)?;
            }
            Decision::Bind(variable, range) => {
                bind(substitution, variable, range, resources)?;
                // The binding changed the substitution, so no remembered pair
                // may survive: every one of them is now stale.
                seen.invalidate();
            }
            Decision::Children(left_args, right_args) => {
                // The children are borrowed from the RESOLVED pair. Each is
                // cloned exactly once by `push_pair`, after that pair's
                // enqueue charge succeeds — no batch clone precedes the
                // budget check (F31, PR #384 round 6).
                for (left_arg, right_arg) in left_args.iter().zip(right_args.iter()) {
                    push_pair(&mut worklist, left_arg, right_arg, resources)?;
                }
                // Decomposed: the pair itself is decided, so remember it. A
                // child binding clears the cache, so this is never reused
                // across a mutation.
                seen.remember(pair, resources)?;
            }
        }
    }
    Ok(())
}

/// The decision `resolve_pair` makes about one popped equation.
enum Decision<'a> {
    /// Both sides resolved to the same term: nothing to do.
    Equal,
    /// Bind `variable` to `range`.
    Bind(Variable, Term),
    /// Both sides resolved to symbols with the same head and arity: decompose
    /// these borrowed argument slices, cloning each child only at enqueue.
    Children(&'a [Term], &'a [Term]),
}

fn same_variable(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    match (left, right) {
        (Term::Var(left), Term::Var(right)) => {
            literal_name_eq_metered(left.as_str(), right.as_str(), resources)
        }
        _ => Ok(false),
    }
}

fn failure(reason: &str) -> RewriteError {
    RewriteError::UnificationFailure {
        reason: String::from(reason),
    }
}

fn cyclic(_variable: &Variable) -> RewriteError {
    RewriteError::InvalidSubstitution {
        message: String::from(
            "pre-existing non-identity binding cycle is not admitted under fixed-point application",
        ),
    }
}

/// A worklist of pending equations, charged before it grows.
///
/// One operation is charged per pending pair before the pair is cloned and
/// pushed: every pair will cost at least one pop, so the pending work is paid
/// for up front (F24, PR #384 round 5). That is what keeps an over-budget
/// unification from cloning and enqueueing children without bound.
fn push_pair<'a>(
    worklist: &mut Vec<(Term, Term)>,
    left: &'a Term,
    right: &'a Term,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    resources.record_operations(1)?;
    let clone_bytes = measure_literal_emission(left, resources)?
        .saturating_add(measure_literal_emission(right, resources)?);
    resources.record_operations(clone_bytes)?;
    worklist.push((left.clone(), right.clone()));
    // Admitted: `left`/`right` are the input roots or children of an admitted
    // term, so their shape is inside the relation ceilings and the clone is
    // bounded.
    Ok(())
}

/// The cache of equation pairs whose resolution is still stable.
///
/// A remembered pair is only ever reused while the substitution is unchanged:
/// [`Self::invalidate`] runs on EVERY binding mutation, and the remembered
/// decision is a pure function of the pair and the substitution. The key is the
/// popped pair itself, i.e. the identity of the stable resolution: a key derived
/// from the *resolved* pair could only be computed after paying the resolution
/// walk the cache exists to avoid. The key is the worklist's own pair, moved in
/// rather than cloned, so remembering costs no allocation beyond the pair the
/// worklist already owned; identical pairs collapse (one key), which is what
/// keeps the memory bounded by the distinct equations actually seen.
struct SeenEquations {
    seen: BTreeMap<Sha256Digest, Vec<(Term, Term)>>,
}

fn equation_fingerprint(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Sha256Digest> {
    let left_hash = crate::relation::digest::literal_term_metered(left, resources)?;
    let right_hash = crate::relation::digest::literal_term_metered(right, resources)?;
    let mut payload = Vec::new();
    payload.extend_from_slice(left_hash.as_bytes());
    payload.extend_from_slice(right_hash.as_bytes());
    resources.record_operations(
        "amari.relation.equation/v1"
            .len()
            .saturating_add(4)
            .saturating_add(payload.len()),
    )?;
    Ok(Sha256Digest::framed("amari.relation.equation/v1", &payload))
}

impl SeenEquations {
    fn new() -> Self {
        Self {
            seen: BTreeMap::new(),
        }
    }

    /// Was this pair already processed under the current substitution?
    fn contains(
        &self,
        pair: &(Term, Term),
        resources: &mut RelationResources,
    ) -> RewriteResult<bool> {
        let fingerprint = equation_fingerprint(&pair.0, &pair.1, resources)?;
        resources.record_operations(1)?;
        let comparisons = self.seen.len().max(1);
        resources.record_operations(comparisons)?;
        let Some(bucket) = self.seen.get(&fingerprint) else {
            return Ok(false);
        };
        for (known_left, known_right) in bucket {
            resources.record_operations(1)?;
            if structural_eq_metered(known_left, &pair.0, resources)?
                && structural_eq_metered(known_right, &pair.1, resources)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Remember a decided pair. Returns `true` when it was new.
    fn remember(
        &mut self,
        pair: (Term, Term),
        resources: &mut RelationResources,
    ) -> RewriteResult<bool> {
        let fingerprint = equation_fingerprint(&pair.0, &pair.1, resources)?;
        resources.record_operations(1)?;
        let comparisons = self.seen.len().max(1);
        resources.record_operations(comparisons)?;
        let bucket = self.seen.entry(fingerprint).or_default();
        let duplicate = {
            let mut duplicate = false;
            for (known_left, known_right) in bucket.iter() {
                resources.record_operations(1)?;
                if structural_eq_metered(known_left, &pair.0, resources)?
                    && structural_eq_metered(known_right, &pair.1, resources)?
                {
                    duplicate = true;
                    break;
                }
            }
            duplicate
        };
        if duplicate {
            return Ok(false);
        }
        bucket.push(pair);
        Ok(true)
    }

    /// Forget every remembered pair. Called on EVERY binding mutation, so a
    /// remembered pair is only ever reused while the substitution is unchanged.
    fn invalidate(&mut self) {
        self.seen.clear();
    }
}

/// Measure both borrowed inputs and every pre-existing range, then admit the
/// binding graph (F24/F23, PR #384 round 5).
///
/// All walks are iterative and charged to the caller's meter; none clones. The
/// order is: input shapes, then ranges, then the cycle walk.
fn admit_borrowed_inputs(
    substitution: &Substitution,
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    for term in [left, right] {
        let shape = measure_borrowed(term, resources)?;
        resources.record_term(shape.nodes, shape.depth)?;
    }
    for (_, range) in substitution.iter() {
        let shape = measure_borrowed(range, resources)?;
        resources.record_term(shape.nodes, shape.depth)?;
    }
    admit_acyclic(substitution, resources)
}

/// Admit the pre-existing binding graph only if it is acyclic, with the single
/// exception of a direct identity binding `X |-> X`.
///
/// Explicit stack, one operation per inspected binding: no recursion, so a
/// caller-supplied chain cannot exhaust the call stack. A back edge to a
/// variable still on the walk is a cycle; it is supported only when the edge is
/// `X |-> X` itself, because that is the one cycle whose fixed-point
/// application keeps both sides equal.
fn admit_acyclic(
    substitution: &Substitution,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    enum Frame<'a> {
        Enter(&'a Variable, Option<&'a Variable>),
        Leave(&'a Variable),
    }
    let mut active: BTreeSet<&Variable> = BTreeSet::new();
    let mut done: BTreeSet<&Variable> = BTreeSet::new();
    for (start, _) in substitution.iter() {
        if contains_variable(&done, start, resources)? {
            continue;
        }
        let mut stack: Vec<Frame<'_>> = vec![Frame::Enter(start, None)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Leave(variable) => {
                    let _ = remove_variable(&mut active, variable, resources)?;
                    let _ = insert_variable(&mut done, variable, resources)?;
                }
                Frame::Enter(variable, parent) => {
                    resources.record_operations(1)?;
                    if contains_variable(&done, variable, resources)? {
                        continue;
                    }
                    if contains_variable(&active, variable, resources)? {
                        // A cycle: the only supported one is the identity self
                        // binding `X |-> X`, and it is a self edge by
                        // construction (its only range occurrence is `X`).
                        if let Some(parent) = parent {
                            if parent_name_matches_metered(parent, variable, resources)?
                                && is_identity_binding(substitution, variable, resources)?
                            {
                                continue;
                            }
                        }
                        return Err(cyclic(variable));
                    }
                    let _ = insert_variable(&mut active, variable, resources)?;
                    stack.push(Frame::Leave(variable));
                    let Some(range) = substitution.get_var_metered(variable, resources)? else {
                        continue;
                    };
                    let mut pending: Vec<&Term> = vec![range];
                    while let Some(node) = pending.pop() {
                        match node {
                            Term::Var(next) => stack.push(Frame::Enter(next, Some(variable))),
                            Term::Sym(_, args) => pending.extend(args.iter()),
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Resolve both sides of one equation and decide what to do with it.
///
/// Resolution is a borrowed root chase: it returns a reference into the
/// equation or into the substitution and allocates nothing. Clones happen only
/// for the decision's own ownership requirement, and only after admission.
fn resolve_pair<'a>(
    substitution: &'a Substitution,
    lhs: &'a Term,
    rhs: &'a Term,
    resources: &mut RelationResources,
) -> RewriteResult<Decision<'a>> {
    let left = resolve(substitution, lhs, resources)?;
    let right = resolve(substitution, rhs, resources)?;
    if let (Term::Var(left), Term::Var(right)) = (&left, &right) {
        if literal_name_eq_metered(left.as_str(), right.as_str(), resources)? {
            return Ok(Decision::Equal);
        }
    }
    Ok(match (left, right) {
        (Term::Var(variable), term) => {
            let clone_bytes = variable
                .as_str()
                .len()
                .saturating_add(measure_literal_emission(term, resources)?);
            resources.record_operations(clone_bytes)?;
            Decision::Bind(variable.clone(), term.clone())
        }
        (term, Term::Var(variable)) => {
            let clone_bytes = variable
                .as_str()
                .len()
                .saturating_add(measure_literal_emission(term, resources)?);
            resources.record_operations(clone_bytes)?;
            Decision::Bind(variable.clone(), term.clone())
        }
        (Term::Sym(left_head, left_args), Term::Sym(right_head, right_args)) => {
            if !literal_name_eq_metered(left_head.as_str(), right_head.as_str(), resources)? {
                return Err(failure("head symbol clash"));
            }
            if left_args.len() != right_args.len() {
                return Err(failure("arity mismatch"));
            }
            Decision::Children(left_args, right_args)
        }
    })
}

/// Resolve a term's ROOT through the substitution, iteratively.
///
/// The returned reference is either a subterm of `term` or a borrowed binding
/// range; nothing is cloned and no expansion is materialized. Only the root is
/// resolved (as before): the arguments of a resolved symbol are inspected by
/// [`occurs`] and by the caller's worklist, which is what keeps binding ranges
/// verbatim.
///
/// A variable that re-enters its own resolution is a fixed point. Only the
/// identity binding `X |-> X` is admitted here ([`admit_acyclic`] rejects every
/// other cycle before this walk runs), so the re-entry is returned in place;
/// each binding on the chain is charged one operation.
fn resolve<'a>(
    substitution: &'a Substitution,
    term: &'a Term,
    resources: &mut RelationResources,
) -> RewriteResult<&'a Term> {
    let mut visited: BTreeSet<&Variable> = BTreeSet::new();
    let mut current = term;
    loop {
        resources.record_operations(1)?;
        let Term::Var(variable) = current else {
            return Ok(current);
        };
        if contains_variable(&visited, variable, resources)? {
            // Fixed point: only the identity binding is admitted (defence in
            // depth — `admit_acyclic` already rejected every other cycle).
            if !is_identity_binding(substitution, variable, resources)? {
                return Err(cyclic(variable));
            }
            return Ok(current);
        }
        match substitution.get_var_metered(variable, resources)? {
            Some(bound) => {
                let _ = insert_variable(&mut visited, variable, resources)?;
                current = bound;
            }
            None => return Ok(current),
        }
    }
}

fn bind(
    substitution: &mut Substitution,
    variable: Variable,
    term: Term,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    resources.record_term(term_nodes(&term), term_depth(&term))?;
    if occurs(substitution, &variable, &term, resources)? {
        return Err(failure("occurs check violation"));
    }
    // The owned key is moved into the map only after search admission.
    substitution.insert_metered(variable, term, resources)?;
    Ok(())
}

/// Is `variable` bound to itself (`X |-> X`)?
///
/// The one supported cycle: application leaves the variable in place at its own
/// fixed point, so both occurrences denote the same term (F23).
fn is_identity_binding(
    substitution: &Substitution,
    variable: &Variable,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    match substitution.get_var_metered(variable, resources)? {
        Some(Term::Var(bound)) => {
            literal_name_eq_metered(bound.as_str(), variable.as_str(), resources)
        }
        _ => Ok(false),
    }
}

/// Does `variable` occur in the resolution of `term`?
///
/// An iterative, borrowed walk over the binding graph: every node is charged one
/// operation, every binding reached is visited at most once, and a variable that
/// re-enters its own resolution is the fixed point (left in place, exactly as
/// [`Substitution::apply`] leaves it), so the answer is the same as the old
/// recursive formulation while the walk is linear in the reachable bindings plus
/// the syntactic nodes they mention.
fn occurs(
    substitution: &Substitution,
    variable: &Variable,
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let mut visited: BTreeSet<&Variable> = BTreeSet::new();
    let mut stack: Vec<&Term> = vec![term];
    while let Some(node) = stack.pop() {
        resources.record_operations(1)?;
        match node {
            Term::Var(other) => {
                if literal_name_eq_metered(other.as_str(), variable.as_str(), resources)? {
                    return Ok(true);
                }
                if contains_variable(&visited, other, resources)? {
                    continue;
                }
                if let Some(bound) = substitution.get_var_metered(other, resources)? {
                    let _ = insert_variable(&mut visited, other, resources)?;
                    stack.push(bound);
                }
            }
            Term::Sym(_, args) => {
                for arg in args.iter().rev() {
                    stack.push(arg);
                }
            }
        }
    }
    Ok(false)
}

/// Count term nodes (variables and symbols).
///
/// Iterative (explicit stack), like the resolve/occurs walks: a caller-supplied
/// term of unbounded depth must be measurable without consuming call-stack
/// proportional to it (F16, PR #384 round 4).
pub(crate) fn term_nodes(term: &Term) -> usize {
    let mut nodes = 0usize;
    let mut stack: Vec<&Term> = vec![term];
    while let Some(node) = stack.pop() {
        nodes = nodes.saturating_add(1);
        if let Term::Sym(_, args) = node {
            for arg in args {
                stack.push(arg);
            }
        }
    }
    nodes
}

/// Measure term depth (leaf = 1).
///
/// Iterative for the same reason as [`term_nodes`].
pub(crate) fn term_depth(term: &Term) -> usize {
    let mut depth = 1usize;
    let mut stack: Vec<(&Term, usize)> = vec![(term, 1)];
    while let Some((node, node_depth)) = stack.pop() {
        depth = depth.max(node_depth);
        if let Term::Sym(_, args) = node {
            for arg in args {
                stack.push((arg, node_depth + 1));
            }
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relation::RelationLimits;

    fn resources() -> RelationResources {
        RelationResources::new(&RelationLimits::default())
    }

    fn leaf_pair(left: &str, right: &str) -> (Term, Term) {
        (Term::constant(left), Term::constant(right))
    }

    #[test]
    fn cycle_parent_comparison_is_byte_metered() {
        let x = format!("{}0", "x".repeat(65_536));
        let y = format!("{}1", "x".repeat(65_536));
        let parent = Variable::new(x);
        let variable = Variable::new(y);
        let limits = RelationLimits::new(4_096, 64, 4_096, 7).expect("seven operations");
        let mut resources = RelationResources::new(&limits);
        assert!(matches!(
            parent_name_matches_metered(&parent, &variable, &mut resources),
            Err(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            })
        ));
    }

    /// F25 (P2): a remembered equation is forgotten by EVERY binding mutation.
    #[test]
    fn a_binding_mutation_invalidates_every_remembered_equation() {
        let mut seen = SeenEquations::new();
        let mut resources = resources();
        let pair = leaf_pair("c", "c");
        assert!(
            !seen.contains(&pair, &mut resources).unwrap(),
            "first sighting is new"
        );
        assert!(
            seen.remember(pair.clone(), &mut resources).unwrap(),
            "the pair is remembered once"
        );
        assert!(
            seen.contains(&pair, &mut resources).unwrap(),
            "second sighting is a hit"
        );
        assert!(
            !seen.remember(pair.clone(), &mut resources).unwrap(),
            "a repeated sighting adds no key"
        );
        seen.invalidate();
        assert!(
            !seen.contains(&pair, &mut resources).unwrap(),
            "after a binding mutation the same pair must be re-evaluated"
        );
    }

    /// A pair with children is remembered too: its children would otherwise be
    /// re-pushed on every duplicate. The key is the pair the worklist owned, so
    /// remembering allocates nothing extra.
    #[test]
    fn a_decomposed_pair_is_remembered_until_a_mutation() {
        let mut seen = SeenEquations::new();
        let mut resources = resources();
        let pair = (
            Term::sym("f", vec![Term::var("X")]),
            Term::sym("f", vec![Term::var("X")]),
        );
        assert!(!seen.contains(&pair, &mut resources).unwrap());
        assert!(seen.remember(pair.clone(), &mut resources).unwrap());
        assert!(seen.contains(&pair, &mut resources).unwrap());
        seen.invalidate();
        assert!(!seen.contains(&pair, &mut resources).unwrap());
    }

    /// F23 (P1): the admission walk is iterative, so a deep binding chain is a
    /// typed rejection instead of a stack overflow.
    #[test]
    fn a_deep_binding_chain_is_rejected_by_the_meter_not_the_stack() {
        let mut substitution = Substitution::new();
        let depth = 40;
        for index in 0..depth {
            substitution.insert(format!("X{index}"), Term::var(format!("X{}", index + 1)));
        }
        substitution.insert(format!("X{depth}"), Term::constant("a"));
        // Admitted: acyclic, so the unification of the chain ends at `a`.
        let mut resources = RelationResources::new(&RelationLimits::default());
        unify_with(
            &mut substitution,
            &Term::var("X0"),
            &Term::var("Y"),
            &mut resources,
        )
        .expect("an acyclic chain is admitted");
        assert_eq!(substitution.get("Y"), Some(&Term::constant("a")));
        // The same chain under a tiny operation budget is a typed rejection of
        // the admission walk, not a stack overflow in a clone.
        let limits = RelationLimits::new(4_096, 64, 4_096, 16).expect("valid limits");
        let mut tiny = RelationResources::new(&limits);
        let error = unify_with(
            &mut substitution,
            &Term::var("X0"),
            &Term::var("Z"),
            &mut tiny,
        )
        .expect_err("the admission walk cannot be paid for");
        assert!(matches!(
            error,
            RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }
        ));
    }
}
