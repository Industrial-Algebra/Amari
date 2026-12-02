//! Substitutions for first-order terms.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
};

use alloc::vec::Vec;

use super::{Term, Variable};

/// A variable-to-term substitution.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct Substitution {
    map: BTreeMap<Variable, Term>,
}

impl Substitution {
    /// Create an empty substitution.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a binding, returning the updated substitution.
    pub fn with(mut self, variable: impl Into<Variable>, term: Term) -> Self {
        self.insert(variable, term);
        self
    }

    /// Insert or replace a binding.
    pub fn insert(&mut self, variable: impl Into<Variable>, term: Term) -> Option<Term> {
        self.map.insert(variable.into(), term)
    }

    /// Borrow a binding by variable.
    pub fn get(&self, variable: &str) -> Option<&Term> {
        self.map.get(&Variable::new(String::from(variable)))
    }

    /// Borrow a binding by typed variable.
    pub fn get_var(&self, variable: &Variable) -> Option<&Term> {
        self.map.get(variable)
    }

    /// Iterate bindings.
    pub fn iter(&self) -> impl Iterator<Item = (&Variable, &Term)> {
        self.map.iter()
    }

    /// Borrow a binding by typed variable after charging a bounded lookup.
    pub(crate) fn get_var_metered(
        &self,
        variable: &Variable,
        resources: &mut crate::relation::RelationResources,
    ) -> crate::error::RewriteResult<Option<&Term>> {
        let comparisons = self.map.len().max(1);
        resources.record_operations(variable.as_str().len().max(1).saturating_mul(comparisons))?;
        Ok(self.map.get(variable))
    }

    /// Insert or replace a binding after charging a bounded map operation.
    pub(crate) fn insert_metered(
        &mut self,
        variable: impl Into<Variable>,
        term: Term,
        resources: &mut crate::relation::RelationResources,
    ) -> crate::error::RewriteResult<Option<Term>> {
        let variable = variable.into();
        let comparisons = self.map.len().max(1);
        resources.record_operations(variable.as_str().len().max(1).saturating_mul(comparisons))?;
        Ok(self.map.insert(variable, term))
    }

    /// Apply a MATCHER substitution with metered lookup access.
    pub(crate) fn apply_matcher_metered(
        &self,
        term: &Term,
        resources: &mut crate::relation::RelationResources,
    ) -> crate::error::RewriteResult<Term> {
        match term {
            Term::Var(variable) => match self.get_var_metered(variable, resources)? {
                Some(bound) => Ok(bound.clone()),
                None => Ok(term.clone()),
            },
            Term::Sym(symbol, args) => {
                let mut rebuilt = Vec::with_capacity(args.len());
                for arg in args {
                    rebuilt.push(self.apply_matcher_metered(arg, resources)?);
                }
                Ok(Term::Sym(symbol.clone(), rebuilt))
            }
        }
    }

    /// Apply this substitution recursively to `term`.
    ///
    /// Bound ranges are themselves resolved (deep application), so
    /// unifier-produced substitutions whose ranges mention bound
    /// variables still normalize fully.
    ///
    /// Cycle safety: `match_pattern` performs no occurs check, so
    /// matching terms that mention same-named variables can produce
    /// self-referential bindings (`X ↦ X` or `X ↦ f(X)`). Such
    /// bindings resolve to their fixed point: the variable is left in
    /// place at the point the cycle is detected, so application
    /// always terminates.
    pub fn apply(&self, term: &Term) -> Term {
        self.apply_guarded(term, &mut BTreeSet::new())
    }

    fn apply_guarded(&self, term: &Term, visiting: &mut BTreeSet<Variable>) -> Term {
        match term {
            Term::Var(var) => {
                if visiting.contains(var) {
                    return term.clone();
                }
                match self.map.get(var) {
                    Some(bound) => {
                        visiting.insert(var.clone());
                        let resolved = self.apply_guarded(&bound.clone(), visiting);
                        visiting.remove(var);
                        resolved
                    }
                    None => term.clone(),
                }
            }
            Term::Sym(symbol, args) => Term::Sym(
                symbol.clone(),
                args.iter()
                    .map(|arg| self.apply_guarded(arg, visiting))
                    .collect(),
            ),
        }
    }

    /// Apply a MATCHER substitution: one level, no chain resolution.
    ///
    /// Match bindings map pattern variables to verbatim term
    /// fragments; those fragments are DATA and must never be
    /// re-resolved, even when a fragment variable shares a name with
    /// a pattern variable (PR #302 round 1: deep resolution captured
    /// same-named term variables and fabricated rewrite steps).
    /// Capture-free by construction, equivalent to alpha-renaming the
    /// rule before matching but without the extra allocation. Use
    /// [`Self::apply`] for substitutions produced by unification,
    /// where chained bindings are meaningful.
    pub fn apply_matcher(&self, term: &Term) -> Term {
        match term {
            Term::Var(var) => self.map.get(var).cloned().unwrap_or_else(|| term.clone()),
            Term::Sym(symbol, args) => Term::Sym(
                symbol.clone(),
                args.iter().map(|arg| self.apply_matcher(arg)).collect(),
            ),
        }
    }

    /// Number of bindings.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True when no bindings exist.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Checked composition `self ∘ inner` (apply `inner`, then `self`).
    ///
    /// Rejects incompatible bindings for the same variable and results
    /// that would not be idempotent (a domain variable occurring in a
    /// range).
    pub fn compose(&self, inner: &Self) -> crate::error::RewriteResult<Self> {
        use crate::error::RewriteError;
        let invalid = |message: &str| RewriteError::InvalidSubstitution {
            message: String::from(message),
        };
        let mut composed = Self::new();
        for (variable, term) in &inner.map {
            let through = self.apply(term);
            if let Some(outer) = self.map.get(variable) {
                if *outer != through {
                    return Err(invalid("incompatible bindings for one variable"));
                }
            }
            composed.insert(variable.clone(), through);
        }
        for (variable, term) in &self.map {
            if !inner.map.contains_key(variable) {
                composed.insert(variable.clone(), term.clone());
            }
        }
        let non_idempotent = composed
            .map
            .values()
            .flat_map(|term| term.variables())
            .any(|range| composed.map.contains_key(&range));
        if non_idempotent {
            return Err(invalid("composition would not be idempotent"));
        }
        Ok(composed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn self_referential_bindings_resolve_to_fixed_point() {
        // X |-> X is the identity on X.
        let mut substitution = Substitution::new();
        substitution.insert(Variable::new("X"), Term::var("X"));
        assert_eq!(substitution.apply(&Term::var("X")), Term::var("X"));
        // X |-> f(X) terminates, leaving the inner X in place.
        let mut cyclic = Substitution::new();
        cyclic.insert(Variable::new("X"), Term::sym("f", vec![Term::var("X")]));
        assert_eq!(
            cyclic.apply(&Term::var("X")),
            Term::sym("f", vec![Term::var("X")])
        );
        // Chains still resolve: X |-> Y, Y |-> a gives a.
        let mut chain = Substitution::new();
        chain.insert(Variable::new("X"), Term::var("Y"));
        chain.insert(Variable::new("Y"), Term::constant("a"));
        assert_eq!(chain.apply(&Term::var("X")), Term::constant("a"));
    }
}
