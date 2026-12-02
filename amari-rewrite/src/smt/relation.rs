// SPDX-License-Identifier: MIT OR Apache-2.0

//! Solver-backed relation and residual obligations (0.25, Task 51).
//!
//! Two obligations sit on top of the existing core authority. Neither one
//! redefines a core verdict.
//!
//! **Constraint obligation.** A [`ConstraintSet`] is normalized by core
//! exactly as before. `ConstraintOutcome::Unsatisfiable` and
//! `ConstraintOutcome::UnsupportedTheory` are reported as *core* verdicts
//! with no solver identity: no Z3 object exists, no term is hashed, and no
//! process-global state is consulted. Only a satisfiable normalization
//! produces a solver obligation,
//!
//! ```text
//! axioms(system)  AND  r1 AND .. AND rn     where each ri is  lhs_i != rhs_i
//! ```
//!
//! so `sat` means "some instantiation of the declared existential holes
//! realizes every residual" (a realizable instantiation exists), `unsat`
//! means the supplied equations refute the residuals (reported as
//! [`ConstraintEvidence::Refuted`], never as
//! `ConstraintOutcome::Unsatisfiable`), and `unknown` is never satisfiable
//! and never refuted.
//!
//! **Residual round-trip obligation.** A [`RewriteResidual`] is replayed
//! by core — the exact authority — and the reconstructed source is then
//! checked against the step target:
//!
//! ```text
//! axioms(system)  AND  source != target
//! ```
//!
//! `unsat` is [`RoundTripEvidence::Proved`]: the reconstructed source is
//! *theory-equal* to the target, i.e. the residual's claim is consistent
//! with the equations the system supplies. This is **not** a claim that
//! the rewrite relation is invertible, that a backward candidate is
//! complete, or that a symbolic predecessor is a concrete input. Core
//! replay remains the exact round-trip authority; the solver only decides
//! the equational closure. `unknown` is never a proof.
//!
//! # Fragment
//!
//! One uninterpreted sort, one uninterpreted function per ranked symbol,
//! a conjunction of syntactic disequalities over that sort, and the
//! supplied rules' own quantified equations. No arithmetic, arrays,
//! bitvectors, strings, sets, datatypes, nested quantifiers, or theory
//! interpretation of any symbol: a symbol spelled `+`, `=`, `ite`,
//! `zero`, or `true` is an uninterpreted ranked symbol and nothing more.
//!
//! # Determinism and sanitization
//!
//! Certificates bind the signature, rule-system, configuration, frozen
//! profile, and constrained-relation (or residual) identities. Evidence is
//! counts and static tags only: no model text, no solver diagnostic, and
//! no caller symbol text ever appears in a public value. Model-dependent
//! witness counts are excluded from certificate digests, exactly as in
//! Task 50, because they legitimately vary across valid runs.
//!
//! # Admission
//!
//! Caller data is validated before any allocation, hash,
//! canonicalization, or solver construction: the borrowed constraint set
//! is walked iteratively under [`RelationLimits`] and the query under
//! [`SmtConfig`], and both meters charge before the work they bound. Only
//! tighten-only ceilings are used; no new ceiling type is introduced.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use z3::ast::{Ast, Dynamic};
use z3::{FuncDecl, SatResult, Solver, Sort, Tactic};

use crate::error::RewriteError;
use crate::inverse::{apply_checked, TermShape};
use crate::relation::digest::{literal_strings_eq_metered, structural_eq_metered};
use crate::relation::{
    BackwardClause, ConstraintOutcome, ConstraintSet, LogicVar, RelationLimits, RelationResources,
    RuleId, Sha256Digest, TermConstraint,
};
use crate::reversible::{literal_term_metered, ReplayShapes, RewriteResidual};
use crate::trs::{Substitution, Term, TermSystem, Variable};

use super::certificate::{system_hash, RefutationSummary, SolverIdentity, UnknownReason};
use super::config::{count_u64, push_text, SmtConfig, SmtResources, SolverProfile};
use super::signature::Signature;
use super::solver::{
    classify_unknown_reason, enforce_process_global_boundary, summarize, Z3RewriteSolver,
    Z3_BOUNDARY,
};
use super::translate::{
    build_axiom, build_query, encode_query, encode_rule, free_variable_name, function_name,
    term_sort, EncodedQuery, EncodedRule, MAX_TERM_DEPTH,
};
use super::{BackendFailureKind, SmtError};

/// Frame label for the constrained-relation identity.
const RELATION_FRAME: &str = "amari.smt.relation/v1";
/// Frame label for the constraint certificate digest.
const CONSTRAINT_CERTIFICATE_FRAME: &str = "amari.smt.constraint-certificate/v1";
/// Frame label for the round-trip certificate digest.
const ROUND_TRIP_CERTIFICATE_FRAME: &str = "amari.smt.round-trip-certificate/v1";

/// Verdict tag for a core contradiction.
const VERDICT_CORE_UNSATISFIABLE: u8 = 0;
/// Verdict tag for a core unsupported theory.
const VERDICT_CORE_UNSUPPORTED_THEORY: u8 = 1;
/// Verdict tag for a solver-decided obligation.
const VERDICT_SOLVER: u8 = 2;

/// Evidence tag for a verdict with no solver evidence.
const EVIDENCE_NONE: u8 = 0;
/// Evidence tag for a realizing model.
const EVIDENCE_SATISFIABLE: u8 = 1;
/// Evidence tag for a refuted residual set.
const EVIDENCE_REFUTED: u8 = 2;
/// Evidence tag for an undecided obligation.
const EVIDENCE_UNKNOWN: u8 = 3;

/// Round-trip tag for a proved theory-consistency check.
const ROUND_TRIP_PROVED: u8 = 0;
/// Round-trip tag for a separating model.
const ROUND_TRIP_REFUTED: u8 = 1;
/// Round-trip tag for an undecided round trip.
const ROUND_TRIP_UNKNOWN: u8 = 2;

/// Reason tag for evidence with no reason.
const REASON_NONE: u8 = 0;
/// Reason tag for a timeout.
const REASON_TIMEOUT: u8 = 1;
/// Reason tag for incompleteness.
const REASON_INCOMPLETE: u8 = 2;

// ---- errors -------------------------------------------------------------

/// Typed failure of a solver-backed relation obligation.
///
/// Every variant is static-tag/count/ceiling data or a typed core error. No
/// caller symbol text, no path, no Z3 diagnostic string ever appears here.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelationError {
    /// An SMT admission, encoding, meter, or backend failure.
    #[error(transparent)]
    Smt(#[from] SmtError),
    /// A core relation error (`RelationLimitExceeded`, `InvalidLimit`,
    /// `ResidualMismatch`, …). Distinct from any `Unknown` outcome.
    #[error(transparent)]
    Core(#[from] RewriteError),
    /// A declared existential does not occur in the constraint set.
    #[error("smt existential at ordinal {ordinal} does not occur in the constraint set")]
    UndeclaredExistential {
        /// Declaration ordinal of the offending hole.
        ordinal: usize,
    },
    /// The same existential is declared twice.
    #[error("duplicate smt existential at ordinal {ordinal}")]
    DuplicateExistential {
        /// Ordinal of the later duplicate.
        ordinal: usize,
    },
    /// Exact canonicalization exceeds the bounded arrangement ceiling.
    #[error("relation canonicalization exceeds {limit} arrangements")]
    CanonicalizationLimit {
        /// Number of tied arrangements required for exact identity.
        arrangements: u64,
        /// Hard canonicalization ceiling.
        limit: u64,
    },
    /// A residual position is deeper than the frozen ceiling.
    #[error("residual position depth {value} exceeds the frozen ceiling {limit}")]
    PositionTooDeep {
        /// Rejected depth.
        value: usize,
        /// The frozen ceiling.
        limit: usize,
    },
    /// A residual binding vector is larger than the frozen ceiling.
    #[error("residual binding count {value} exceeds the frozen ceiling {limit}")]
    BindingTooMany {
        /// Rejected binding count.
        value: usize,
        /// The frozen ceiling.
        limit: usize,
    },
}

// ---- core-verdict classification (pure, total) --------------------------

/// What core normalization decided, or what it leaves for the solver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintClass {
    /// Core proved the set contradictory. No solver obligation exists.
    CoreUnsatisfiable,
    /// Core declared a theory this engine does not support. No obligation.
    CoreUnsupportedTheory,
    /// Core leaves `residual_count` canonical disequalities to decide.
    Obligation {
        /// Canonical residual disequalities handed to the solver.
        residual_count: usize,
    },
}

/// Pure, total classification of a core normalization outcome. Never runs a
/// solver, never allocates, never reinterprets a core verdict.
pub fn classify_constraint_outcome(outcome: &ConstraintOutcome) -> ConstraintClass {
    match outcome {
        ConstraintOutcome::Unsatisfiable => ConstraintClass::CoreUnsatisfiable,
        ConstraintOutcome::UnsupportedTheory => ConstraintClass::CoreUnsupportedTheory,
        ConstraintOutcome::Satisfiable { residuals, .. } => ConstraintClass::Obligation {
            residual_count: residuals.len(),
        },
    }
}

// ---- constraint verdict vocabulary --------------------------------------

/// Count-only summary of one admitted model: a realizable instantiation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SatisfiabilitySummary {
    free_variables: usize,
    distinct_classes: usize,
    existentials: usize,
}

impl SatisfiabilitySummary {
    /// Count the witness.
    pub(crate) fn new(free_variables: usize, distinct_classes: usize, existentials: usize) -> Self {
        Self {
            free_variables,
            distinct_classes,
            existentials,
        }
    }

    /// Free constants of the shared residual namespace (holes included).
    pub fn free_variables(&self) -> usize {
        self.free_variables
    }

    /// Distinct values the completing model assigned to the evaluated terms.
    pub fn distinct_classes(&self) -> usize {
        self.distinct_classes
    }

    /// Declared existential holes, in declaration order.
    pub fn existentials(&self) -> usize {
        self.existentials
    }
}

/// What the frozen profile established about the residual obligation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintEvidence {
    /// `axioms AND residuals` is satisfiable: a realizing assignment exists.
    Satisfiable(SatisfiabilitySummary),
    /// `axioms AND residuals` is unsatisfiable: the residuals are refuted by
    /// the supplied equations. Not `ConstraintOutcome::Unsatisfiable`.
    Refuted,
    /// The frozen profile could not decide; never satisfiable, never refuted.
    Unknown(UnknownReason),
}

/// The verdict of one constraint obligation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintVerdict {
    /// Core normalization proved the set contradictory. No solver ran.
    CoreUnsatisfiable,
    /// Core normalization declared an unsupported theory. No solver ran.
    CoreUnsupportedTheory,
    /// The frozen profile decided the residual obligation.
    Solver(ConstraintEvidence),
}

// ---- relation identity -------------------------------------------------

/// Alpha-canonical identity of the constrained relation an obligation
/// decides: the normalized residual disequality set plus the declared
/// existential holes.
///
/// **Unbounded pure helper:** it clones and hashes the supplied residuals.
/// Raw caller constraint sets are not admitted here; the bounded authority
/// is [`Z3RelationValidator::check_constraints`], which meters the set
/// before this digest is computed.
///
/// Variable order is derived from full incidence (constraint shape and
/// occurrence path), with declared holes fixed by ordinal. Exact permutations
/// are searched only for structurally tied variables and tied constraint runs.
/// More than 720 arrangements is a typed rejection, never a fallback hash.
pub fn relation_hash(
    residuals: &[TermConstraint],
    existentials: &[LogicVar],
) -> Result<Sha256Digest, RelationError> {
    let mut resources = RelationResources::unbounded();
    let index = admit_existentials(existentials, &mut resources)?;
    let normalized_nodes = residuals.iter().map(constraint_node_count).sum();
    let residuals = canonical_residual_refs(residuals, false, &mut resources)?;
    relation_hash_with_index(
        &residuals,
        existentials,
        &index,
        normalized_nodes,
        false,
        &mut resources,
    )
}

struct ExistentialIndex {
    variables: Vec<String>,
    indices: BTreeMap<String, usize>,
}

/// Validate declarations once with a metered map, then share the index with
/// lowering and relation hashing. No prefix scans or repeated hole indexing.
fn admit_existentials(
    existentials: &[LogicVar],
    resources: &mut RelationResources,
) -> Result<ExistentialIndex, RelationError> {
    let mut variables = Vec::new();
    let mut indices = BTreeMap::new();
    for (ordinal, existential) in existentials.iter().enumerate() {
        resources.record_operations(1)?;
        let spelling = existential.to_string();
        if spelling.len() > Signature::MAX_IDENTIFIER_BYTES {
            return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                node: ordinal,
                value: spelling.len(),
                limit: Signature::MAX_IDENTIFIER_BYTES,
            }));
        }
        if indices.insert(spelling.clone(), ordinal).is_some() {
            return Err(RelationError::DuplicateExistential { ordinal });
        }
        variables.push(spelling);
    }
    Ok(ExistentialIndex { variables, indices })
}

fn relation_hash_with_index(
    residuals: &[&TermConstraint],
    existentials: &[LogicVar],
    index: &ExistentialIndex,
    normalized_nodes: usize,
    unordered: bool,
    resources: &mut RelationResources,
) -> Result<Sha256Digest, RelationError> {
    // Local digesting and incidence construction each traverse the admitted
    // normalized nodes. Charge both traversals before either allocates.
    resources.record_operations(
        normalized_nodes
            .saturating_mul(2)
            .saturating_add(residuals.len().saturating_mul(2))
            .saturating_add(existentials.len()),
    )?;
    resources
        .record_operations(4usize.saturating_add(8usize.saturating_mul(existentials.len())))?;
    let encoding = canonical_constraint_set_encoding(
        residuals,
        index,
        normalized_nodes,
        unordered,
        resources,
    )?;
    let mut payload = encoding;
    let count = u32::try_from(existentials.len()).unwrap_or(u32::MAX);
    payload.extend_from_slice(&count.to_le_bytes());
    for existential in existentials {
        payload.extend_from_slice(&existential.scope().to_le_bytes());
        payload.extend_from_slice(&existential.index().to_le_bytes());
    }
    resources.record_operations(
        RELATION_FRAME
            .len()
            .saturating_add(4)
            .saturating_add(payload.len()),
    )?;
    Ok(Sha256Digest::framed(RELATION_FRAME, &payload))
}

const MAX_CANONICAL_ARRANGEMENTS: u64 = 720;

struct DecoratedConstraint<'a> {
    digest: Sha256Digest,
    residual: &'a TermConstraint,
    swap: bool,
    tied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct VariableOccurrence {
    constraint: Sha256Digest,
    path: Vec<u32>,
}

/// Encode one residual set under a canonical shared variable namespace.
fn canonical_constraint_set_encoding(
    residuals: &[&TermConstraint],
    index: &ExistentialIndex,
    normalized_nodes: usize,
    unordered: bool,
    resources: &mut RelationResources,
) -> Result<Vec<u8>, RelationError> {
    let hole_indices = &index.indices;
    let mut decorated: Vec<DecoratedConstraint> = Vec::new();
    for residual in residuals {
        reserve_constraint_identifier_bytes(residual, resources)?;
        let (digest, swap, tied) =
            constraint_digest_with_holes(residual, hole_indices, unordered, resources)?;
        decorated.push(DecoratedConstraint {
            digest,
            residual,
            swap,
            tied,
        });
    }
    decorated.sort_by_key(|entry| entry.digest);
    let constraint_runs = digest_runs(&decorated);

    let mut occurrences: BTreeMap<String, Vec<VariableOccurrence>> = BTreeMap::new();
    let mut occurrence_sites: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (constraint_index, entry) in decorated.iter().enumerate() {
        let residual = entry.residual;
        let digest = entry.digest;
        let (swap, tied) = (entry.swap, entry.tied);
        let (left, right) = match residual {
            TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => {
                if swap {
                    (right, left)
                } else {
                    (left, right)
                }
            }
        };
        let left_label = if tied { 2 } else { 0 };
        let right_label = if tied { 2 } else { 1 };
        record_variable_occurrences(
            left,
            digest,
            left_label,
            constraint_index,
            hole_indices,
            &mut occurrences,
            &mut occurrence_sites,
        );
        record_variable_occurrences(
            right,
            digest,
            right_label,
            constraint_index,
            hole_indices,
            &mut occurrences,
            &mut occurrence_sites,
        );
    }
    let no_shared_variables = occurrence_sites.values().all(|sites| sites.len() <= 1);
    let mut variable_groups: BTreeMap<Vec<VariableOccurrence>, Vec<String>> = BTreeMap::new();
    for (name, mut entries) in occurrences {
        entries.sort();
        variable_groups.entry(entries).or_default().push(name);
    }

    // With no variable shared between constraints, the sorted local digests
    // are already a complete alpha-canonical multiset encoding.
    if no_shared_variables {
        resources
            .record_operations(4usize.saturating_add(32usize.saturating_mul(decorated.len())))?;
        let mut encoding =
            Vec::with_capacity(4usize.saturating_add(32usize.saturating_mul(decorated.len())));
        encoding.extend_from_slice(&(decorated.len() as u32).to_le_bytes());
        for entry in decorated {
            encoding.extend_from_slice(entry.digest.as_bytes());
        }
        return Ok(encoding);
    }

    let mut arrangements = 1u64;
    for length in constraint_runs
        .iter()
        .map(|run| run.end - run.start)
        .chain(variable_groups.values().map(Vec::len))
    {
        arrangements = arrangements.saturating_mul(factorial(length));
    }
    if arrangements > MAX_CANONICAL_ARRANGEMENTS {
        return Err(RelationError::CanonicalizationLimit {
            arrangements,
            limit: MAX_CANONICAL_ARRANGEMENTS,
        });
    }

    let candidate_work =
        (arrangements as usize).saturating_mul(normalized_nodes.saturating_add(decorated.len()));
    resources.record_operations(candidate_work)?;

    let constraint_permutations: Vec<Vec<Vec<usize>>> = constraint_runs
        .iter()
        .map(|run| permutations(run.end - run.start))
        .collect();
    let variable_permutations: Vec<Vec<Vec<usize>>> = variable_groups
        .values()
        .map(|names| permutations(names.len()))
        .collect();
    let constraint_group_count = constraint_runs.len();
    let mut odometer = vec![0usize; constraint_group_count + variable_groups.len()];
    let mut best: Option<Vec<u8>> = None;

    loop {
        let mut variable_indices: BTreeMap<&str, usize> = BTreeMap::new();
        let mut next_index = hole_indices.len();
        for (group, names) in variable_groups.values().enumerate() {
            let permutation =
                &variable_permutations[group][odometer[constraint_group_count + group]];
            for &local in permutation {
                variable_indices.insert(names[local].as_str(), next_index);
                next_index = next_index.saturating_add(1);
            }
        }

        let mut order = Vec::with_capacity(residuals.len());
        for (group, run) in constraint_runs.iter().enumerate() {
            for &local in &constraint_permutations[group][odometer[group]] {
                order.push(decorated[run.start + local].residual);
            }
        }
        let encoding = encode_constraint_set_fixed(
            &order,
            hole_indices,
            &variable_indices,
            unordered,
            resources,
        )?;
        if let Some(current) = &best {
            resources.record_operations(encoding.len())?;
            if encoding < *current {
                best = Some(encoding);
            }
        } else {
            best = Some(encoding);
        }

        let mut slot = odometer.len();
        while slot > 0 {
            slot -= 1;
            odometer[slot] += 1;
            let limit = if slot < constraint_group_count {
                constraint_permutations[slot].len()
            } else {
                variable_permutations[slot - constraint_group_count].len()
            };
            if odometer[slot] < limit {
                break;
            }
            odometer[slot] = 0;
            if slot == 0 {
                return best.ok_or(RelationError::CanonicalizationLimit {
                    arrangements,
                    limit: MAX_CANONICAL_ARRANGEMENTS,
                });
            }
        }
        if odometer.is_empty() {
            return best.ok_or(RelationError::CanonicalizationLimit {
                arrangements,
                limit: MAX_CANONICAL_ARRANGEMENTS,
            });
        }
    }
}

fn factorial(length: usize) -> u64 {
    (2..=length).fold(1u64, |value, factor| value.saturating_mul(factor as u64))
}

fn digest_runs(decorated: &[DecoratedConstraint]) -> Vec<core::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0usize;
    for index in 1..=decorated.len() {
        if index == decorated.len() || decorated[index].digest != decorated[start].digest {
            runs.push(start..index);
            start = index;
        }
    }
    runs
}

fn permutations(length: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    let mut indices: Vec<usize> = (0..length).collect();
    loop {
        result.push(indices.clone());
        if !next_permutation(&mut indices) {
            break;
        }
    }
    result
}

fn next_permutation(indices: &mut [usize]) -> bool {
    let Some(pivot) = (0..indices.len().saturating_sub(1))
        .rev()
        .find(|&index| indices[index] < indices[index + 1])
    else {
        return false;
    };
    let Some(replacement) = (pivot + 1..indices.len())
        .rev()
        .find(|&index| indices[pivot] < indices[index])
    else {
        return false;
    };
    indices.swap(pivot, replacement);
    indices[pivot + 1..].reverse();
    true
}

fn record_variable_occurrences(
    term: &Term,
    constraint: Sha256Digest,
    side: u32,
    constraint_index: usize,
    holes: &BTreeMap<String, usize>,
    occurrences: &mut BTreeMap<String, Vec<VariableOccurrence>>,
    sites: &mut BTreeMap<String, BTreeSet<usize>>,
) {
    let mut stack = Vec::from([(term, Vec::from([side]))]);
    while let Some((node, path)) = stack.pop() {
        match node {
            Term::Var(variable) => {
                let name = variable.to_string();
                if !holes.contains_key(&name) {
                    sites
                        .entry(name.clone())
                        .or_default()
                        .insert(constraint_index);
                    occurrences
                        .entry(name)
                        .or_default()
                        .push(VariableOccurrence { constraint, path });
                }
            }
            Term::Sym(_, args) => {
                for (index, argument) in args.iter().enumerate().rev() {
                    let mut child_path = path.clone();
                    child_path.push(index as u32);
                    stack.push((argument, child_path));
                }
            }
        }
    }
}

fn constraint_node_count(constraint: &TermConstraint) -> usize {
    let (left, right) = match constraint {
        TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => (left, right),
    };
    [left, right]
        .into_iter()
        .map(|term| {
            let mut nodes = 0usize;
            let mut stack = Vec::from([term]);
            while let Some(node) = stack.pop() {
                nodes = nodes.saturating_add(1);
                if let Term::Sym(_, args) = node {
                    stack.extend(args.iter());
                }
            }
            nodes
        })
        .sum()
}

fn encode_constraint_set_fixed(
    residuals: &[&TermConstraint],
    holes: &BTreeMap<String, usize>,
    variables: &BTreeMap<&str, usize>,
    unordered: bool,
    resources: &mut RelationResources,
) -> Result<Vec<u8>, RelationError> {
    resources.record_operations(residuals.len().saturating_add(1))?;
    let total = fixed_constraint_emission_len(residuals);
    resources.record_operations(total)?;
    let mut encoding = Vec::with_capacity(total);
    encoding.extend_from_slice(&(residuals.len() as u32).to_le_bytes());
    for residual in residuals {
        let (_, _, row) = canonical_row_with_encoder(
            residual,
            unordered,
            resources,
            |left, right, out, _resources| {
                encode_term_fixed(left, holes, variables, out);
                encode_term_fixed(right, holes, variables, out);
                Ok(())
            },
        )?;
        encoding.extend_from_slice(&row);
    }
    Ok(encoding)
}

fn fixed_constraint_emission_len(residuals: &[&TermConstraint]) -> usize {
    residuals.iter().fold(4usize, |total, residual| {
        let (left, right) = match residual {
            TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => {
                (left, right)
            }
        };
        total
            .saturating_add(1)
            .saturating_add(fixed_term_emission_len(left))
            .saturating_add(fixed_term_emission_len(right))
    })
}

fn fixed_term_emission_len(term: &Term) -> usize {
    let mut nodes = 0usize;
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(_) => nodes = nodes.saturating_add(5),
            Term::Sym(symbol, args) => {
                nodes = nodes
                    .saturating_add(9)
                    .saturating_add(symbol.as_str().len());
                stack.extend(args.iter());
            }
        }
    }
    nodes
}

fn encode_term_fixed(
    term: &Term,
    holes: &BTreeMap<String, usize>,
    variables: &BTreeMap<&str, usize>,
    out: &mut Vec<u8>,
) {
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                let name = variable.as_str();
                let index = variables
                    .get(name)
                    .or_else(|| holes.get(name))
                    .copied()
                    .expect("every variable was assigned during canonicalization");
                out.push(0x00);
                push_u32(out, index as u32);
            }
            Term::Sym(symbol, args) => {
                out.push(0x01);
                let name = symbol.as_str();
                push_u32(out, args.len() as u32);
                push_u32(out, name.len() as u32);
                out.extend_from_slice(name.as_bytes());
                for argument in args.iter().rev() {
                    stack.push(argument);
                }
            }
        }
    }
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn canonical_residual_refs<'a>(
    residuals: &'a [TermConstraint],
    unordered: bool,
    resources: &mut RelationResources,
) -> Result<Vec<&'a TermConstraint>, RelationError> {
    if !unordered {
        let mut seen = BTreeSet::new();
        return Ok(residuals
            .iter()
            .filter(|residual| seen.insert(*residual))
            .collect());
    }
    Ok(
        crate::relation::digest::dedup_unordered_constraints(residuals, unordered, resources)?
            .into_iter()
            .map(|(_, residual)| residual)
            .collect(),
    )
}

/// Restore declared holes after core variable-alias elimination. Core may
/// choose any representative for an equality class; the SMT boundary must
/// choose a declared hole whenever that class contains one.
fn preserve_declared_holes(
    residuals: Vec<TermConstraint>,
    substitution: &Substitution,
    existentials: &[LogicVar],
    index: &ExistentialIndex,
    resources: &mut RelationResources,
) -> Result<Vec<TermConstraint>, RelationError> {
    if residuals.is_empty() || substitution.is_empty() {
        return Ok(residuals);
    }
    resources.record_operations(existentials.len())?;
    let mut aliases = BTreeMap::new();
    let mut alias_owners = BTreeMap::new();
    for (ordinal, _) in existentials.iter().enumerate() {
        let hole = &index.variables[ordinal];
        resources.record_operations(hole.len())?;
        let mut representative = Some(Variable::new(hole.clone()));
        let mut visited = BTreeSet::new();
        while let Some(name) = representative.as_ref() {
            resources.record_operations(1)?;
            resources.record_operations(name.as_str().len())?;
            resources.record_operations(
                name.as_str()
                    .len()
                    .max(1)
                    .saturating_mul(visited.len().max(1)),
            )?;
            if !visited.insert(name.clone()) {
                representative = None;
                break;
            }
            let next = match substitution.get_var_metered(name, resources)? {
                Some(Term::Var(next)) => {
                    resources.record_operations(next.as_str().len())?;
                    Some(next.clone())
                }
                Some(_) => None,
                None => break,
            };
            representative = next;
        }
        if let Some(alias) = representative {
            resources.record_operations(alias.as_str().len())?;
            let alias = alias.to_string();
            resources.record_operations(alias.len())?;
            resources
                .record_operations(alias.len().max(1).saturating_mul(alias_owners.len().max(1)))?;
            if alias_owners.insert(alias.clone(), ordinal).is_some() {
                // Two declared holes share one normalized alias class. The
                // later declaration is rejected deterministically, regardless
                // of the original equality row order.
                return Err(RelationError::UndeclaredExistential { ordinal });
            }
            if alias != *hole {
                resources
                    .record_operations(alias.len().max(1).saturating_mul(aliases.len().max(1)))?;
                resources.record_operations(hole.len())?;
                aliases.entry(alias).or_insert(hole.clone());
            }
        }
    }
    if aliases.is_empty() {
        return Ok(residuals);
    }
    let mut restoration = Substitution::new();
    for (alias, hole) in aliases {
        restoration.insert_metered(alias, Term::var(hole), resources)?;
    }
    residuals
        .into_iter()
        .map(|residual| {
            let (left, right, equal) = match residual {
                TermConstraint::Equal(left, right) => (left, right, true),
                TermConstraint::NotEqual(left, right) => (left, right, false),
            };
            let left = apply_checked(&restoration, &left, resources)?;
            let right = apply_checked(&restoration, &right, resources)?;
            Ok(if equal {
                TermConstraint::Equal(left, right)
            } else {
                TermConstraint::NotEqual(left, right)
            })
        })
        .collect()
}

fn reserve_constraint_identifier_bytes(
    residual: &TermConstraint,
    resources: &mut RelationResources,
) -> Result<(), RelationError> {
    let (left, right) = match residual {
        TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => (left, right),
    };
    for term in [left, right] {
        let mut stack = Vec::from([term]);
        while let Some(node) = stack.pop() {
            match node {
                Term::Var(variable) => {
                    resources.record_operations(variable.as_str().len())?;
                }
                Term::Sym(symbol, args) => {
                    resources.record_operations(symbol.as_str().len())?;
                    stack.extend(args.iter());
                }
            }
        }
    }
    Ok(())
}

fn constraint_emission_len(
    residual: &TermConstraint,
    resources: &mut RelationResources,
) -> Result<usize, RelationError> {
    let (left, right) = match residual {
        TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => (left, right),
    };
    Ok(1usize
        .saturating_add(term_emission_len(left, resources)?)
        .saturating_add(term_emission_len(right, resources)?))
}

fn term_emission_len(
    term: &Term,
    resources: &mut RelationResources,
) -> Result<usize, RelationError> {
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
                    }
                    .into());
                }
                stack.extend(args.iter().rev());
            }
        }
    }
    Ok(bytes)
}

/// Encode a disequality in both orientations with one shared namespace.
/// The smaller whole row wins; an exact tie has neutral side identity.
fn canonical_row_with_encoder(
    residual: &TermConstraint,
    unordered: bool,
    resources: &mut RelationResources,
    mut encode_pair: impl FnMut(
        &Term,
        &Term,
        &mut Vec<u8>,
        &mut RelationResources,
    ) -> Result<(), RelationError>,
) -> Result<(bool, bool, Vec<u8>), RelationError> {
    let (left, right, tag) = match residual {
        TermConstraint::Equal(left, right) => (left, right, 0x10),
        TermConstraint::NotEqual(left, right) => (left, right, 0x11),
    };
    if tag == 0x10 || !unordered {
        let mut encoding = Vec::new();
        encoding.push(tag);
        encode_pair(left, right, &mut encoding, resources)?;
        return Ok((false, false, encoding));
    }
    let row_len = constraint_emission_len(residual, resources)?;
    resources.record_operations(row_len.saturating_mul(2))?;
    let mut forward = Vec::with_capacity(row_len);
    forward.push(tag);
    encode_pair(left, right, &mut forward, resources)?;
    let mut reverse = Vec::with_capacity(row_len);
    reverse.push(tag);
    encode_pair(right, left, &mut reverse, resources)?;
    resources.record_operations(row_len)?;
    let ordering = reverse.cmp(&forward);
    let tied = ordering.is_eq();
    let swap = ordering.is_lt();
    let encoding = if swap { reverse } else { forward };
    Ok((swap, tied, encoding))
}

/// Digest one residual with declared holes fixed and non-hole variables local.
fn constraint_digest_with_holes(
    residual: &TermConstraint,
    holes: &BTreeMap<String, usize>,
    unordered: bool,
    resources: &mut RelationResources,
) -> Result<(Sha256Digest, bool, bool), RelationError> {
    let (swap, tied, encoding) = canonical_row_with_encoder(
        residual,
        unordered,
        resources,
        |left, right, out, resources| {
            let mut variables = Vec::new();
            let mut indices = BTreeMap::new();
            crate::relation::digest::encode_term_with_base(
                left,
                holes,
                &mut variables,
                &mut indices,
                out,
                resources,
            )?;
            crate::relation::digest::encode_term_with_base(
                right,
                holes,
                &mut variables,
                &mut indices,
                out,
                resources,
            )?;
            Ok(())
        },
    )?;
    resources.record_operations(
        "amari.relation.constraint/v1"
            .len()
            .saturating_add(4)
            .saturating_add(encoding.len()),
    )?;
    Ok((
        Sha256Digest::framed("amari.relation.constraint/v1", &encoding),
        swap,
        tied,
    ))
}

// ---- encoding IR (shared namespace) ------------------------------------

/// One preorder node of an encoded constraint side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConstraintNode {
    /// A variable occurrence: its positional index in the shared namespace.
    Var {
        /// Positional index in the shared namespace.
        index: usize,
    },
    /// A symbol application.
    App {
        /// Canonical signature ordinal.
        ordinal: usize,
        /// Applied arity.
        arity: usize,
    },
}

/// One encoded side of one residual disequality.
///
/// Names are never caller text: variables are positional (`v<i>`) and
/// applications are content-addressed, exactly as the query encoder emits
/// them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedConstraintSide {
    root: ConstraintNode,
    descendants: Vec<ConstraintNode>,
    depth: usize,
}

impl EncodedConstraintSide {
    /// Variable identities, one entry per preorder occurrence.
    pub fn variable_indices(&self) -> Vec<usize> {
        self.nodes()
            .filter_map(|node| match node {
                ConstraintNode::Var { index } => Some(*index),
                ConstraintNode::App { .. } => None,
            })
            .collect()
    }

    /// The root followed by every descendant, in preorder.
    fn nodes(&self) -> impl Iterator<Item = &ConstraintNode> {
        core::iter::once(&self.root).chain(self.descendants.iter())
    }

    /// Application nodes plus variable occurrences.
    pub fn node_count(&self) -> usize {
        self.descendants.len().saturating_add(1)
    }

    /// Structural depth: a variable or constant is depth 1.
    pub fn depth(&self) -> usize {
        self.depth
    }
}

/// Every residual disequality encoded under ONE shared free-variable
/// namespace, with the declared existentials interned first.
///
/// This is the property two independent query encodings cannot express: a
/// variable occurring in two residuals is the same free constant of the
/// obligation.
#[derive(Clone)]
pub struct EncodedConstraints {
    pairs: Vec<(EncodedConstraintSide, EncodedConstraintSide)>,
    disequalities: Vec<bool>,
    variables: Vec<String>,
    existentials: Vec<LogicVar>,
}

impl fmt::Debug for EncodedConstraints {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EncodedConstraints")
            .field("pairs", &self.pairs)
            .field("disequalities", &self.disequalities)
            .field("existentials", &self.existentials)
            .finish()
    }
}

impl PartialEq for EncodedConstraints {
    fn eq(&self, other: &Self) -> bool {
        self.pairs == other.pairs
            && self.disequalities == other.disequalities
            && self.existentials == other.existentials
    }
}

impl Eq for EncodedConstraints {}

impl EncodedConstraints {
    /// Number of residual constraints.
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    /// True when no residual constraint was supplied.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Nodes over all sides.
    pub fn node_count(&self) -> usize {
        self.pairs.iter().fold(0usize, |total, (left, right)| {
            total
                .saturating_add(left.node_count())
                .saturating_add(right.node_count())
        })
    }

    /// Deepest encoded side, or zero for an empty conjunction.
    pub fn max_depth(&self) -> usize {
        self.pairs.iter().fold(0usize, |deepest, (left, right)| {
            deepest.max(left.depth()).max(right.depth())
        })
    }

    /// Distinct variables interned, existentials first.
    pub fn variable_count(&self) -> usize {
        self.variables.len()
    }

    /// The admitted existential list, in declaration order.
    pub fn existentials(&self) -> &[LogicVar] {
        &self.existentials
    }

    /// The (left, right) sides, in residual order.
    pub fn sides(&self) -> &[(EncodedConstraintSide, EncodedConstraintSide)] {
        &self.pairs
    }

    /// Whether a pair is a disequality (`true`) or equality (`false`).
    pub fn polarity(&self, index: usize) -> Option<bool> {
        self.disequalities.get(index).copied()
    }

    /// Whether each pair is asserted as a disequality (`true`) or as an
    /// equality (`false`).
    ///
    /// A core residual set contains only disequalities; the flag keeps the
    /// encoder total over [`TermConstraint`] instead of silently reinterpreting
    /// an equality as its negation.
    fn disequalities(&self) -> &[bool] {
        &self.disequalities
    }
}

/// Validate and encode the normalized residual disequalities under one shared
/// namespace. Charges nodes/variables BEFORE the work. Only
/// `RelationError::{Smt, DuplicateExistential, UndeclaredExistential}` can be
/// produced here.
///
/// Declared existential holes are interned first, so their spelling
/// (`?<scope>.<index>`, exactly what `BackwardClause::freshen` writes into
/// freshened terms) shares one free constant with any term variable spelled
/// the same way. A declared hole that does not occur in the residual set is a
/// typed rejection: a verdict about a formula that never mentions the hole
/// says nothing about it.
pub fn encode_constraints(
    signature: &Signature,
    residuals: &[TermConstraint],
    existentials: &[LogicVar],
    resources: &mut SmtResources,
) -> Result<EncodedConstraints, RelationError> {
    let mut variables: Vec<String> = Vec::new();
    let mut indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut occurred: Vec<bool> = Vec::new();
    for (ordinal, existential) in existentials.iter().enumerate() {
        let spelling = existential.to_string();
        if spelling.len() > Signature::MAX_IDENTIFIER_BYTES {
            return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                node: ordinal,
                value: spelling.len(),
                limit: Signature::MAX_IDENTIFIER_BYTES,
            }));
        }
        if indices.contains_key(&spelling) {
            return Err(RelationError::DuplicateExistential { ordinal });
        }
        intern(&mut variables, &mut indices, &spelling, resources)?;
        occurred.push(false);
    }

    let mut pairs = Vec::new();
    let mut disequalities = Vec::new();
    let mut offset = 0usize;
    for residual in residuals {
        let (left, right, is_disequality) = match residual {
            TermConstraint::Equal(left, right) => (left, right, false),
            TermConstraint::NotEqual(left, right) => (left, right, true),
        };
        let (encoded_left, left_nodes) = encode_side(
            signature,
            left,
            &mut variables,
            &mut indices,
            &mut occurred,
            resources,
            offset,
        )?;
        offset = offset.saturating_add(left_nodes);
        let (encoded_right, right_nodes) = encode_side(
            signature,
            right,
            &mut variables,
            &mut indices,
            &mut occurred,
            resources,
            offset,
        )?;
        offset = offset.saturating_add(right_nodes);
        pairs.push((encoded_left, encoded_right));
        disequalities.push(is_disequality);
    }

    for (ordinal, seen) in occurred.iter().enumerate() {
        if !seen {
            return Err(RelationError::UndeclaredExistential { ordinal });
        }
    }

    Ok(EncodedConstraints {
        pairs,
        disequalities,
        variables,
        existentials: existentials.to_vec(),
    })
}

/// Lower with the declaration index already admitted by the validator.
fn encode_constraints_with_index(
    signature: &Signature,
    residuals: &[&TermConstraint],
    existentials: &[LogicVar],
    index: &ExistentialIndex,
    resources: &mut SmtResources,
) -> Result<EncodedConstraints, RelationError> {
    // Declared holes occupy the same SMT variable budget as every later
    // free variable. Charge them before cloning the admitted index.
    for _ in existentials {
        resources.record_variable()?;
    }
    let mut variables = index.variables.clone();
    let mut indices = index.indices.clone();
    let mut occurred = vec![false; existentials.len()];
    let mut pairs = Vec::new();
    let mut disequalities = Vec::new();
    let mut offset = 0usize;
    for residual in residuals {
        let (left, right, is_disequality) = match *residual {
            TermConstraint::Equal(left, right) => (left, right, false),
            TermConstraint::NotEqual(left, right) => (left, right, true),
        };
        let (encoded_left, left_nodes) = encode_side(
            signature,
            left,
            &mut variables,
            &mut indices,
            &mut occurred,
            resources,
            offset,
        )?;
        offset = offset.saturating_add(left_nodes);
        let (encoded_right, right_nodes) = encode_side(
            signature,
            right,
            &mut variables,
            &mut indices,
            &mut occurred,
            resources,
            offset,
        )?;
        offset = offset.saturating_add(right_nodes);
        pairs.push((encoded_left, encoded_right));
        disequalities.push(is_disequality);
    }
    for (ordinal, seen) in occurred.iter().enumerate() {
        if !seen {
            return Err(RelationError::UndeclaredExistential { ordinal });
        }
    }
    Ok(EncodedConstraints {
        pairs,
        disequalities,
        variables,
        existentials: existentials.to_vec(),
    })
}

/// Reserve or look up one shared free constant, charging a new variable.
fn intern(
    variables: &mut Vec<String>,
    indices: &mut BTreeMap<String, usize>,
    spelling: &str,
    resources: &mut SmtResources,
) -> Result<usize, RelationError> {
    if let Some(index) = indices.get(spelling) {
        return Ok(*index);
    }
    resources.record_variable()?;
    let index = variables.len();
    variables.push(String::from(spelling));
    indices.insert(String::from(spelling), index);
    Ok(index)
}

/// Metered, iterative, preorder encoding of one constraint side.
///
/// `offset` is the number of nodes already encoded in the obligation, so the
/// reported node ordinals are positions in the whole constraint conjunction.
/// The traversal uses an explicit worklist and pushes children in reverse, so
/// pop order is preorder and depth never depends on the call stack.
fn encode_side(
    signature: &Signature,
    term: &Term,
    variables: &mut Vec<String>,
    indices: &mut BTreeMap<String, usize>,
    occurred: &mut [bool],
    resources: &mut SmtResources,
    offset: usize,
) -> Result<(EncodedConstraintSide, usize), RelationError> {
    let mut descendants: Vec<ConstraintNode> = Vec::new();
    let mut worklist: Vec<(&Term, usize)> = Vec::new();
    let mut max_depth = 1usize;

    // The root is charged and inspected first, before any pending child is
    // named or queued.
    resources.record_term_node()?;
    let (root, children) = inspect(
        signature, term, variables, indices, occurred, resources, offset,
    )?;
    resources.ensure_term_nodes(children.map_or(0, <[Term]>::len))?;
    schedule(&mut worklist, children, 2);

    while let Some((current, depth)) = worklist.pop() {
        // Charge one node BEFORE inspecting it.
        resources.record_term_node()?;
        if depth > MAX_TERM_DEPTH {
            return Err(RelationError::Smt(SmtError::LimitExceeded {
                resource: "smt term depth",
                limit: MAX_TERM_DEPTH,
            }));
        }
        max_depth = max_depth.max(depth);
        let node_index = offset.saturating_add(descendants.len()).saturating_add(1);
        let (node, children) = inspect(
            signature, current, variables, indices, occurred, resources, node_index,
        )?;
        resources.ensure_term_nodes(
            worklist
                .len()
                .saturating_add(children.map_or(0, <[Term]>::len)),
        )?;
        descendants.push(node);
        schedule(&mut worklist, children, depth.saturating_add(1));
    }

    let nodes = descendants.len().saturating_add(1);
    Ok((
        EncodedConstraintSide {
            root,
            descendants,
            depth: max_depth,
        },
        nodes,
    ))
}

/// Push children so that pop order is preorder.
fn schedule<'a>(worklist: &mut Vec<(&'a Term, usize)>, children: Option<&'a [Term]>, depth: usize) {
    if let Some(children) = children {
        for child in children.iter().rev() {
            worklist.push((child, depth));
        }
    }
}

/// Validate one node without naming it or allocating encoded IR.
fn inspect<'a>(
    signature: &Signature,
    term: &'a Term,
    variables: &mut Vec<String>,
    indices: &mut BTreeMap<String, usize>,
    occurred: &mut [bool],
    resources: &mut SmtResources,
    node: usize,
) -> Result<(ConstraintNode, Option<&'a [Term]>), RelationError> {
    match term {
        Term::Var(variable) => {
            if variable.as_str().len() > Signature::MAX_IDENTIFIER_BYTES {
                return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                    node,
                    value: variable.as_str().len(),
                    limit: Signature::MAX_IDENTIFIER_BYTES,
                }));
            }
            let index = intern(variables, indices, variable.as_str(), resources)?;
            if let Some(flag) = occurred.get_mut(index) {
                *flag = true;
            }
            Ok((ConstraintNode::Var { index }, None))
        }
        Term::Sym(symbol, args) => {
            if symbol.as_str().len() > Signature::MAX_IDENTIFIER_BYTES {
                return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                    node,
                    value: symbol.as_str().len(),
                    limit: Signature::MAX_IDENTIFIER_BYTES,
                }));
            }
            let Some(declared) = signature.arity_of(symbol.as_str()) else {
                return Err(RelationError::Smt(SmtError::UndeclaredSymbol {
                    node,
                    arity: args.len(),
                }));
            };
            if declared != args.len() {
                return Err(RelationError::Smt(SmtError::ArityMismatch {
                    node,
                    declared,
                    found: args.len(),
                }));
            }
            let Some(ordinal) = signature.ordinal_of(symbol.as_str(), declared) else {
                // `arity_of` and `ordinal_of` agree on an admitted signature,
                // so this arm is unreachable; it reports the same typed
                // rejection instead of panicking.
                return Err(RelationError::Smt(SmtError::UndeclaredSymbol {
                    node,
                    arity: args.len(),
                }));
            };
            Ok((
                ConstraintNode::App {
                    ordinal,
                    arity: args.len(),
                },
                Some(args.as_slice()),
            ))
        }
    }
}

// ---- constraint certificate --------------------------------------------

/// Counts only: no term text, no model text, no diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConstraintObservation {
    /// Term nodes encoded for the obligation.
    pub term_nodes: usize,
    /// Distinct free constants of the shared residual namespace.
    pub variables: usize,
    /// Declared existential holes.
    pub existentials: usize,
    /// Rule axioms asserted.
    pub rules: usize,
    /// Residual disequalities asserted.
    pub residuals: usize,
    /// Assertions made (axioms plus residuals).
    pub assertions: usize,
}

/// The five identity digests a constraint certificate binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ConstraintBindings {
    /// The caller's signature identity.
    signature: Sha256Digest,
    /// The rule-system identity.
    system: Sha256Digest,
    /// The configuration identity.
    config: Sha256Digest,
    /// The frozen-profile identity.
    profile: Sha256Digest,
    /// The constrained-relation identity, or the zero digest for a core
    /// verdict (no obligation existed, so no relation was decided).
    relation: Sha256Digest,
}

/// A certificate a constraint verdict was issued under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstraintCertificate {
    verdict: ConstraintVerdict,
    solver: Option<SolverIdentity>,
    bindings: ConstraintBindings,
    resources: ConstraintObservation,
}

impl ConstraintCertificate {
    /// The sanitized verdict.
    pub fn verdict(&self) -> &ConstraintVerdict {
        &self.verdict
    }

    /// The solver evidence, `Some` iff a solver actually ran.
    pub fn evidence(&self) -> Option<&ConstraintEvidence> {
        match &self.verdict {
            ConstraintVerdict::Solver(evidence) => Some(evidence),
            ConstraintVerdict::CoreUnsatisfiable | ConstraintVerdict::CoreUnsupportedTheory => None,
        }
    }

    /// The solver selection, `None` iff the verdict is a core verdict: no
    /// solver was constructed.
    pub fn solver(&self) -> Option<&SolverIdentity> {
        self.solver.as_ref()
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

    /// The constrained-relation identity ([`relation_hash`]), or the zero
    /// digest for a core verdict: core normalization decided the set before
    /// any obligation existed, so no relation identity was computed.
    pub fn relation_hash(&self) -> Sha256Digest {
        self.bindings.relation
    }

    /// The count-only resource observation.
    pub fn resources(&self) -> &ConstraintObservation {
        &self.resources
    }

    /// Identity and verdict digest.
    ///
    /// Model-dependent witness data is deliberately excluded: the witness
    /// counts vary across valid runs, so identity and outcome class are what
    /// a digest commits to (Task 50's A5, applied here).
    pub fn digest(&self) -> Sha256Digest {
        let (verdict, evidence, reason) = match self.verdict {
            ConstraintVerdict::CoreUnsatisfiable => {
                (VERDICT_CORE_UNSATISFIABLE, EVIDENCE_NONE, REASON_NONE)
            }
            ConstraintVerdict::CoreUnsupportedTheory => {
                (VERDICT_CORE_UNSUPPORTED_THEORY, EVIDENCE_NONE, REASON_NONE)
            }
            ConstraintVerdict::Solver(evidence) => {
                (VERDICT_SOLVER, evidence_tag(evidence), reason_tag(evidence))
            }
        };
        let mut payload = Vec::new();
        payload.push(verdict);
        payload.push(evidence);
        payload.push(reason);
        for digest in [
            self.bindings.signature,
            self.bindings.system,
            self.bindings.config,
            self.bindings.profile,
            self.bindings.relation,
        ] {
            payload.extend_from_slice(digest.as_bytes());
        }
        match &self.solver {
            Some(identity) => {
                payload.push(1);
                push_text(&mut payload, identity.tactic);
                push_text(&mut payload, identity.profile);
                push_text(&mut payload, identity.z3_version);
            }
            None => payload.push(0),
        }
        for count in [
            self.resources.term_nodes,
            self.resources.variables,
            self.resources.existentials,
            self.resources.rules,
            self.resources.residuals,
            self.resources.assertions,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        Sha256Digest::framed(CONSTRAINT_CERTIFICATE_FRAME, &payload)
    }

    /// True only for `Solver(ConstraintEvidence::Satisfiable(_))`.
    ///
    /// A core verdict, a solver refutation, and an unknown outcome never
    /// prove satisfiability.
    pub fn proves_satisfiable(&self) -> bool {
        matches!(
            self.verdict,
            ConstraintVerdict::Solver(ConstraintEvidence::Satisfiable(_))
        )
    }

    /// True only for `ConstraintVerdict::CoreUnsatisfiable`.
    pub fn is_core_unsatisfiable(&self) -> bool {
        matches!(self.verdict, ConstraintVerdict::CoreUnsatisfiable)
    }

    /// True only for `Solver(ConstraintEvidence::Unknown(_))`.
    pub fn is_unknown(&self) -> bool {
        matches!(
            self.verdict,
            ConstraintVerdict::Solver(ConstraintEvidence::Unknown(_))
        )
    }

    /// Issue a certificate. Crate-private: certificates are obtainable only
    /// from a check call, never by construction.
    pub(crate) fn issue(
        verdict: ConstraintVerdict,
        solver: Option<SolverIdentity>,
        bindings: ConstraintBindings,
        resources: ConstraintObservation,
    ) -> Self {
        Self {
            verdict,
            solver,
            bindings,
            resources,
        }
    }
}

/// Evidence tag for one constraint evidence value.
fn evidence_tag(evidence: ConstraintEvidence) -> u8 {
    match evidence {
        ConstraintEvidence::Satisfiable(_) => EVIDENCE_SATISFIABLE,
        ConstraintEvidence::Refuted => EVIDENCE_REFUTED,
        ConstraintEvidence::Unknown(_) => EVIDENCE_UNKNOWN,
    }
}

/// Reason tag for one constraint evidence value.
fn reason_tag(evidence: ConstraintEvidence) -> u8 {
    match evidence {
        ConstraintEvidence::Unknown(UnknownReason::Timeout) => REASON_TIMEOUT,
        ConstraintEvidence::Unknown(UnknownReason::Incomplete) => REASON_INCOMPLETE,
        ConstraintEvidence::Satisfiable(_) | ConstraintEvidence::Refuted => REASON_NONE,
    }
}

// ---- round-trip vocabulary ---------------------------------------------

/// What the solver established about one residual round trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundTripEvidence {
    /// `axioms AND source != target` is unsatisfiable: the reconstructed
    /// source is theory-equal to the step target.
    Proved,
    /// A separating model exists. Defensive arm: unreachable for an admitted
    /// residual, because the firing rule's own universally quantified axiom
    /// instantiates to `source = target`. Present because the `SatResult`
    /// mapping is exhaustive.
    Refuted(RefutationSummary),
    /// The frozen profile could not decide; never a proof.
    Unknown(UnknownReason),
}

/// Counts only: no term text, no model text, no diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundTripObservation {
    /// Term nodes encoded for the obligation.
    pub term_nodes: usize,
    /// Distinct free constants of the query namespace.
    pub free_variables: usize,
    /// Rule axioms asserted.
    pub rules: usize,
    /// Assertions made (the axioms plus the disequality).
    pub assertions: usize,
    /// Erased bindings the residual carried.
    pub erased_bindings: usize,
    /// Depth of the residual's position.
    pub position_depth: usize,
}

/// The five identity digests a round-trip certificate binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RoundTripBindings {
    /// The caller's signature identity.
    signature: Sha256Digest,
    /// The rule-system identity.
    system: Sha256Digest,
    /// The configuration identity.
    config: Sha256Digest,
    /// The frozen-profile identity.
    profile: Sha256Digest,
    /// The core residual authority digest, reused verbatim.
    residual: Sha256Digest,
}

/// A certificate a round-trip outcome was issued under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoundTripCertificate {
    evidence: RoundTripEvidence,
    solver: SolverIdentity,
    bindings: RoundTripBindings,
    resources: RoundTripObservation,
}

impl RoundTripCertificate {
    /// The sanitized outcome.
    pub fn evidence(&self) -> &RoundTripEvidence {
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

    /// The core residual authority digest (`RewriteResidual::digest()`),
    /// reused verbatim: the SMT layer never redefines residual identity.
    pub fn residual_hash(&self) -> Sha256Digest {
        self.bindings.residual
    }

    /// The count-only resource observation.
    pub fn resources(&self) -> &RoundTripObservation {
        &self.resources
    }

    /// Identity and outcome digest.
    ///
    /// Model-dependent witness data is deliberately excluded, so two runs
    /// with the same identity and the same outcome class share a digest.
    pub fn digest(&self) -> Sha256Digest {
        let (evidence, reason) = match self.evidence {
            RoundTripEvidence::Proved => (ROUND_TRIP_PROVED, REASON_NONE),
            RoundTripEvidence::Refuted(_) => (ROUND_TRIP_REFUTED, REASON_NONE),
            RoundTripEvidence::Unknown(UnknownReason::Timeout) => {
                (ROUND_TRIP_UNKNOWN, REASON_TIMEOUT)
            }
            RoundTripEvidence::Unknown(UnknownReason::Incomplete) => {
                (ROUND_TRIP_UNKNOWN, REASON_INCOMPLETE)
            }
        };
        let mut payload = Vec::new();
        payload.push(evidence);
        payload.push(reason);
        for digest in [
            self.bindings.signature,
            self.bindings.system,
            self.bindings.config,
            self.bindings.profile,
            self.bindings.residual,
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
            self.resources.erased_bindings,
            self.resources.position_depth,
        ] {
            payload.extend_from_slice(&count_u64(count).to_le_bytes());
        }
        Sha256Digest::framed(ROUND_TRIP_CERTIFICATE_FRAME, &payload)
    }

    /// True only for [`RoundTripEvidence::Proved`].
    ///
    /// A separating model and an unknown outcome never prove a round trip.
    pub fn proves_round_trip(&self) -> bool {
        matches!(self.evidence, RoundTripEvidence::Proved)
    }

    /// Issue a certificate. Crate-private: certificates are obtainable only
    /// from a check call, never by construction.
    pub(crate) fn issue(
        evidence: RoundTripEvidence,
        solver: SolverIdentity,
        bindings: RoundTripBindings,
        resources: RoundTripObservation,
    ) -> Self {
        Self {
            evidence,
            solver,
            bindings,
            resources,
        }
    }
}

// ---- the validator ------------------------------------------------------

/// A validated relation/residual obligation set over vendored Z3.
///
/// Composes the admitted [`Z3RewriteSolver`]: signature, rule system, and
/// configuration are admitted exactly once, under Task 50's normative order,
/// and the frozen profile identity is inherited unchanged (profile v12).
/// Holds plain data only (`Send + Sync`): every Z3 object is constructed and
/// dropped inside the check methods on the calling thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Z3RelationValidator {
    solver: Z3RewriteSolver,
    signature_hash: Sha256Digest,
    system_hash: Sha256Digest,
    config_hash: Sha256Digest,
    profile_hash: Sha256Digest,
}

enum ConstraintPreparation {
    Core(ConstraintVerdict),
    Solver {
        residuals: Vec<TermConstraint>,
        existential_index: ExistentialIndex,
        admission: RelationResources,
    },
}

struct RoundTripPreparation {
    encoded: EncodedQuery,
    encoded_rules: Vec<EncodedRule>,
    rule_nodes: usize,
    bindings: RoundTripBindings,
    erased_bindings: usize,
    position_depth: usize,
}

struct ConstraintObligation {
    encoded: EncodedConstraints,
    encoded_rules: Vec<EncodedRule>,
    rule_nodes: usize,
    bindings: ConstraintBindings,
    assertions: usize,
    rules: usize,
}

impl Z3RelationValidator {
    /// Admit the signature/rule system/configuration through
    /// [`Z3RewriteSolver::new`] (no Z3 object is created).
    pub fn new(
        signature: Signature,
        system: TermSystem,
        config: SmtConfig,
    ) -> Result<Self, SmtError> {
        let solver = Z3RewriteSolver::new(signature, system, config)?;
        let signature_hash = solver.signature().digest();
        let system_hash = system_hash(solver.signature(), solver.system());
        let config_hash = config.digest();
        let profile_hash = SolverProfile::digest(config.timeout_ms());
        Ok(Self {
            solver,
            signature_hash,
            system_hash,
            config_hash,
            profile_hash,
        })
    }

    /// The composed, admitted rewrite solver.
    pub fn solver(&self) -> &Z3RewriteSolver {
        &self.solver
    }

    /// The validated signature.
    pub fn signature(&self) -> &Signature {
        self.solver.signature()
    }

    /// The validated rule system.
    pub fn system(&self) -> &TermSystem {
        self.solver.system()
    }

    /// The validated ceilings and timeout.
    pub fn config(&self) -> &SmtConfig {
        self.solver.config()
    }

    /// Decide whether the normalized residual constraints are realizable
    /// under the rule axioms.
    ///
    /// Admission order is normative: borrowed terms are metered under
    /// `limits`, the existentials are admitted, core normalization decides
    /// the set, the assertion ceiling is checked, and only then are the
    /// residuals encoded, hashed, and handed to the frozen profile. A core
    /// verdict returns before any hash, boundary check, or Z3 object exists.
    pub fn check_constraints(
        &self,
        constraints: &ConstraintSet,
        existentials: &[LogicVar],
        limits: &RelationLimits,
    ) -> Result<ConstraintCertificate, RelationError> {
        match self.prepare_constraints(constraints, existentials, limits)? {
            ConstraintPreparation::Core(verdict) => Ok(self.core_certificate(verdict)),
            ConstraintPreparation::Solver {
                residuals,
                existential_index,
                mut admission,
            } => {
                let obligation = self.prepare_constraint_obligation(
                    &residuals,
                    existentials,
                    &existential_index,
                    &mut admission,
                )?;
                let _guard = Z3_BOUNDARY
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                self.solve_constraint_obligation(obligation)
            }
        }
    }

    /// [`Self::check_constraints`] under an already-held process boundary.
    #[cfg(test)]
    fn check_constraints_locked(
        &self,
        constraints: &ConstraintSet,
        existentials: &[LogicVar],
        limits: &RelationLimits,
    ) -> Result<ConstraintCertificate, RelationError> {
        match self.prepare_constraints(constraints, existentials, limits)? {
            ConstraintPreparation::Core(verdict) => Ok(self.core_certificate(verdict)),
            ConstraintPreparation::Solver {
                residuals,
                existential_index,
                mut admission,
            } => {
                let obligation = self.prepare_constraint_obligation(
                    &residuals,
                    existentials,
                    &existential_index,
                    &mut admission,
                )?;
                self.solve_constraint_obligation(obligation)
            }
        }
    }

    /// Admit and normalize without touching the process-global boundary.
    fn prepare_constraints(
        &self,
        constraints: &ConstraintSet,
        existentials: &[LogicVar],
        limits: &RelationLimits,
    ) -> Result<ConstraintPreparation, RelationError> {
        let config = self.solver.config();

        // Cheap count admission precedes every borrowed walk.
        if existentials.len() > config.max_variables() {
            return Err(RelationError::Smt(SmtError::LimitExceeded {
                resource: "smt variables",
                limit: config.max_variables(),
            }));
        }

        // 1. Borrowed term admission: no allocation, no hash, no support.
        let mut admission = RelationResources::new(limits);
        admission.record_constraints(constraints.len())?;
        let mut total_nodes = 0usize;
        let mut offset = 0usize;
        for constraint in constraints.constraints() {
            let (left, right) = match constraint {
                TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => {
                    (left, right)
                }
            };
            for side in [left, right] {
                let (nodes, depth) = shape(side, &mut admission, offset)?;
                admission.record_term(nodes, depth)?;
                total_nodes = total_nodes.saturating_add(nodes);
                offset = offset.saturating_add(nodes);
            }
        }
        // Charge the canonicalization pass BEFORE any digest is computed.
        admission.record_operations(total_nodes.saturating_add(constraints.len()))?;

        // 2. Existential admission: one metered index shared by lowering
        // and relation hashing.
        let existential_index = admit_existentials(existentials, &mut admission)?;

        // Reserve normalized local hashing and incidence construction before
        // core normalization can allocate canonical residuals.
        admission.record_operations(total_nodes.saturating_add(constraints.len()))?;

        // 3. Core normalization decides the set; a core verdict ends here.
        match constraints.normalize_with_resources(&mut admission)? {
            ConstraintOutcome::Unsatisfiable => Ok(ConstraintPreparation::Core(
                ConstraintVerdict::CoreUnsatisfiable,
            )),
            ConstraintOutcome::UnsupportedTheory => Ok(ConstraintPreparation::Core(
                ConstraintVerdict::CoreUnsupportedTheory,
            )),
            ConstraintOutcome::Satisfiable {
                residuals,
                substitution,
            } => {
                let residuals = preserve_declared_holes(
                    residuals,
                    &substitution,
                    existentials,
                    &existential_index,
                    &mut admission,
                )?;
                Ok(ConstraintPreparation::Solver {
                    residuals,
                    existential_index,
                    admission,
                })
            }
        }
    }

    /// A core verdict carried without a solver, an encoding, or a caller
    /// term hash.
    ///
    /// Only the validator's already-admitted identities are bound (they are
    /// bounded by construction, not by this caller's data), and the relation
    /// slot is the zero sentinel: core normalization decided the set before
    /// any constrained relation existed.
    fn core_certificate(&self, verdict: ConstraintVerdict) -> ConstraintCertificate {
        ConstraintCertificate::issue(
            verdict,
            None,
            ConstraintBindings {
                signature: self.signature_hash,
                system: self.system_hash,
                config: self.config_hash,
                profile: self.profile_hash,
                // No obligation existed, so no constrained relation was
                // decided: the relation slot is the zero sentinel.
                relation: Sha256Digest::from_bytes([0u8; 32]),
            },
            ConstraintObservation {
                term_nodes: 0,
                variables: 0,
                existentials: 0,
                rules: 0,
                residuals: 0,
                assertions: 0,
            },
        )
    }

    /// Replay the residual exactly, then prove its source is theory-equal to
    /// the step target.
    ///
    /// Core replay is the exact authority and runs before any encoding: a
    /// tampered residual, an unknown rule identity, or a bad binding schema
    /// is a typed core error and never reaches the solver. The obligation is
    /// `axioms AND source != target`; `unsat` means the reconstructed source
    /// is theory-equal to the target — which is theory-consistency under the
    /// supplied equations, not a claim that the rewrite relation is
    /// invertible.
    pub fn check_round_trip(
        &self,
        residual: &RewriteResidual,
        target: &Term,
        limits: &RelationLimits,
    ) -> Result<RoundTripCertificate, RelationError> {
        let preparation = self.prepare_round_trip(residual, target, limits)?;
        let _guard = Z3_BOUNDARY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.solve_round_trip(preparation)
    }

    /// Admit, replay, encode, and hash without touching the Z3 mutex.
    fn prepare_round_trip(
        &self,
        residual: &RewriteResidual,
        target: &Term,
        limits: &RelationLimits,
    ) -> Result<RoundTripPreparation, RelationError> {
        let config = self.solver.config();

        // Cheap residual structure precedes borrowed target admission.
        let position_depth = residual.position.as_slice().len();
        if position_depth > RelationLimits::MAX_TERM_DEPTH {
            return Err(RelationError::PositionTooDeep {
                value: position_depth,
                limit: RelationLimits::MAX_TERM_DEPTH,
            });
        }
        let erased_bindings = residual.erased_bindings.len();
        if erased_bindings > config.max_variables() {
            return Err(RelationError::BindingTooMany {
                value: erased_bindings,
                limit: config.max_variables(),
            });
        }

        // 1. Borrowed target admission.
        let mut admission = RelationResources::new(limits);
        let (nodes, depth) = shape(target, &mut admission, 0)?;
        admission.record_term(nodes, depth)?;

        // 2. Residual structural admission: cheap integers first, then the
        //    binding terms, then the schema (before any rule identity hash).
        let mut offset = 0usize;
        for (_, bound) in &residual.erased_bindings {
            let (nodes, depth) = shape(bound, &mut admission, offset)?;
            admission.record_term(nodes, depth)?;
            offset = offset.saturating_add(nodes);
        }

        // 3. Core replay with one shared meter. Every matching-ID candidate
        // must reconstruct the exact source authority; the first alpha-
        // equivalent schema is not privileged.
        let target_hash = literal_term_metered(target, &mut admission)?;
        if target_hash != residual.target_hash {
            return Err(mismatch("target hash does not match"));
        }
        let subterm = target
            .subterm(&residual.position)
            .ok_or_else(|| mismatch("position is not valid in target"))?;
        for (index, (key, _)) in residual.erased_bindings.iter().enumerate() {
            if *key != LogicVar::new(0, index as u32) {
                return Err(mismatch("binding schema key mismatch"));
            }
        }
        let mut source = None;
        let mut last_error = None;
        for rule in self.solver.system().rules() {
            if !structural_eq_metered(rule.lhs(), &residual.rule_lhs, &mut admission)?
                || !structural_eq_metered(rule.rhs(), &residual.rule_rhs, &mut admission)?
            {
                continue;
            }
            let rule_id = match RuleId::from_rule_metered(rule, &mut admission) {
                Ok(rule_id) => rule_id,
                Err(error) => {
                    let error = RelationError::Core(error);
                    if matches!(
                        error,
                        RelationError::Core(RewriteError::RelationLimitExceeded {
                            resource: "operations",
                            ..
                        })
                    ) {
                        return Err(error);
                    }
                    last_error = Some(error);
                    continue;
                }
            };
            if rule_id != residual.rule_id {
                continue;
            }
            let clause =
                match BackwardClause::compile_with_id_metered(rule, rule_id, &mut admission) {
                    Ok(clause) => clause,
                    Err(error) => {
                        let error = RelationError::Core(error);
                        if matches!(
                            error,
                            RelationError::Core(RewriteError::RelationLimitExceeded {
                                resource: "operations",
                                ..
                            })
                        ) {
                            return Err(error);
                        }
                        last_error = Some(error);
                        continue;
                    }
                };
            if !literal_strings_eq_metered(
                clause.erased_variables(),
                &residual.erased_schema,
                &mut admission,
            )? {
                last_error = Some(mismatch("erased schema does not match the fired rule"));
                continue;
            }
            match residual.replay_with_admitted_metadata(
                rule,
                &clause,
                target,
                subterm,
                ReplayShapes {
                    target: TermShape { nodes, depth },
                    erased_nodes: offset,
                },
                &mut admission,
            ) {
                Ok(reconstructed) => {
                    source = Some(reconstructed);
                    break;
                }
                Err(error) => {
                    let error = RelationError::Core(error);
                    if matches!(
                        error,
                        RelationError::Core(RewriteError::RelationLimitExceeded {
                            resource: "operations",
                            ..
                        })
                    ) {
                        return Err(error);
                    }
                    last_error = Some(error);
                }
            }
        }
        let source = match source {
            Some(source) => source,
            None => {
                return Err(
                    last_error.unwrap_or_else(|| mismatch("rule identity not present in system"))
                )
            }
        };

        // 4. Encoding under one shared free namespace for both sides.
        let mut resources = SmtResources::new(config);
        let encoded = encode_query(self.solver.signature(), &source, target, &mut resources)?;

        // Rule IR is also prepared outside the process-global boundary.
        let mut encoded_rules = Vec::new();
        let mut rule_nodes = 0usize;
        for rule in self.solver.system().rules() {
            let mut rule_resources = SmtResources::new(config);
            encoded_rules.push(encode_rule(
                self.solver.signature(),
                rule,
                &mut rule_resources,
            )?);
            rule_nodes = rule_nodes.saturating_add(rule_resources.term_nodes());
        }

        // 5. Identity digests; the residual identity is core's own digest.
        let bindings = RoundTripBindings {
            signature: self.signature_hash,
            system: self.system_hash,
            config: self.config_hash,
            profile: self.profile_hash,
            residual: residual.digest_metered(&mut admission)?,
        };
        Ok(RoundTripPreparation {
            encoded,
            encoded_rules,
            rule_nodes,
            bindings,
            erased_bindings,
            position_depth,
        })
    }

    /// Validate the boundary and solve an already prepared round trip.
    fn solve_round_trip(
        &self,
        preparation: RoundTripPreparation,
    ) -> Result<RoundTripCertificate, RelationError> {
        let RoundTripPreparation {
            encoded,
            encoded_rules,
            rule_nodes,
            bindings,
            erased_bindings,
            position_depth,
        } = preparation;
        let config = self.solver.config();

        // 6. Boundary, then solve `axioms AND source != target`.
        enforce_process_global_boundary()?;

        let context = SolverProfile::context();
        z3::with_z3_config(&context, move || {
            let signature = self.solver.signature();
            let sort = term_sort(signature);
            let mut declarations: BTreeMap<usize, FuncDecl> = BTreeMap::new();
            let solver = Tactic::new(SolverProfile::TACTIC).solver();
            solver.set_params(&SolverProfile::parameters(config.timeout_ms()));

            for encoded_rule in &encoded_rules {
                solver.assert(build_axiom(
                    encoded_rule,
                    signature,
                    &sort,
                    &mut declarations,
                ));
            }

            let built = build_query(&encoded, signature, &mut declarations);
            solver.assert(built.lhs.ne(built.rhs.clone()));

            // Exhaustive: no wildcard arm.
            let evidence = match solver.check() {
                SatResult::Unsat => RoundTripEvidence::Proved,
                SatResult::Sat => RoundTripEvidence::Refuted(summarize(&solver, &built)?),
                SatResult::Unknown => RoundTripEvidence::Unknown(classify_unknown_reason(
                    solver.get_reason_unknown().as_deref(),
                )),
            };

            let rules = self.solver.system().rules().len();
            let observation = RoundTripObservation {
                term_nodes: rule_nodes.saturating_add(encoded.node_count()),
                free_variables: encoded.free_variables().len(),
                rules,
                assertions: rules.saturating_add(1),
                erased_bindings,
                position_depth,
            };

            Ok(RoundTripCertificate::issue(
                evidence,
                SolverIdentity::fixed(),
                bindings,
                observation,
            ))
        })
    }

    /// Admit normalized residuals, lower them, and hash the relation without
    /// touching the process-global boundary.
    fn prepare_constraint_obligation(
        &self,
        residuals: &[TermConstraint],
        existentials: &[LogicVar],
        existential_index: &ExistentialIndex,
        admission: &mut RelationResources,
    ) -> Result<ConstraintObligation, RelationError> {
        // Admit the normalized shapes and reserve all preprocessing before
        // local hashes, incidence construction, or candidate node counts.
        let mut normalized_nodes = 0usize;
        let mut offset = 0usize;
        for residual in residuals {
            let (left, right) = match residual {
                TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => {
                    (left, right)
                }
            };
            for side in [left, right] {
                let (nodes, _) = shape(side, admission, offset)?;
                normalized_nodes = normalized_nodes.saturating_add(nodes);
                offset = offset.saturating_add(nodes);
            }
        }
        admission.record_operations(
            normalized_nodes
                .saturating_add(residuals.len())
                .saturating_add(existentials.len()),
        )?;

        let residuals = canonical_residual_refs(residuals, true, admission)?;
        let config = self.solver.config();
        let rules = self.solver.system().rules().len();
        let assertions = rules.saturating_add(residuals.len());
        if assertions > config.max_assertions() {
            return Err(RelationError::Smt(SmtError::LimitExceeded {
                resource: "smt assertions",
                limit: config.max_assertions(),
            }));
        }

        let mut resources = SmtResources::new(config);
        let encoded = encode_constraints_with_index(
            self.solver.signature(),
            &residuals,
            existentials,
            existential_index,
            &mut resources,
        )?;
        let relation = relation_hash_with_index(
            &residuals,
            existentials,
            existential_index,
            normalized_nodes,
            true,
            admission,
        )?;
        let bindings = ConstraintBindings {
            signature: self.signature_hash,
            system: self.system_hash,
            config: self.config_hash,
            profile: self.profile_hash,
            relation,
        };
        let mut encoded_rules = Vec::new();
        let mut rule_nodes = 0usize;
        for rule in self.solver.system().rules() {
            let mut rule_resources = SmtResources::new(config);
            encoded_rules.push(encode_rule(
                self.solver.signature(),
                rule,
                &mut rule_resources,
            )?);
            rule_nodes = rule_nodes.saturating_add(rule_resources.term_nodes());
        }
        Ok(ConstraintObligation {
            encoded,
            encoded_rules,
            rule_nodes,
            bindings,
            assertions,
            rules,
        })
    }

    /// Validate the boundary and solve an already prepared obligation.
    fn solve_constraint_obligation(
        &self,
        obligation: ConstraintObligation,
    ) -> Result<ConstraintCertificate, RelationError> {
        let ConstraintObligation {
            encoded,
            encoded_rules,
            rule_nodes,
            bindings,
            assertions,
            rules,
        } = obligation;
        let config = self.solver.config();
        enforce_process_global_boundary()?;

        let context = SolverProfile::context();
        z3::with_z3_config(&context, move || {
            let signature = self.solver.signature();
            let sort = term_sort(signature);
            let mut declarations: BTreeMap<usize, FuncDecl> = BTreeMap::new();
            let solver = Tactic::new(SolverProfile::TACTIC).solver();
            solver.set_params(&SolverProfile::parameters(config.timeout_ms()));

            for encoded_rule in &encoded_rules {
                solver.assert(build_axiom(
                    encoded_rule,
                    signature,
                    &sort,
                    &mut declarations,
                ));
            }

            let mut pairs: Vec<(Dynamic, Dynamic)> = Vec::new();
            for (index, (left, right)) in encoded.sides().iter().enumerate() {
                let left_value = build_side(left, signature, &sort, &mut declarations);
                let right_value = build_side(right, signature, &sort, &mut declarations);
                let assertion = if encoded.disequalities()[index] {
                    left_value.ne(right_value.clone())
                } else {
                    left_value.eq(right_value.clone())
                };
                solver.assert(assertion);
                pairs.push((left_value, right_value));
            }

            let free_values: Vec<Dynamic> = (0..encoded.variable_count())
                .map(|index| term_constant(index, &sort))
                .collect();
            // Exhaustive: no wildcard arm.
            let evidence = match solver.check() {
                SatResult::Sat => ConstraintEvidence::Satisfiable(summarize_witness(
                    &solver,
                    &encoded,
                    &pairs,
                    &free_values,
                )?),
                SatResult::Unsat => ConstraintEvidence::Refuted,
                SatResult::Unknown => ConstraintEvidence::Unknown(classify_unknown_reason(
                    solver.get_reason_unknown().as_deref(),
                )),
            };

            let observation = ConstraintObservation {
                term_nodes: rule_nodes.saturating_add(encoded.node_count()),
                variables: encoded.variable_count(),
                existentials: encoded.existentials().len(),
                rules,
                residuals: encoded.len(),
                assertions,
            };

            Ok(ConstraintCertificate::issue(
                ConstraintVerdict::Solver(evidence),
                Some(SolverIdentity::fixed()),
                bindings,
                observation,
            ))
        })
    }
}

/// A core residual mismatch, using core's own message vocabulary.
fn mismatch(message: &str) -> RelationError {
    RelationError::Core(RewriteError::ResidualMismatch {
        message: String::from(message),
    })
}

/// Iterative shape walk over one borrowed term.
///
/// Charges one operation per visited node and enforces the per-term node and
/// depth ceilings as it goes, so an oversized term is abandoned at the
/// ceiling instead of being walked (or queued) to the end first.
fn shape(
    term: &Term,
    resources: &mut RelationResources,
    offset: usize,
) -> Result<(usize, usize), RelationError> {
    let mut nodes = 0usize;
    let mut max_depth = 1usize;
    let mut worklist: Vec<(&Term, usize)> = Vec::from([(term, 1)]);
    while let Some((current, depth)) = worklist.pop() {
        let name = match current {
            Term::Var(name) => name.as_str(),
            Term::Sym(name, _) => name.as_str(),
        };
        if name.len() > Signature::MAX_IDENTIFIER_BYTES {
            return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                node: offset.saturating_add(nodes),
                value: name.len(),
                limit: Signature::MAX_IDENTIFIER_BYTES,
            }));
        }
        resources
            .record_operations(1)
            .map_err(RelationError::Core)?;
        nodes = nodes.saturating_add(1);
        max_depth = max_depth.max(depth);
        resources
            .record_term(nodes, max_depth)
            .map_err(RelationError::Core)?;
        if let Term::Sym(_, args) = current {
            let pending = nodes
                .saturating_add(worklist.len())
                .saturating_add(args.len());
            if pending > resources.max_term_nodes() {
                return Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                    resource: "term nodes",
                    limit: resources.max_term_nodes(),
                }));
            }
            let queued = worklist.len().saturating_add(args.len());
            if queued > resources.remaining_operations() {
                return Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                    resource: "operations",
                    limit: resources.max_operations(),
                }));
            }
            for argument in args.iter().rev() {
                worklist.push((argument, depth.saturating_add(1)));
            }
        }
    }
    Ok((nodes, max_depth))
}

/// Build one encoded constraint side's Z3 AST.
///
/// The encoder admitted every ordinal, arity, and variable index against
/// this signature, so indexing cannot fail. Descendants are consumed in
/// reverse preorder, exactly as the query builder does.
fn build_side(
    side: &EncodedConstraintSide,
    signature: &Signature,
    sort: &Sort,
    declarations: &mut BTreeMap<usize, FuncDecl>,
) -> Dynamic {
    let mut values: Vec<Dynamic> = Vec::new();
    for node in side.descendants.iter().rev() {
        match node {
            ConstraintNode::Var { index } => values.push(term_constant(*index, sort)),
            ConstraintNode::App { ordinal, arity } => {
                let mut arguments = values.split_off(values.len().saturating_sub(*arity));
                arguments.reverse();
                values.push(apply(
                    *ordinal,
                    *arity,
                    &arguments,
                    declarations,
                    sort,
                    signature,
                ));
            }
        }
    }
    match &side.root {
        ConstraintNode::Var { index } => term_constant(*index, sort),
        ConstraintNode::App { ordinal, arity } => {
            let mut arguments = values;
            arguments.reverse();
            apply(*ordinal, *arity, &arguments, declarations, sort, signature)
        }
    }
}

/// One positional constant of the obligation's sort.
fn term_constant(index: usize, sort: &Sort) -> Dynamic {
    Dynamic::new_const(free_variable_name(index).as_str(), sort)
}

/// Apply a function, declaring it once per obligation.
fn apply(
    ordinal: usize,
    arity: usize,
    arguments: &[Dynamic],
    declarations: &mut BTreeMap<usize, FuncDecl>,
    sort: &Sort,
    signature: &Signature,
) -> Dynamic {
    let declaration = declarations.entry(ordinal).or_insert_with(|| {
        // The encoder admitted this ordinal and arity against this
        // signature, so indexing cannot fail and the name is hashed only on
        // the first application.
        let function = function_name(&signature.symbols()[ordinal]);
        let domain: Vec<&Sort> = core::iter::repeat_n(sort, arity).collect();
        FuncDecl::new(function.as_str(), &domain, sort)
    });
    let references: Vec<&dyn Ast> = arguments
        .iter()
        .map(|argument| argument as &dyn Ast)
        .collect();
    declaration.apply(&references)
}

/// Reduce one admitted model to counts.
///
/// Every residual is checked against the completing model first, then only
/// free-variable values are classified by first-occurrence equality. The scan
/// is O(n^2) model evaluations with `n` bounded by the validated variable
/// ceiling. No Z3 text leaves this function.
fn summarize_witness(
    solver: &Solver,
    encoded: &EncodedConstraints,
    pairs: &[(Dynamic, Dynamic)],
    free_values: &[Dynamic],
) -> Result<SatisfiabilitySummary, SmtError> {
    let unavailable = SmtError::Backend {
        kind: BackendFailureKind::ModelUnavailable,
    };
    let Some(model) = solver.get_model() else {
        return Err(unavailable);
    };
    for (index, (left, right)) in pairs.iter().enumerate() {
        let asserted = if encoded.disequalities()[index] {
            left.ne(right.clone())
        } else {
            left.eq(right.clone())
        };
        let realized = model
            .eval(&asserted, true)
            .and_then(|value| value.as_bool());
        if !matches!(realized, Some(true)) {
            return Err(unavailable);
        }
    }
    let mut representatives: Vec<Dynamic> = Vec::new();
    for value in free_values {
        let Some(value) = model.eval(value, true) else {
            return Err(unavailable);
        };
        let mut seen = false;
        for representative in &representatives {
            let comparison = model
                .eval(&representative.eq(value.clone()), true)
                .and_then(|equality| equality.as_bool());
            if matches!(comparison, Some(true)) {
                seen = true;
                break;
            }
        }
        if !seen {
            representatives.push(value);
        }
    }
    Ok(SatisfiabilitySummary::new(
        encoded.variable_count(),
        representatives.len(),
        encoded.existentials().len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relation::RankedSymbol;
    use crate::reversible::literal_term_digest;

    fn set(constraints: Vec<TermConstraint>) -> ConstraintSet {
        let mut set = ConstraintSet::new();
        for constraint in constraints {
            set.insert(constraint);
        }
        set
    }

    struct RestoreEuf;

    impl Drop for RestoreEuf {
        fn drop(&mut self) {
            z3::set_global_param("sat.euf", "false");
        }
    }

    #[test]
    fn fixed_candidate_size_is_final_payload_only() {
        let rows = [
            TermConstraint::NotEqual(Term::var("X"), Term::constant("a")),
            TermConstraint::NotEqual(Term::var("X"), Term::constant("b")),
        ];
        let refs: Vec<&TermConstraint> = rows.iter().collect();
        assert_eq!(fixed_constraint_emission_len(&refs), 36);
    }

    #[test]
    fn fixed_candidate_ledger_counts_writes_and_one_comparison() {
        let rows = [
            TermConstraint::NotEqual(Term::var("X"), Term::constant("a")),
            TermConstraint::NotEqual(Term::var("X"), Term::constant("b")),
        ];
        let refs: Vec<&TermConstraint> = rows.iter().collect();
        let holes = BTreeMap::new();
        let variables = BTreeMap::from([("X", 0)]);
        let mut resources = RelationResources::new(&RelationLimits::default());
        let encoded = encode_constraint_set_fixed(&refs, &holes, &variables, true, &mut resources)
            .expect("fixed candidate");
        assert_eq!(encoded.len(), 36);
        assert_eq!(resources.operations(), 139);
    }

    #[test]
    fn core_verdicts_never_reach_the_process_global_boundary() {
        // Crate-internal: Z3_BOUNDARY and the solver globals are reachable
        // here, which an integration test cannot do. The boundary is held
        // for the whole test, so the live obligation is driven through the
        // locked entry point.
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let signature = Signature::new(Vec::from([
            RankedSymbol::new("a", 0),
            RankedSymbol::new("b", 0),
        ]))
        .expect("valid signature");
        let validator =
            Z3RelationValidator::new(signature, TermSystem::default(), SmtConfig::default())
                .expect("valid validator");

        let (core, drifted) = {
            let _guard = Z3_BOUNDARY.lock().expect("global test lock");
            let _restore = RestoreEuf;
            z3::set_global_param("sat.euf", "true");
            let core = validator.check_constraints_locked(
                &set(Vec::from([
                    TermConstraint::Equal(Term::constant("a"), Term::constant("b")),
                    TermConstraint::NotEqual(Term::constant("a"), Term::constant("b")),
                ])),
                &[],
                &RelationLimits::default(),
            );
            let drifted = validator.check_constraints_locked(
                &set(Vec::from([TermConstraint::NotEqual(
                    Term::var("X"),
                    Term::constant("a"),
                )])),
                &[],
                &RelationLimits::default(),
            );
            z3::set_global_param("sat.euf", "false");
            (core, drifted)
        };
        let core = core.expect("core verdict");
        assert!(core.is_core_unsatisfiable());
        assert_eq!(core.solver(), None);

        assert_eq!(
            drifted.expect_err("drifted globals are a typed rejection"),
            RelationError::Smt(SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            })
        );
    }

    #[test]
    fn core_verdicts_do_not_wait_for_the_solver_boundary() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let signature =
            Signature::new(Vec::from([RankedSymbol::new("a", 0)])).expect("valid signature");
        let validator =
            Z3RelationValidator::new(signature, TermSystem::default(), SmtConfig::default())
                .expect("valid validator");
        let constraints = set(Vec::from([TermConstraint::NotEqual(
            Term::var("X"),
            Term::var("X"),
        )]));
        let guard = Z3_BOUNDARY.lock().expect("global test lock");
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = validator.check_constraints(&constraints, &[], &RelationLimits::default());
            sender.send(result).expect("send core result");
        });
        let received = receiver.recv_timeout(std::time::Duration::from_millis(200));
        drop(guard);
        handle.join().expect("core thread joins");
        let certificate = received
            .expect("core normalization must not wait for the solver mutex")
            .expect("core verdict");
        assert!(certificate.is_core_unsatisfiable());
        assert_eq!(certificate.solver(), None);
    }

    #[test]
    fn round_trip_admission_does_not_wait_for_the_solver_boundary() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let signature = Signature::new(Vec::from([
            RankedSymbol::new("a", 0),
            RankedSymbol::new("b", 0),
        ]))
        .expect("valid signature");
        let rule =
            crate::trs::Rule::new(Term::constant("a"), Term::constant("b")).expect("checked rule");
        let validator = Z3RelationValidator::new(
            signature,
            TermSystem::new(vec![rule.clone()]),
            SmtConfig::default(),
        )
        .expect("valid validator");
        let residual = RewriteResidual {
            rule_id: RuleId::from_rule(&rule),
            position: (0..65).fold(crate::rewritable::Path::root(), |path, _| path.child(0)),
            rule_lhs: rule.lhs().clone(),
            rule_rhs: rule.rhs().clone(),
            erased_schema: Vec::new(),
            erased_bindings: Vec::new(),
            source_hash: literal_term_digest(rule.lhs()),
            target_hash: literal_term_digest(rule.rhs()),
        };
        let guard = Z3_BOUNDARY.lock().expect("global test lock");
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = validator.check_round_trip(
                &residual,
                &Term::constant("b"),
                &RelationLimits::default(),
            );
            sender.send(result).expect("send admission result");
        });
        let received = receiver.recv_timeout(std::time::Duration::from_millis(200));
        drop(guard);
        handle.join().expect("round-trip thread joins");
        assert_eq!(
            received
                .expect("position admission must not wait for the solver mutex")
                .expect_err("deep position"),
            RelationError::PositionTooDeep {
                value: 65,
                limit: RelationLimits::MAX_TERM_DEPTH,
            }
        );
    }

    #[test]
    fn constraint_hashing_does_not_wait_for_the_solver_boundary() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let signature =
            Signature::new(Vec::from([RankedSymbol::new("a", 0)])).expect("valid signature");
        let validator =
            Z3RelationValidator::new(signature, TermSystem::default(), SmtConfig::default())
                .expect("valid validator");
        let constraints = set(Vec::from([
            TermConstraint::NotEqual(Term::var("X0"), Term::var("X1")),
            TermConstraint::NotEqual(Term::var("X1"), Term::var("X2")),
            TermConstraint::NotEqual(Term::var("X2"), Term::var("X3")),
            TermConstraint::NotEqual(Term::var("X3"), Term::var("X0")),
        ]));
        let limits = RelationLimits::new(4_096, 64, 16, 106).expect("106 operations");
        let guard = Z3_BOUNDARY.lock().expect("global test lock");
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = validator.check_constraints(&constraints, &[], &limits);
            sender.send(result).expect("send constraint result");
        });
        let received = receiver.recv_timeout(std::time::Duration::from_millis(200));
        drop(guard);
        handle.join().expect("constraint thread joins");
        assert!(matches!(
            received.expect("constraint hashing must not wait for the solver mutex"),
            Err(RelationError::Core(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            }))
        ));
    }
}
