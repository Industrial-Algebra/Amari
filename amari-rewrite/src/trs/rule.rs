//! Term rewrite rules.

use alloc::{collections::BTreeSet, string::String};

use crate::{RewriteError, RewriteResult};

use super::{match_pattern, Substitution, Term, Variable};

/// A first-order term rewrite rule `lhs -> rhs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    lhs: Term,
    rhs: Term,
}

impl Rule {
    /// Create a checked rule.
    ///
    /// All variables in the RHS must occur in the LHS.
    pub fn new(lhs: Term, rhs: Term) -> RewriteResult<Self> {
        let lhs_vars: BTreeSet<Variable> = lhs.variables().into_iter().collect();
        let rhs_vars = rhs.variables();
        if let Some(missing) = rhs_vars.iter().find(|var| !lhs_vars.contains(*var)) {
            return Err(RewriteError::InvalidRule {
                message: format_alloc("rhs variable ", missing.as_str(), " does not occur in lhs"),
            });
        }
        Ok(Self { lhs, rhs })
    }

    /// Create a rule without RHS variable validation.
    pub fn new_unchecked(lhs: Term, rhs: Term) -> Self {
        Self { lhs, rhs }
    }

    /// Borrow the left-hand side pattern.
    pub fn lhs(&self) -> &Term {
        &self.lhs
    }

    /// Borrow the right-hand side template.
    pub fn rhs(&self) -> &Term {
        &self.rhs
    }

    /// True when no variable occurs more than once in the LHS.
    pub fn is_left_linear(&self) -> bool {
        // Iterative explicit worklist, no path materialization: the
        // check must not recurse or allocate quadratically on
        // adversarially deep/wide patterns (PR #310 round 1).
        let mut seen = BTreeSet::new();
        let mut stack = alloc::vec::Vec::from([&self.lhs]);
        while let Some(term) = stack.pop() {
            match term {
                Term::Var(variable) => {
                    if !seen.insert(variable.clone()) {
                        return false;
                    }
                }
                Term::Sym(_, args) => stack.extend(args.iter()),
            }
        }
        true
    }

    /// Consume the rule without cloning either side. Crate-internal bounded
    /// rejection cleanup uses this to dismantle deep terms iteratively.
    #[cfg(feature = "smt")]
    pub(crate) fn into_terms(self) -> (Term, Term) {
        (self.lhs, self.rhs)
    }

    /// Match the LHS against `term`.
    pub fn matches(&self, term: &Term) -> Option<Substitution> {
        match_pattern(&self.lhs, term)
    }

    /// Apply this rule at the root of `term`.
    ///
    /// Uses one-level matcher application ([`Substitution::apply_matcher`]):
    /// the match's bindings are verbatim term fragments and are never
    /// chain-resolved, so term variables sharing a name with a rule
    /// variable are not captured.
    pub fn apply_root(&self, term: &Term) -> Option<Term> {
        let subst = self.matches(term)?;
        Some(subst.apply_matcher(&self.rhs))
    }
}

fn format_alloc(prefix: &str, value: &str, suffix: &str) -> String {
    let mut out = String::new();
    out.push_str(prefix);
    out.push_str(value);
    out.push_str(suffix);
    out
}
