// SPDX-License-Identifier: MIT OR Apache-2.0

//! Content-addressed names, the pure encoding IR, and Z3 construction.
//!
//! Encoding is a validating, metered pass over caller terms: it charges one
//! node before inspecting the node, refuses undeclared symbols and wrong
//! arities, and interns variables into a per-obligation namespace in first
//! structural occurrence (preorder) order. Names that reach Z3 are never
//! caller text: sorts and functions are digest-derived, and variables are
//! positional (`v<i>` free, `b<i>` axiom-bound), so an axiom can never
//! capture a free variable.
//!
//! The IR is pure data — no Z3 object exists until [`build_query`] or
//! [`build_axiom`] runs on the solving thread. Every application node is
//! self-describing (content-addressed function name plus arity), so Z3
//! construction needs no fallible lookup and cannot panic on data the
//! encoder has already validated.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use z3::ast::{Ast, Bool, Dynamic};
use z3::{FuncDecl, Sort, Symbol};

use crate::relation::{RankedSymbol, Sha256Digest};
use crate::trs::{Rule, Term, Variable};

use super::config::{push_text, SmtResources};
use super::signature::Signature;
use super::SmtError;

/// Frame label for the per-symbol digest.
const SYMBOL_FRAME: &str = "amari.smt.symbol/v1";
/// Frame label for the uninterpreted-sort digest.
const SORT_FRAME: &str = "amari.smt.sort/v1";

/// Hard ceiling on encoded term depth.
pub const MAX_TERM_DEPTH: usize = 64;

/// A validated, ASCII-only, content-addressed identifier.
///
/// Constructible only through the functions in this module, so every
/// identifier emitted into Z3 is either digest-derived or positional.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalName(String);

impl CanonicalName {
    /// Wrap an already-canonical identifier.
    fn new(text: String) -> Self {
        Self(text)
    }

    /// Borrow the identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CanonicalName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The uninterpreted sort name: `T_<64 lowercase hex>`.
pub fn term_sort_name(signature: &Signature) -> CanonicalName {
    let digest = Sha256Digest::framed(SORT_FRAME, signature.digest().as_bytes());
    prefixed('T', &digest)
}

/// The function name for one ranked symbol: `f_<64 lowercase hex>`.
///
/// Content-addressed over `(name, arity)` alone, so the name is stable per
/// symbol and distinct per distinct ranked symbol, independent of any
/// signature.
pub fn function_name(symbol: &RankedSymbol) -> CanonicalName {
    symbol_name(symbol.name(), symbol.arity())
}

/// The positional free-variable identifier `v<index>`.
pub fn free_variable_name(index: usize) -> CanonicalName {
    positional('v', index)
}

/// The positional axiom-bound identifier `b<index>`.
pub fn bound_variable_name(index: usize) -> CanonicalName {
    positional('b', index)
}

/// Caller variable names in first structural occurrence (preorder) order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variables {
    names: Vec<Variable>,
}

impl Variables {
    /// An empty namespace.
    fn fresh() -> Self {
        Self { names: Vec::new() }
    }

    /// Caller names, in first occurrence order.
    pub fn names(&self) -> &[Variable] {
        &self.names
    }

    /// Number of distinct variables.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// True when no variable has been interned.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Positional index of a caller variable, if it occurs.
    pub fn index_of(&self, variable: &Variable) -> Option<usize> {
        self.names.iter().position(|known| known == variable)
    }

    /// Reserve or look up a positional index, charging a new variable.
    fn intern(
        &mut self,
        variable: &Variable,
        resources: &mut SmtResources,
    ) -> Result<usize, SmtError> {
        if let Some(index) = self.index_of(variable) {
            return Ok(index);
        }
        resources.record_variable()?;
        let index = self.names.len();
        self.names.push(variable.clone());
        Ok(index)
    }
}

/// One preorder node of an encoded term.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    /// A variable occurrence: its positional index and emitted name.
    Var {
        /// Positional index in the obligation's namespace.
        index: usize,
        /// The emitted `v<i>` or `b<i>` identifier.
        name: CanonicalName,
    },
    /// A symbol application.
    App {
        /// Canonical signature ordinal.
        ordinal: usize,
        /// The content-addressed function name.
        function: CanonicalName,
        /// Applied arity.
        arity: usize,
    },
}

/// A validated, symbol-checked term: its root, its preorder descendants,
/// and its depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedTerm {
    root: Node,
    descendants: Vec<Node>,
    depth: usize,
}

impl EncodedTerm {
    /// Application nodes plus variable occurrences.
    pub fn node_count(&self) -> usize {
        self.descendants.len().saturating_add(1)
    }

    /// Structural depth: a variable or constant is depth 1.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Application ordinals, in preorder.
    pub fn symbol_ordinals(&self) -> Vec<usize> {
        self.nodes()
            .filter_map(|node| match node {
                Node::App { ordinal, .. } => Some(*ordinal),
                Node::Var { .. } => None,
            })
            .collect()
    }

    /// Variable identities, one entry per preorder occurrence.
    pub fn variable_indices(&self) -> Vec<usize> {
        self.nodes()
            .filter_map(|node| match node {
                Node::Var { index, .. } => Some(*index),
                Node::App { .. } => None,
            })
            .collect()
    }

    /// The root followed by every descendant, in preorder.
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        core::iter::once(&self.root).chain(self.descendants.iter())
    }
}

/// One ground disequality obligation over a shared free namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedQuery {
    lhs: EncodedTerm,
    rhs: EncodedTerm,
    free_variables: Variables,
}

impl EncodedQuery {
    /// The left side.
    pub fn lhs(&self) -> &EncodedTerm {
        &self.lhs
    }

    /// The right side.
    pub fn rhs(&self) -> &EncodedTerm {
        &self.rhs
    }

    /// The shared free-variable namespace.
    pub fn free_variables(&self) -> &Variables {
        &self.free_variables
    }

    /// Nodes in both sides.
    pub fn node_count(&self) -> usize {
        self.lhs.node_count().saturating_add(self.rhs.node_count())
    }
}

/// One universally quantified equation over its own bound namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedRule {
    lhs: EncodedTerm,
    rhs: EncodedTerm,
    bound_variables: Variables,
}

impl EncodedRule {
    /// The left side.
    pub fn lhs(&self) -> &EncodedTerm {
        &self.lhs
    }

    /// The right side.
    pub fn rhs(&self) -> &EncodedTerm {
        &self.rhs
    }

    /// The axiom's bound variables, in first-occurrence order.
    pub fn bound_variables(&self) -> &Variables {
        &self.bound_variables
    }
}

/// Validate and encode both sides under ONE free-variable namespace.
pub fn encode_query(
    signature: &Signature,
    lhs: &Term,
    rhs: &Term,
    resources: &mut SmtResources,
) -> Result<EncodedQuery, SmtError> {
    let mut free_variables = Variables::fresh();
    let encoded_lhs = encode_term(
        signature,
        lhs,
        Namespace::Free,
        &mut free_variables,
        resources,
    )?;
    let encoded_rhs = encode_term(
        signature,
        rhs,
        Namespace::Free,
        &mut free_variables,
        resources,
    )?;
    Ok(EncodedQuery {
        lhs: encoded_lhs,
        rhs: encoded_rhs,
        free_variables,
    })
}

/// Validate and encode one rule under its OWN bound namespace.
pub fn encode_rule(
    signature: &Signature,
    rule: &Rule,
    resources: &mut SmtResources,
) -> Result<EncodedRule, SmtError> {
    let mut bound_variables = Variables::fresh();
    let encoded_lhs = encode_term(
        signature,
        rule.lhs(),
        Namespace::Bound,
        &mut bound_variables,
        resources,
    )?;
    let lhs_variables = bound_variables.len();
    let encoded_rhs = encode_term(
        signature,
        rule.rhs(),
        Namespace::Bound,
        &mut bound_variables,
        resources,
    )?;
    if bound_variables.len() != lhs_variables {
        return Err(SmtError::UnboundRuleVariable {
            ordinal: lhs_variables,
        });
    }
    Ok(EncodedRule {
        lhs: encoded_lhs,
        rhs: encoded_rhs,
        bound_variables,
    })
}

/// The uninterpreted sort for this signature.
pub(crate) fn term_sort(signature: &Signature) -> Sort {
    Sort::uninterpreted(Symbol::from(term_sort_name(signature).as_str()))
}

/// The Z3 views of one encoded query.
pub(crate) struct BuiltQuery {
    /// The left side.
    pub(crate) lhs: Dynamic,
    /// The right side.
    pub(crate) rhs: Dynamic,
    /// The free variables, in positional order, for model evaluation.
    pub(crate) variables: Vec<Dynamic>,
}

/// Build the query ASTs on the solving thread.
pub(crate) fn build_query(encoded: &EncodedQuery, signature: &Signature) -> BuiltQuery {
    let sort = term_sort(signature);
    let mut declarations = BTreeMap::new();
    let lhs = build_term(encoded.lhs(), &mut declarations, &sort);
    let rhs = build_term(encoded.rhs(), &mut declarations, &sort);
    let variables = encoded
        .free_variables()
        .names()
        .iter()
        .enumerate()
        .map(|(index, _)| term_constant(&free_variable_name(index), &sort))
        .collect();
    BuiltQuery {
        lhs,
        rhs,
        variables,
    }
}

/// Build one axiom `forall b0..bk. lhs = rhs` on the solving thread.
///
/// The obligation's sort is supplied by the caller so every axiom and the
/// query share one sort; the encoder has already baked each application's
/// content-addressed function name and arity into the IR.
pub(crate) fn build_axiom(encoded: &EncodedRule, sort: &Sort) -> Bool {
    let mut declarations = BTreeMap::new();
    let lhs = build_term(encoded.lhs(), &mut declarations, sort);
    let rhs = build_term(encoded.rhs(), &mut declarations, sort);
    let bound: Vec<Dynamic> = encoded
        .bound_variables()
        .names()
        .iter()
        .enumerate()
        .map(|(index, _)| term_constant(&bound_variable_name(index), sort))
        .collect();
    let bounds: Vec<&dyn Ast> = bound.iter().map(|node| node as &dyn Ast).collect();
    z3::ast::forall_const(&bounds, &[], &lhs.eq(rhs))
}

/// Which positional namespace a term's variables belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Namespace {
    /// Free variables of a query: `v<i>`.
    Free,
    /// Axiom-bound variables of a rule: `b<i>`.
    Bound,
}

impl Namespace {
    /// The positional identifier for one index.
    fn name(self, index: usize) -> CanonicalName {
        match self {
            Self::Free => free_variable_name(index),
            Self::Bound => bound_variable_name(index),
        }
    }
}

/// A node validated without allocating a native name or encoded IR.
enum InspectedNode<'a> {
    Var {
        index: usize,
    },
    App {
        ordinal: usize,
        arity: usize,
        name: &'a str,
    },
}

/// Metered, iterative, preorder encoding of one term.
///
/// The traversal uses an explicit worklist and pushes children in reverse,
/// so pop order is preorder and depth never depends on the call stack.
fn encode_term(
    signature: &Signature,
    term: &Term,
    namespace: Namespace,
    variables: &mut Variables,
    resources: &mut SmtResources,
) -> Result<EncodedTerm, SmtError> {
    let mut descendants: Vec<Node> = Vec::new();
    let mut worklist: Vec<(&Term, usize)> = Vec::new();
    let mut max_depth = 1usize;

    // The root is charged and inspected first. Pending children are admitted
    // before any native name, encoded node, or queue entry is materialized.
    resources.record_term_node()?;
    let (inspected, children) = inspect(signature, term, variables, resources, 0)?;
    resources.ensure_term_nodes(children.map_or(0, <[Term]>::len))?;
    let root = materialize(inspected, namespace);
    schedule(&mut worklist, children, 2);

    while let Some((current, depth)) = worklist.pop() {
        // Charge one node BEFORE inspecting it.
        resources.record_term_node()?;
        if depth > MAX_TERM_DEPTH {
            return Err(SmtError::LimitExceeded {
                resource: "smt term depth",
                limit: MAX_TERM_DEPTH,
            });
        }
        max_depth = max_depth.max(depth);
        let node_index = descendants.len().saturating_add(1);
        let (inspected, children) = inspect(signature, current, variables, resources, node_index)?;
        resources.ensure_term_nodes(children.map_or(0, <[Term]>::len))?;
        descendants.push(materialize(inspected, namespace));
        schedule(&mut worklist, children, depth.saturating_add(1));
    }

    Ok(EncodedTerm {
        root,
        descendants,
        depth: max_depth,
    })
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
    variables: &mut Variables,
    resources: &mut SmtResources,
    node: usize,
) -> Result<(InspectedNode<'a>, Option<&'a [Term]>), SmtError> {
    match term {
        Term::Var(variable) => {
            if variable.as_str().len() > Signature::MAX_IDENTIFIER_BYTES {
                return Err(SmtError::IdentifierTooLong {
                    node,
                    value: variable.as_str().len(),
                    limit: Signature::MAX_IDENTIFIER_BYTES,
                });
            }
            let index = variables.intern(variable, resources)?;
            Ok((InspectedNode::Var { index }, None))
        }
        Term::Sym(symbol, args) => {
            if symbol.as_str().len() > Signature::MAX_IDENTIFIER_BYTES {
                return Err(SmtError::IdentifierTooLong {
                    node,
                    value: symbol.as_str().len(),
                    limit: Signature::MAX_IDENTIFIER_BYTES,
                });
            }
            let Some(declared) = signature.arity_of(symbol.as_str()) else {
                return Err(SmtError::UndeclaredSymbol {
                    node,
                    arity: args.len(),
                });
            };
            if declared != args.len() {
                return Err(SmtError::ArityMismatch {
                    node,
                    declared,
                    found: args.len(),
                });
            }
            let Some(ordinal) = signature.ordinal_of(symbol.as_str(), declared) else {
                // `arity_of` and `ordinal_of` agree on an admitted
                // signature, so this arm is unreachable; it reports the
                // same typed rejection instead of panicking.
                return Err(SmtError::UndeclaredSymbol {
                    node,
                    arity: args.len(),
                });
            };
            Ok((
                InspectedNode::App {
                    ordinal,
                    arity: args.len(),
                    name: symbol.as_str(),
                },
                Some(args.as_slice()),
            ))
        }
    }
}

/// Materialize a validated node only after its pending children fit.
fn materialize(inspected: InspectedNode<'_>, namespace: Namespace) -> Node {
    match inspected {
        InspectedNode::Var { index } => Node::Var {
            index,
            name: namespace.name(index),
        },
        InspectedNode::App {
            ordinal,
            arity,
            name,
        } => Node::App {
            ordinal,
            function: symbol_name(name, arity),
            arity,
        },
    }
}

/// Build one encoded term's Z3 AST.
///
/// Descendants are evaluated in reverse preorder, so every application is
/// reached only after its own subtree is complete; each application then
/// consumes exactly its subtree from the value stack. No lookup and no
/// indexing can fail, because the encoder validated every ordinal, arity,
/// and variable index.
fn build_term(
    encoded: &EncodedTerm,
    declarations: &mut BTreeMap<CanonicalName, FuncDecl>,
    sort: &Sort,
) -> Dynamic {
    let mut values: Vec<Dynamic> = Vec::new();
    for node in encoded.descendants.iter().rev() {
        match node {
            Node::Var { name, .. } => values.push(term_constant(name, sort)),
            Node::App {
                function, arity, ..
            } => {
                let mut arguments = values.split_off(values.len().saturating_sub(*arity));
                arguments.reverse();
                values.push(apply(function, &arguments, declarations, sort));
            }
        }
    }
    match &encoded.root {
        Node::Var { name, .. } => term_constant(name, sort),
        Node::App { function, .. } => {
            let mut arguments = values;
            arguments.reverse();
            apply(function, &arguments, declarations, sort)
        }
    }
}

/// One positional constant of the obligation's sort.
fn term_constant(name: &CanonicalName, sort: &Sort) -> Dynamic {
    Dynamic::new_const(name.as_str(), sort)
}

/// Apply a function, declaring it once per obligation.
fn apply(
    function: &CanonicalName,
    arguments: &[Dynamic],
    declarations: &mut BTreeMap<CanonicalName, FuncDecl>,
    sort: &Sort,
) -> Dynamic {
    let declaration = declarations.entry(function.clone()).or_insert_with(|| {
        let domain: Vec<&Sort> = core::iter::repeat_n(sort, arguments.len()).collect();
        FuncDecl::new(function.as_str(), &domain, sort)
    });
    let references: Vec<&dyn Ast> = arguments
        .iter()
        .map(|argument| argument as &dyn Ast)
        .collect();
    declaration.apply(&references)
}

/// `f_<hex>` for a symbol name and arity.
fn symbol_name(name: &str, arity: usize) -> CanonicalName {
    let mut payload = Vec::new();
    push_text(&mut payload, name);
    payload.extend_from_slice(&(arity as u64).to_le_bytes());
    prefixed('f', &Sha256Digest::framed(SYMBOL_FRAME, &payload))
}

/// `v<index>` or `b<index>`.
fn positional(prefix: char, index: usize) -> CanonicalName {
    let mut text = String::new();
    text.push(prefix);
    text.push_str(&index.to_string());
    CanonicalName::new(text)
}

/// `<prefix>_<hex>` for a digest.
fn prefixed(prefix: char, digest: &Sha256Digest) -> CanonicalName {
    let mut text = String::new();
    text.push(prefix);
    text.push('_');
    text.push_str(&digest.to_hex());
    CanonicalName::new(text)
}
