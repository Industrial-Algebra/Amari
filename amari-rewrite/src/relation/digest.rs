// SPDX-License-Identifier: MIT OR Apache-2.0

//! Framed SHA-256 digests and alpha-canonical term serialization.
//!
//! All relation authority identity uses framed digests: the frame is a
//! length-prefixed domain label, so identical payloads under different
//! frames never collide. Canonical term serialization renumbers
//! variables by first structural occurrence (preorder), so
//! alpha-equivalent terms hash identically regardless of caller names.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use core::fmt;

use sha2::{Digest, Sha256};

use crate::error::{RewriteError, RewriteResult};
use crate::relation::RelationResources;
use crate::trs::Term;

/// A validated SHA-256 digest.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct Sha256Digest([u8; 32]);

impl Sha256Digest {
    /// Wrap raw digest bytes.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the digest bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Framed digest: `SHA-256(u32le frame len || frame || payload)`.
    pub fn framed(frame: &str, payload: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        let frame_len = u32::try_from(frame.len()).unwrap_or(u32::MAX);
        hasher.update(frame_len.to_le_bytes());
        hasher.update(frame.as_bytes());
        hasher.update(payload);
        Self(hasher.finalize().into())
    }

    /// Canonical alpha-invariant digest of a term under `frame`.
    ///
    /// Variables are renumbered by first structural occurrence in
    /// preorder; symbols and variables occupy disjoint tags; arity and
    /// name lengths are explicit, so encodings are prefix-free.
    pub fn canonical_term(frame: &str, term: &Term) -> Self {
        let mut encoding = Vec::new();
        let mut variables: Vec<String> = Vec::new();
        encode_term(term, &mut variables, &mut encoding);
        Self::framed(frame, &encoding)
    }

    /// Canonical alpha-invariant digests of a slice of terms under
    /// `frame`, with variables renumbered by first structural
    /// occurrence across the WHOLE slice (preorder, in slice order).
    /// Cross-term variable identity is preserved: two terms sharing
    /// a variable digest consistently, unlike independent
    /// [`Self::canonical_term`] calls (PR #310 round 1).
    pub fn canonical_terms(frame: &str, terms: &[&Term]) -> Vec<Self> {
        let mut variables = Vec::new();
        terms
            .iter()
            .map(|term| {
                let mut encoding = Vec::new();
                encode_term(term, &mut variables, &mut encoding);
                Self::framed(frame, &encoding)
            })
            .collect()
    }

    /// Canonical lowercase hex rendering.
    pub fn to_hex(&self) -> String {
        let mut out = String::with_capacity(64);
        for byte in self.0 {
            out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
            out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
        }
        out
    }

    /// Parse a canonical lowercase hex digest (exactly 64 characters).
    pub fn parse_hex(text: &str) -> RewriteResult<Self> {
        let invalid = |message: &str| RewriteError::InvalidDigest {
            message: String::from(message),
        };
        if text.len() != 64 {
            return Err(invalid("expected exactly 64 hex characters"));
        }
        let bytes = text.as_bytes();
        let mut digest = [0u8; 32];
        let (pairs, remainder) = bytes.as_chunks::<2>();
        debug_assert!(remainder.is_empty());
        for (index, pair) in pairs.iter().enumerate() {
            let high =
                hex_value(pair[0]).ok_or_else(|| invalid("non-hex or non-lowercase character"))?;
            let low =
                hex_value(pair[1]).ok_or_else(|| invalid("non-hex or non-lowercase character"))?;
            digest[index] = (high << 4) | low;
        }
        Ok(Self(digest))
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// Preorder canonical encoding with alpha-renaming: variables become
/// indices by first occurrence; structure, arities, and symbol names
/// are explicit. Shared with constraint canonicalization.
///
/// Iterative (explicit worklist, children pushed in reverse so the
/// pop order is preorder): the byte output and first-occurrence
/// variable indexing match the former recursive encoding exactly.
/// Unmetered: delegates to [`encode_term_metered`] under an unbounded
/// budget, which can never be exhausted.
pub(crate) fn encode_term(term: &Term, variables: &mut Vec<String>, out: &mut Vec<u8>) {
    let mut resources = RelationResources::unbounded();
    let mut indices = BTreeMap::new();
    let _encoded = encode_term_metered(term, variables, &mut indices, out, &mut resources);
}

/// Length-first literal identifier comparison. Different lengths are cheap
/// inequality; equal lengths are compared only after charging every byte.
pub(crate) fn literal_name_eq_metered(
    left: &str,
    right: &str,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    if left.len() != right.len() {
        return Ok(false);
    }
    resources.record_operations(left.len())?;
    Ok(left == right)
}

/// Iterative, metered structural equality with pending-pair preflight.
pub(crate) fn structural_eq_metered(
    left: &Term,
    right: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    let mut stack = Vec::from([(left, right)]);
    while let Some((left, right)) = stack.pop() {
        resources.record_operations(1)?;
        match (left, right) {
            (Term::Var(left), Term::Var(right)) => {
                if !literal_name_eq_metered(left.as_str(), right.as_str(), resources)? {
                    return Ok(false);
                }
            }
            (Term::Sym(left, left_args), Term::Sym(right, right_args)) => {
                if left_args.len() != right_args.len() {
                    return Ok(false);
                }
                if !literal_name_eq_metered(left.as_str(), right.as_str(), resources)? {
                    return Ok(false);
                }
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

/// Literal comparison for a sequence of names, with count checked first.
pub(crate) fn literal_strings_eq_metered(
    left: &[String],
    right: &[String],
    resources: &mut RelationResources,
) -> RewriteResult<bool> {
    if left.len() != right.len() {
        return Ok(false);
    }
    for (left, right) in left.iter().zip(right.iter()) {
        if !literal_name_eq_metered(left, right, resources)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Size one alpha-indexed term: variables occupy five bytes and symbols
/// occupy nine plus their spelling. Used by RuleId and other indexed encoders.
pub(crate) fn measure_indexed_emission(
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<usize> {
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
                    });
                }
                stack.extend(args.iter().rev());
            }
        }
    }
    Ok(bytes)
}

/// Versioned literal term hashing for replay endpoints and erased values.
pub(crate) fn literal_term_metered(
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<Sha256Digest> {
    let total = measure_literal_emission(term, resources)?;
    resources.record_operations(total)?;
    let mut encoding = Vec::with_capacity(total);
    emit_literal_term(term, &mut encoding);
    debug_assert_eq!(encoding.len(), total);
    resources.record_operations(
        "amari.relation.term-literal/v1"
            .len()
            .saturating_add(4)
            .saturating_add(encoding.len()),
    )?;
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

/// Size one literal term while charging visits and pending work before the
/// worklist grows. Variable spellings are preserved, never interned.
pub(crate) fn measure_literal_emission(
    term: &Term,
    resources: &mut RelationResources,
) -> RewriteResult<usize> {
    let mut bytes = 0usize;
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        resources.record_operations(1)?;
        match node {
            Term::Var(variable) => {
                bytes = bytes
                    .saturating_add(5)
                    .saturating_add(variable.as_str().len());
            }
            Term::Sym(symbol, args) => {
                bytes = bytes
                    .saturating_add(9)
                    .saturating_add(symbol.as_str().len());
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
    Ok(bytes)
}

/// Emit an already sized literal term using borrowed identifier slices.
pub(crate) fn emit_literal_term(term: &Term, out: &mut Vec<u8>) {
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                out.push(0x00);
                out.extend_from_slice(&(variable.as_str().len() as u32).to_le_bytes());
                out.extend_from_slice(variable.as_str().as_bytes());
            }
            Term::Sym(symbol, args) => {
                out.push(0x01);
                out.extend_from_slice(&(args.len() as u32).to_le_bytes());
                out.extend_from_slice(&(symbol.as_str().len() as u32).to_le_bytes());
                out.extend_from_slice(symbol.as_str().as_bytes());
                stack.extend(args.iter().rev());
            }
        }
    }
}

type ConstraintKey = (bool, Sha256Digest, Sha256Digest);
type ConstraintRows<'a> = Vec<(usize, &'a crate::relation::TermConstraint)>;

/// Exact set deduplication for normalized constraints. Disequalities are
/// unordered; equalities retain side order. Hash buckets are only candidates:
/// every match is confirmed by literal structural comparison.
pub(crate) fn dedup_unordered_constraints<'a>(
    residuals: &'a [crate::relation::TermConstraint],
    unordered: bool,
    resources: &mut RelationResources,
) -> RewriteResult<Vec<(usize, &'a crate::relation::TermConstraint)>> {
    use crate::relation::TermConstraint;

    let mut retained: BTreeMap<ConstraintKey, ConstraintRows<'_>> = BTreeMap::new();
    for (index, residual) in residuals.iter().enumerate() {
        let (left, right, equal) = match residual {
            TermConstraint::Equal(left, right) => (left, right, true),
            TermConstraint::NotEqual(left, right) => (left, right, false),
        };
        let left_hash = literal_term_metered(left, resources)?;
        let right_hash = literal_term_metered(right, resources)?;
        resources.record_operations(1)?;
        let (first, second) = if unordered && right_hash < left_hash {
            (right_hash, left_hash)
        } else {
            (left_hash, right_hash)
        };
        resources.record_operations(1)?;
        resources.record_operations(retained.len().max(1))?;
        let bucket = retained.entry((equal, first, second)).or_default();
        let mut duplicate = false;
        for (_, other) in bucket.iter() {
            resources.record_operations(1)?;
            let (other_left, other_right) = match other {
                TermConstraint::Equal(left, right) | TermConstraint::NotEqual(left, right) => {
                    (left, right)
                }
            };
            let direct = structural_eq_metered(other_left, left, resources)?
                && structural_eq_metered(other_right, right, resources)?;
            let swapped = unordered
                && !equal
                && structural_eq_metered(other_left, right, resources)?
                && structural_eq_metered(other_right, left, resources)?;
            if direct || swapped {
                duplicate = true;
                break;
            }
        }
        if !duplicate {
            resources.record_operations(1)?;
            bucket.push((index, residual));
        }
    }
    Ok(retained.into_values().flatten().collect())
}

/// Lexicographic comparison with the common prefix charged before reading it.
pub(crate) fn literal_name_cmp_metered(
    left: &str,
    right: &str,
    resources: &mut RelationResources,
) -> RewriteResult<core::cmp::Ordering> {
    resources.record_operations(left.len().min(right.len()))?;
    Ok(left.cmp(right))
}

/// Metered canonical encoding.
///
/// Charges one unit per visited node, one per copied variable name,
/// one per visited entry of the alpha-renumbering scan (including
/// misses), and one per newly interned name — every charge lands
/// BEFORE the work it meters. The renumbering scan is quadratic in the
/// distinct-variable count, so an unmetered caller could hide
/// thousands of comparisons behind a per-node charge (PR #335 round 1
/// P2a).
pub(crate) fn encode_term_metered(
    term: &Term,
    variables: &mut Vec<String>,
    indices: &mut BTreeMap<String, usize>,
    out: &mut Vec<u8>,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    if indices.is_empty() {
        for (index, name) in variables.iter().enumerate() {
            indices.entry(name.clone()).or_insert(index);
        }
    }
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                let name = variable.as_str();
                let index = if let Some(index) = indices.get(name) {
                    *index
                } else {
                    resources.record_operations(name.len().saturating_mul(2))?;
                    let index = variables.len();
                    variables.push(name.to_owned());
                    indices.insert(name.to_owned(), index);
                    index
                };
                out.push(0x00);
                push_u32(out, index as u32);
            }
            Term::Sym(symbol, args) => {
                out.push(0x01);
                let name = symbol.as_str();
                push_u32(out, args.len() as u32);
                push_u32(out, name.len() as u32);
                out.extend_from_slice(name.as_bytes());
                let pending = stack.len().saturating_add(args.len());
                if pending > resources.remaining_operations() {
                    return Err(RewriteError::RelationLimitExceeded {
                        resource: "operations",
                        limit: resources.max_operations(),
                    });
                }
                for arg in args.iter().rev() {
                    stack.push(arg);
                }
            }
        }
    }
    Ok(())
}

/// Encode with a fixed base namespace (declared holes) and a fresh local
/// namespace for non-hole variables. The base map is borrowed: callers can
/// reuse it across every constraint without rebuilding the hole index.
#[cfg(feature = "smt")]
pub(crate) fn encode_term_with_base(
    term: &Term,
    base: &BTreeMap<String, usize>,
    variables: &mut Vec<String>,
    indices: &mut BTreeMap<String, usize>,
    out: &mut Vec<u8>,
    resources: &mut RelationResources,
) -> RewriteResult<()> {
    let mut stack = Vec::from([term]);
    while let Some(node) = stack.pop() {
        match node {
            Term::Var(variable) => {
                let name = variable.as_str();
                let index = if let Some(index) = base.get(name) {
                    *index
                } else if let Some(index) = indices.get(name) {
                    *index
                } else {
                    resources.record_operations(name.len().saturating_mul(2))?;
                    let index = base.len().saturating_add(variables.len());
                    variables.push(name.to_owned());
                    indices.insert(name.to_owned(), index);
                    index
                };
                out.push(0x00);
                push_u32(out, index as u32);
            }
            Term::Sym(symbol, args) => {
                out.push(0x01);
                let name = symbol.as_str();
                push_u32(out, args.len() as u32);
                push_u32(out, name.len() as u32);
                out.extend_from_slice(name.as_bytes());
                for arg in args.iter().rev() {
                    stack.push(arg);
                }
            }
        }
    }
    Ok(())
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256Digest({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relation::RelationLimits;
    use alloc::format;

    #[test]
    fn literal_comparison_checks_lengths_before_bytes() {
        let limits = RelationLimits::new(16, 4, 4, 1).expect("one operation");
        let mut resources = RelationResources::new(&limits);
        let different = structural_eq_metered(
            &Term::constant("short"),
            &Term::constant("much-longer"),
            &mut resources,
        )
        .expect("different lengths are cheap inequality");
        assert!(!different);
    }

    #[test]
    fn literal_comparison_charges_common_prefix_bytes() {
        let limits = RelationLimits::new(16, 4, 4, 1).expect("one operation");
        let mut resources = RelationResources::new(&limits);
        let left = format!("{}a", "x".repeat(1_048_575));
        let right = format!("{}b", "x".repeat(1_048_575));
        assert!(matches!(
            structural_eq_metered(
                &Term::constant(left),
                &Term::constant(right),
                &mut resources,
            ),
            Err(RewriteError::RelationLimitExceeded {
                resource: "operations",
                ..
            })
        ));
    }
}
