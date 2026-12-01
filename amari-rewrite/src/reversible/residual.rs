// SPDX-License-Identifier: MIT OR Apache-2.0

//! The typed residual and its validating replay.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{RewriteError, RewriteResult};
use crate::inverse::{
    apply_matcher_checked, measure_borrowed, measure_matcher, shape_after_replacement, TermShape,
};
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

/// Versioned literal term hashing for replay endpoints and erased values.
pub(crate) fn literal_term_metered(
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Sha256Digest> {
    let mut encoding = Vec::new();
    encode_literal_term_metered(term, &mut encoding, resources)?;
    resources.record_operations(encoding.len().saturating_add(1))?;
    Ok(Sha256Digest::framed(
        "amari.relation.term-literal/v1",
        &encoding,
    ))
}

/// Unbounded literal endpoint digest for forward-step construction.
pub(crate) fn literal_term_digest(term: &Term) -> Sha256Digest {
    let mut resources = RelationResources::unbounded();
    match literal_term_metered(term, &mut resources) {
        Ok(digest) => digest,
        Err(_) => unreachable!("unbounded literal digest cannot exhaust its budget"),
    }
}

/// Literal structural encoding for residual rule identity. Unlike the
/// alpha-canonical term digest, variable names are preserved verbatim.
fn encode_literal_term_metered(
    term: &Term,
    out: &mut Vec<u8>,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                resources.record_operations(variable.as_str().len().saturating_add(5))?;
                out.push(0x00);
                out.extend_from_slice(&(variable.as_str().len() as u32).to_le_bytes());
                out.extend_from_slice(variable.as_str().as_bytes());
            }
            Term::Sym(symbol, args) => {
                resources.record_operations(symbol.as_str().len().saturating_add(9))?;
                out.push(0x01);
                out.extend_from_slice(&(args.len() as u32).to_le_bytes());
                out.extend_from_slice(&(symbol.as_str().len() as u32).to_le_bytes());
                out.extend_from_slice(symbol.as_str().as_bytes());
                let pending = stack.len().saturating_add(args.len());
                if pending > resources.remaining_operations() {
                    return Err(RewriteError::RelationLimitExceeded {
                        resource: "operations",
                        limit: resources.max_operations(),
                    });
                }
                stack.extend(args.iter().rev());
            }
        }
    }
    Ok(())
}

/// Iterative, metered structural equality for exact fired-rule matching.
pub(crate) fn structural_eq_metered(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let mut stack = Vec::from([(left, right)]);
    while let Some((left, right)) = stack.pop() {
        resources.record_operations(1)?;
        match (left, right) {
            (Term::Var(left), Term::Var(right)) if left == right => {}
            (Term::Sym(left, left_args), Term::Sym(right, right_args))
                if left == right && left_args.len() == right_args.len() =>
            {
                let pending = stack.len().saturating_add(left_args.len());
                if pending > resources.remaining_operations() {
                    return Err(RewriteError::RelationLimitExceeded {
                        resource: "operations",
                        limit: resources.max_operations(),
                    });
                }
                stack.extend(left_args.iter().zip(right_args.iter()));
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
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

/// Charge each materialized matcher occurrence, including repeated uses of
/// the same binding, before replacement construction.
fn reserve_matcher_identifier_bytes(
    pattern: &Term,
    matcher: &Substitution,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    let mut stack = Vec::from([pattern]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                if let Some(bound) = matcher.get_var(variable) {
                    reserve_identifier_bytes(bound, resources)?;
                } else {
                    resources.record_operations(variable.as_str().len())?;
                }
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
        resources.record_operations(32)?;
        encoding.extend_from_slice(self.rule_id.digest().as_bytes());
        encode_literal_term_metered(&self.rule_lhs, &mut encoding, resources)?;
        encode_literal_term_metered(&self.rule_rhs, &mut encoding, resources)?;
        let indices = self.position.as_slice();
        resources.record_operations(indices.len().saturating_add(2))?;
        encoding.extend_from_slice(&(indices.len() as u32).to_le_bytes());
        for index in indices {
            encoding.extend_from_slice(&(*index as u32).to_le_bytes());
        }
        resources.record_operations(self.erased_schema.len().saturating_add(4))?;
        encoding.extend_from_slice(&(self.erased_schema.len() as u32).to_le_bytes());
        for name in &self.erased_schema {
            resources.record_operations(name.len().saturating_add(4))?;
            encoding.extend_from_slice(&(name.len() as u32).to_le_bytes());
            encoding.extend_from_slice(name.as_bytes());
        }
        resources.record_operations(4)?;
        encoding.extend_from_slice(&(self.erased_bindings.len() as u32).to_le_bytes());
        for (key, term) in &self.erased_bindings {
            resources.record_operations(1)?;
            encoding.extend_from_slice(&key.scope().to_le_bytes());
            encoding.extend_from_slice(&key.index().to_le_bytes());
            encode_literal_term_metered(term, &mut encoding, resources)?;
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
            if clause.erased_variables() != self.erased_schema {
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
        reserve_matcher_identifier_bytes(rule.lhs(), &full, resources)?;
        let source_subterm = apply_matcher_checked(&full, rule.lhs(), resources)?;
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
