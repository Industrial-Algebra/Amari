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

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::RewriteError;
use crate::relation::{ConstraintOutcome, ConstraintSet, LogicVar, Sha256Digest, TermConstraint};
use crate::trs::Term;

use super::certificate::{RefutationSummary, SolverIdentity, UnknownReason};
use super::config::{count_u64, push_text, SmtResources};
use super::signature::Signature;
use super::translate::MAX_TERM_DEPTH;
use super::SmtError;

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
    pub(crate) fn new(
        free_variables: usize,
        distinct_classes: usize,
        existentials: usize,
    ) -> Self {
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
/// Raw caller constraint sets are not admitted here; the bounded authority is
/// [`Z3RelationValidator::check_constraints`](crate::smt::Z3RelationValidator::check_constraints),
/// which meters the set before this digest is computed.
///
/// The residual vector is expected in the canonical order core produces
/// (normalization sorts by canonical digest and deduplicates). This function
/// does not sort, deduplicate, or normalize: doing so would make an unbounded
/// pure helper perform unbounded work. The identity therefore binds the
/// canonical set plus the declared holes and nothing about insertion order or
/// caller variable spelling.
pub fn relation_hash(residuals: &[TermConstraint], existentials: &[LogicVar]) -> Sha256Digest {
    let mut canonical = ConstraintSet::new();
    for residual in residuals {
        canonical.insert(residual.clone());
    }
    let mut payload = Vec::new();
    payload.extend_from_slice(canonical.canonical_digest().as_bytes());
    let count = u32::try_from(existentials.len()).unwrap_or(u32::MAX);
    payload.extend_from_slice(&count.to_le_bytes());
    for existential in existentials {
        payload.extend_from_slice(&existential.scope().to_le_bytes());
        payload.extend_from_slice(&existential.index().to_le_bytes());
    }
    Sha256Digest::framed(RELATION_FRAME, &payload)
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
    /// Application nodes plus variable occurrences.
    pub fn node_count(&self) -> usize {
        self.descendants.len().saturating_add(1)
    }

    /// Structural depth: a variable or constant is depth 1.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// The root followed by every descendant, in preorder.
    fn nodes(&self) -> impl Iterator<Item = &ConstraintNode> {
        core::iter::once(&self.root).chain(self.descendants.iter())
    }
}

/// Every residual disequality encoded under ONE shared free-variable
/// namespace, with the declared existentials interned first.
///
/// This is the property two independent query encodings cannot express: a
/// variable occurring in two residuals is the same free constant of the
/// obligation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedConstraints {
    pairs: Vec<(EncodedConstraintSide, EncodedConstraintSide)>,
    disequalities: Vec<bool>,
    variables: Vec<String>,
    existentials: Vec<LogicVar>,
}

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
    let mut occurred: Vec<bool> = Vec::new();
    for (ordinal, existential) in existentials.iter().enumerate() {
        if existentials[..ordinal]
            .iter()
            .any(|known| known == existential)
        {
            return Err(RelationError::DuplicateExistential { ordinal });
        }
        let spelling = existential.to_string();
        if spelling.len() > Signature::MAX_IDENTIFIER_BYTES {
            return Err(RelationError::Smt(SmtError::IdentifierTooLong {
                node: ordinal,
                value: spelling.len(),
                limit: Signature::MAX_IDENTIFIER_BYTES,
            }));
        }
        intern(&mut variables, &spelling, resources)?;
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
            &mut occurred,
            resources,
            offset,
        )?;
        offset = offset.saturating_add(left_nodes);
        let (encoded_right, right_nodes) = encode_side(
            signature,
            right,
            &mut variables,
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
    spelling: &str,
    resources: &mut SmtResources,
) -> Result<usize, RelationError> {
    if let Some(index) = variables
        .iter()
        .position(|known| known.as_str() == spelling)
    {
        return Ok(index);
    }
    resources.record_variable()?;
    let index = variables.len();
    variables.push(String::from(spelling));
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
    let (root, children) = inspect(signature, term, variables, occurred, resources, offset)?;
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
        let (node, children) =
            inspect(signature, current, variables, occurred, resources, node_index)?;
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
            let index = intern(variables, variable.as_str(), resources)?;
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
struct ConstraintBindings {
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
            ConstraintVerdict::CoreUnsatisfiable => (
                VERDICT_CORE_UNSATISFIABLE,
                EVIDENCE_NONE,
                REASON_NONE,
            ),
            ConstraintVerdict::CoreUnsupportedTheory => (
                VERDICT_CORE_UNSUPPORTED_THEORY,
                EVIDENCE_NONE,
                REASON_NONE,
            ),
            ConstraintVerdict::Solver(evidence) => (VERDICT_SOLVER, evidence_tag(evidence), reason_tag(evidence)),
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
struct RoundTripBindings {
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
