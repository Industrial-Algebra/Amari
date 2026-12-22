//! Pattern matching for first-order terms.

use super::{Substitution, Term};
use crate::error::RewriteResult;
use crate::relation::digest::{literal_name_eq_metered, structural_eq_metered};
use crate::relation::RelationResources;

/// Match a pattern against a term with metered map access and comparisons.
pub(crate) fn match_pattern_metered(
    pattern: &Term,
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Option<Substitution>> {
    let mut subst = Substitution::new();
    if match_into_metered(pattern, term, &mut subst, resources)? {
        Ok(Some(subst))
    } else {
        Ok(None)
    }
}

fn match_into_metered(
    pattern: &Term,
    term: &Term,
    subst: &mut Substitution,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    match (pattern, term) {
        (Term::Var(var), _) => {
            if let Some(existing) = subst.get_var_metered(var, resources)? {
                structural_eq_metered(existing, term, resources)
            } else {
                let clone_bytes = var.as_str().len().saturating_add(
                    crate::relation::digest::measure_literal_emission(term, resources)?,
                );
                resources.record_operations(clone_bytes)?;
                subst.insert_metered(var.clone(), term.clone(), resources)?;
                Ok(true)
            }
        }
        (Term::Sym(pattern_symbol, pattern_args), Term::Sym(term_symbol, term_args)) => {
            if !literal_name_eq_metered(pattern_symbol.as_str(), term_symbol.as_str(), resources)? {
                return Ok(false);
            }
            if pattern_args.len() != term_args.len() {
                return Ok(false);
            }
            for (pattern_arg, term_arg) in pattern_args.iter().zip(term_args) {
                if !match_into_metered(pattern_arg, term_arg, subst, resources)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Match a pattern against a term, returning a consistent substitution.
///
/// Variables in `pattern` may bind to arbitrary subterms in `term`. Repeated
/// occurrences of a variable must bind to the same term.
pub fn match_pattern(pattern: &Term, term: &Term) -> Option<Substitution> {
    let mut subst = Substitution::new();
    match_into(pattern, term, &mut subst).then_some(subst)
}

/// Extend an EXISTING substitution so `pattern` matches `term`.
///
/// Unlike [`match_pattern`], which starts from an empty substitution and so
/// answers independently of every other match, this accumulates ONE
/// correspondence: a pattern variable already bound by `substitution` must
/// match the term it is already bound to, and a conflict is a plain `false`.
/// Successive calls therefore describe a single instantiation of a whole
/// recorded sequence rather than one plausible instantiation per record.
///
/// The substitution is extended in place (there is no rollback), so callers
/// treat `false` as terminal for the current sequence.
pub(crate) fn match_pattern_into(
    substitution: &mut Substitution,
    pattern: &Term,
    term: &Term,
) -> bool {
    match_into(pattern, term, substitution)
}

fn match_into(pattern: &Term, term: &Term, subst: &mut Substitution) -> bool {
    match (pattern, term) {
        (Term::Var(var), _) => match subst.get_var(var) {
            Some(existing) => existing == term,
            None => {
                subst.insert(var.clone(), term.clone());
                true
            }
        },
        (Term::Sym(pattern_symbol, pattern_args), Term::Sym(term_symbol, term_args)) => {
            pattern_symbol == term_symbol
                && pattern_args.len() == term_args.len()
                && pattern_args
                    .iter()
                    .zip(term_args)
                    .all(|(pattern_arg, term_arg)| match_into(pattern_arg, term_arg, subst))
        }
        _ => false,
    }
}
