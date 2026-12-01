// SPDX-License-Identifier: MIT OR Apache-2.0

//! The typed residual and its validating replay.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{RewriteError, RewriteResult};
use crate::inverse::{
    apply_matcher_checked, measure_borrowed, measure_matcher, shape_after_replacement, TermShape,
};
use crate::relation::digest::encode_term_metered;
use crate::relation::{
    BackwardClause, LogicVar, RelationLimits, RelationResources, RuleId, Sha256Digest,
};
use crate::rewritable::Path;
use crate::trs::{match_pattern, Substitution, Term, TermSystem, Variable};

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

/// Canonical term hashing with the same bytes as
/// [`Sha256Digest::canonical_term`], metered before encoding and hashing.
pub(crate) fn canonical_term_metered(
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Sha256Digest> {
    let mut variables = Vec::new();
    let mut indices = BTreeMap::new();
    let mut encoding = Vec::new();
    encode_term_metered(term, &mut variables, &mut indices, &mut encoding, resources)?;
    resources.record_operations(encoding.len().saturating_add(1))?;
    Ok(Sha256Digest::framed("amari.relation.term/v1", &encoding))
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
        let mut encoding = Vec::new();
        encoding.extend_from_slice(self.rule_id.digest().as_bytes());
        let indices = self.position.as_slice();
        resources.record_operations(indices.len().saturating_add(2))?;
        encoding.extend_from_slice(&(indices.len() as u32).to_le_bytes());
        for index in indices {
            encoding.extend_from_slice(&(*index as u32).to_le_bytes());
        }
        encoding.extend_from_slice(&(self.erased_bindings.len() as u32).to_le_bytes());
        for (key, term) in &self.erased_bindings {
            resources.record_operations(1)?;
            encoding.extend_from_slice(&key.scope().to_le_bytes());
            encoding.extend_from_slice(&key.index().to_le_bytes());
            let mut variables = Vec::new();
            let mut indices = BTreeMap::new();
            encode_term_metered(term, &mut variables, &mut indices, &mut encoding, resources)?;
        }
        encoding.extend_from_slice(self.source_hash.as_bytes());
        encoding.extend_from_slice(self.target_hash.as_bytes());
        resources.record_operations(encoding.len().saturating_add(1))?;
        Ok(Sha256Digest::framed(
            "amari.relation.residual/v1",
            &encoding,
        ))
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
        let target_hash = canonical_term_metered(target, &mut resources)?;
        if target_hash != self.target_hash {
            return Err(mismatch("target hash does not match"));
        }

        // Every alpha-equivalent rule with the same identity is a candidate.
        // Only a candidate whose reconstructed source matches the residual
        // authority is accepted; all attempts share this operation meter.
        let mut candidates = Vec::new();
        for rule in system.rules() {
            let rule_id = RuleId::from_rule_metered(rule, &mut resources)?;
            if rule_id == self.rule_id {
                candidates.push((rule, rule_id));
            }
        }
        if candidates.is_empty() {
            return Err(mismatch("rule identity not present in system"));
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

        let mut last_mismatch = None;
        for (rule, rule_id) in candidates {
            let clause = BackwardClause::compile_with_id_metered(rule, rule_id, &mut resources)?;
            if self.erased_bindings.len() != clause.erased_variables().len() {
                last_mismatch = Some(mismatch("binding schema length mismatch"));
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
                Err(error @ RewriteError::ResidualMismatch { .. }) => {
                    last_mismatch = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_mismatch.unwrap_or_else(|| mismatch("rule identity not present in system")))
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
        let subterm_shape = measure_borrowed(subterm, resources)?;
        // Reserve RHS matching and its borrowed-binding clones before the
        // matcher reads or clones the target subterm.
        resources.record_operations(subterm_shape.nodes.saturating_add(target_shape.nodes))?;
        // Recover RHS variables by matching the target subterm.
        let recovered = match_pattern(rule.rhs(), subterm)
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
        // Reconstruct privately: recovered RHS bindings ∪ erased.
        let mut full = Substitution::new();
        for (variable, term) in recovered.iter() {
            full.insert(variable.clone(), term.clone());
        }
        for ((_, bound), name) in self.erased_bindings.iter().zip(erased.iter()) {
            full.insert(Variable::new(name.clone()), bound.clone());
        }
        let replacement_shape = measure_matcher(&full, rule.lhs(), resources)?;
        let source_shape = shape_after_replacement(
            target,
            self.position.as_slice(),
            target_shape,
            subterm_shape,
            replacement_shape,
            resources,
        )?;
        resources.record_term(source_shape.nodes, source_shape.depth)?;
        let source_subterm = apply_matcher_checked(&full, rule.lhs(), resources)?;
        // Clone the target once, then move the rebuilt child into place.
        // This avoids replace_at's quadratic ancestor/sibling copying.
        resources.record_operations(target_shape.nodes)?;
        let mut reconstructed = target.clone();
        let destination = reconstructed
            .subterm_mut(&self.position)
            .ok_or_else(|| mismatch("position replacement failed"))?;
        *destination = source_subterm;

        // Exact authority comparison before returning anything.
        let source_hash = canonical_term_metered(&reconstructed, resources)?;
        if source_hash != self.source_hash {
            return Err(mismatch("reconstructed source hash mismatch"));
        }
        Ok(reconstructed)
    }
}
