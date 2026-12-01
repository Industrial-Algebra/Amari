// SPDX-License-Identifier: MIT OR Apache-2.0

//! The typed residual and its validating replay.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{RewriteError, RewriteResult};
use crate::inverse::{
    apply_matcher_with_measure, measure_borrowed, measure_matcher_detailed,
    shape_after_replacement, TermShape,
};
use crate::relation::digest::{
    emit_literal_term, literal_strings_eq_metered, literal_term_metered, measure_literal_emission,
    structural_eq_metered,
};
use crate::relation::{
    BackwardClause, LogicVar, RelationLimits, RelationResources, RuleId, Sha256Digest,
};
use crate::rewritable::Path;
use crate::trs::{match_pattern_metered, Substitution, Term, TermSystem, Variable};

/// Authority produced during a concrete forward step, sufficient for
/// exact backward replay.
///
/// Binding keys are schema positions (`LogicVar::new(0, i)` over the
/// rule's sorted erased-variable names), not query-freshened
/// variables.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct RewriteResidual {
    /// Identity of the checked rule that fired.
    pub rule_id: RuleId,
    /// Position of the replaced subterm.
    pub position: Path,
    /// Exact LHS of the rule that fired. Structural variable names are
    /// significant for literal replay.
    pub rule_lhs: Term,
    /// Exact RHS of the rule that fired.
    pub rule_rhs: Term,
    /// Actual erased-variable schema of the rule that fired, in slot order.
    /// This distinguishes alpha-equivalent rules with different slot bindings.
    pub erased_schema: Vec<String>,
    /// Bindings for variables the forward step erased.
    pub erased_bindings: Vec<(LogicVar, Term)>,
    /// Canonical digest of the source term.
    pub source_hash: Sha256Digest,
    /// Canonical digest of the target term.
    pub target_hash: Sha256Digest,
}

fn mismatch(message: &str) -> RewriteError {
    RewriteError::ResidualMismatch {
        message: String::from(message),
    }
}

/// Borrowed shapes admitted before replay reconstruction.
pub(crate) struct ReplayShapes {
    pub(crate) target: TermShape,
    pub(crate) erased_nodes: usize,
}

/// Charge borrowed identifier bytes before a term is cloned into a matcher.
fn reserve_identifier_bytes(term: &Term, resources: &mut RelationResources) -> RewriteResult<()> {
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
    Ok(())
}

fn reserve_binding_key_bytes(
    recovered: &Substitution,
    erased: &[String],
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    let key_bytes = recovered
        .iter()
        .map(|(variable, _)| variable.as_str().len())
        .chain(erased.iter().map(|name| name.len()))
        .fold(0usize, usize::saturating_add);
    resources.record_operations(key_bytes)
}

impl RewriteResidual {
    /// Deterministic authority digest of the residual itself.
    pub fn digest(&self) -> Sha256Digest {
        let mut resources = RelationResources::unbounded();
        match self.digest_metered(&mut resources) {
            Ok(digest) => digest,
            Err(_) => unreachable!("unbounded residual digest cannot exhaust its budget"),
        }
    }

    /// Residual identity with metered encoding and payload hashing.
    pub(crate) fn digest_metered(
        &self,
        resources: &mut RelationResources,
    ) -> RewriteResult<Sha256Digest> {
        let total = self.emission_len(resources)?;
        resources.record_operations(total)?;
        let mut encoding = Vec::with_capacity(total);
        encoding.extend_from_slice(self.rule_id.digest().as_bytes());
        emit_literal_term(&self.rule_lhs, &mut encoding);
        emit_literal_term(&self.rule_rhs, &mut encoding);
        let indices = self.position.as_slice();
        encoding.extend_from_slice(&(indices.len() as u32).to_le_bytes());
        for index in indices {
            encoding.extend_from_slice(&(*index as u32).to_le_bytes());
        }
        encoding.extend_from_slice(&(self.erased_schema.len() as u32).to_le_bytes());
        for name in &self.erased_schema {
            encoding.extend_from_slice(&(name.len() as u32).to_le_bytes());
            encoding.extend_from_slice(name.as_bytes());
        }
        encoding.extend_from_slice(&(self.erased_bindings.len() as u32).to_le_bytes());
        for (key, term) in &self.erased_bindings {
            encoding.extend_from_slice(&key.scope().to_le_bytes());
            encoding.extend_from_slice(&key.index().to_le_bytes());
            emit_literal_term(term, &mut encoding);
        }
        encoding.extend_from_slice(self.source_hash.as_bytes());
        encoding.extend_from_slice(self.target_hash.as_bytes());
        debug_assert_eq!(encoding.len(), total);
        resources.record_operations(
            "amari.relation.residual/v1"
                .len()
                .saturating_add(4)
                .saturating_add(encoding.len()),
        )?;
        Ok(Sha256Digest::framed(
            "amari.relation.residual/v1",
            &encoding,
        ))
    }

    fn emission_len(&self, resources: &mut RelationResources) -> RewriteResult<usize> {
        let mut total = 32usize
            .saturating_add(measure_literal_emission(&self.rule_lhs, resources)?)
            .saturating_add(measure_literal_emission(&self.rule_rhs, resources)?)
            .saturating_add(4)
            .saturating_add(4usize.saturating_mul(self.position.as_slice().len()))
            .saturating_add(4);
        for name in &self.erased_schema {
            total = total.saturating_add(4).saturating_add(name.len());
        }
        total = total.saturating_add(4);
        for (_, term) in &self.erased_bindings {
            total = total
                .saturating_add(8)
                .saturating_add(measure_literal_emission(term, resources)?);
        }
        Ok(total.saturating_add(64))
    }

    /// Validating replay: reconstruct the source term from `target`.
    ///
    /// Validates (in order) target hash, rule identity, position,
    /// binding schema, binding term limits, and RHS match; then
    /// reconstructs privately and returns only when the canonical
    /// source hash matches exactly. Any mismatch is a hard typed
    /// [`RewriteError::ResidualMismatch`]; no degraded or partial
    /// reconstruction is ever returned.
    pub fn replay(
        &self,
        system: &TermSystem,
        target: &Term,
        limits: &RelationLimits,
    ) -> RewriteResult<Term> {
        let mut resources = RelationResources::new(limits);
        resources.record_operations(1)?;

        // Target authority: admit the borrowed target before hashing it.
        let target_shape = measure_borrowed(target, &mut resources)?;
        resources.record_term(target_shape.nodes, target_shape.depth)?;
        let target_hash = literal_term_metered(target, &mut resources)?;
        if target_hash != self.target_hash {
            return Err(mismatch("target hash does not match"));
        }

        // Position validity and binding measurements are candidate-independent.
        let subterm = target
            .subterm(&self.position)
            .ok_or_else(|| mismatch("position is not valid in target"))?;
        let mut erased_nodes = 0usize;
        for (index, (key, bound)) in self.erased_bindings.iter().enumerate() {
            if *key != LogicVar::new(0, index as u32) {
                return Err(mismatch("binding schema key mismatch"));
            }
            let shape = measure_borrowed(bound, &mut resources)?;
            resources.record_term(shape.nodes, shape.depth)?;
            erased_nodes = erased_nodes.saturating_add(shape.nodes);
        }

        // Try each matching-ID candidate immediately. Candidate-local shape
        // failures are skipped while shared budget remains; exact erased
        // schema compatibility is mandatory before reconstruction.
        let mut last_error = None;
        for rule in system.rules() {
            if !structural_eq_metered(rule.lhs(), &self.rule_lhs, &mut resources)?
                || !structural_eq_metered(rule.rhs(), &self.rule_rhs, &mut resources)?
            {
                continue;
            }
            let rule_id = match RuleId::from_rule_metered(rule, &mut resources) {
                Ok(rule_id) => rule_id,
                Err(error) => {
                    if matches!(
                        error,
                        RewriteError::RelationLimitExceeded {
                            resource: "operations",
                            ..
                        }
                    ) {
                        return Err(error);
                    }
                    last_error = Some(error);
                    continue;
                }
            };
            if rule_id != self.rule_id {
                continue;
            }
            let clause =
                match BackwardClause::compile_with_id_metered(rule, rule_id, &mut resources) {
                    Ok(clause) => clause,
                    Err(error) => {
                        if matches!(
                            error,
                            RewriteError::RelationLimitExceeded {
                                resource: "operations",
                                ..
                            }
                        ) {
                            return Err(error);
                        }
                        last_error = Some(error);
                        continue;
                    }
                };
            if !literal_strings_eq_metered(
                clause.erased_variables(),
                &self.erased_schema,
                &mut resources,
            )? {
                last_error = Some(mismatch("erased schema does not match the fired rule"));
                continue;
            }
            match self.replay_with_admitted_metadata(
                rule,
                &clause,
                target,
                subterm,
                ReplayShapes {
                    target: target_shape,
                    erased_nodes,
                },
                &mut resources,
            ) {
                Ok(source) => return Ok(source),
                Err(error) => {
                    if matches!(
                        error,
                        RewriteError::RelationLimitExceeded {
                            resource: "operations",
                            ..
                        }
                    ) {
                        return Err(error);
                    }
                    last_error = Some(error);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| mismatch("rule identity not present in system")))
    }

    /// Reconstruct with metadata and borrowed shapes already admitted by the
    /// caller. The remaining budget is shared; rule lookup, clause
    /// compilation, target measurement, and binding measurement are not
    /// repeated.
    pub(crate) fn replay_with_admitted_metadata(
        &self,
        rule: &crate::trs::Rule,
        clause: &BackwardClause,
        target: &Term,
        subterm: &Term,
        shapes: ReplayShapes,
        resources: &mut RelationResources,
    ) -> RewriteResult<Term> {
        let target_shape = shapes.target;
        let erased = clause.erased_variables();
        if self.erased_bindings.len() != erased.len() {
            return Err(mismatch("binding schema length mismatch"));
        }
        let subterm_shape = measure_borrowed(subterm, resources)?;
        // Reserve RHS matching and its borrowed-binding clones before the
        // matcher reads or clones the target subterm.
        resources.record_operations(subterm_shape.nodes.saturating_add(target_shape.nodes))?;
        // Charge pattern keys and borrowed values before match_pattern can
        // materialize its first binding.
        reserve_identifier_bytes(rule.rhs(), resources)?;
        reserve_identifier_bytes(subterm, resources)?;
        // Recover RHS variables by matching the target subterm.
        let recovered = match_pattern_metered(rule.rhs(), subterm, resources)?
            .ok_or_else(|| mismatch("rule RHS does not match target subterm"))?;

        // Reserve recovered and erased binding copies before constructing
        // the full substitution. The admitted sizes bound every clone.
        resources.record_operations(subterm_shape.nodes.saturating_add(shapes.erased_nodes))?;
        for (_, term) in recovered.iter() {
            reserve_identifier_bytes(term, resources)?;
        }
        for ((_, bound), _) in self.erased_bindings.iter().zip(erased.iter()) {
            reserve_identifier_bytes(bound, resources)?;
        }
        reserve_binding_key_bytes(&recovered, erased, resources)?;
        // Reconstruct privately: recovered RHS bindings ∪ erased.
        let mut full = Substitution::new();
        for (variable, term) in recovered.iter() {
            full.insert_metered(variable.clone(), term.clone(), resources)?;
        }
        for ((_, bound), name) in self.erased_bindings.iter().zip(erased.iter()) {
            full.insert_metered(Variable::new(name.clone()), bound.clone(), resources)?;
        }
        let replacement = measure_matcher_detailed(&full, rule.lhs(), resources)?;
        let source_shape = shape_after_replacement(
            target,
            self.position.as_slice(),
            target_shape,
            subterm_shape,
            replacement.shape,
            resources,
        )?;
        resources.record_term(source_shape.nodes, source_shape.depth)?;
        let source_subterm = apply_matcher_with_measure(&full, rule.lhs(), replacement, resources)?;
        // Clone the target once, then move the rebuilt child into place.
        // This avoids replace_at's quadratic ancestor/sibling copying.
        reserve_identifier_bytes(target, resources)?;
        resources.record_operations(target_shape.nodes)?;
        let mut reconstructed = target.clone();
        let destination = reconstructed
            .subterm_mut(&self.position)
            .ok_or_else(|| mismatch("position replacement failed"))?;
        *destination = source_subterm;

        // Exact authority comparison before returning anything.
        let source_hash = literal_term_metered(&reconstructed, resources)?;
        if source_hash != self.source_hash {
            return Err(mismatch("reconstructed source hash mismatch"));
        }
        Ok(reconstructed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn recovered_key_bytes_are_charged_before_substitution_copy() {
        let mut recovered = Substitution::new();
        recovered.insert("V".repeat(65_536), Term::constant("a"));
        let limits = RelationLimits::new(4_096, 64, 16, 1).expect("one operation");
        let mut resources = RelationResources::new(&limits);
        assert!(matches!(
            reserve_binding_key_bytes(&recovered, &[], &mut resources),
            Err(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            })
        ));
    }

    #[test]
    fn erased_key_bytes_are_charged_before_substitution_copy() {
        let erased = vec!["V".repeat(65_536)];
        let limits = RelationLimits::new(4_096, 64, 16, 1).expect("one operation");
        let mut resources = RelationResources::new(&limits);
        assert!(matches!(
            reserve_binding_key_bytes(&Substitution::new(), &erased, &mut resources),
            Err(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            })
        ));
    }
}
