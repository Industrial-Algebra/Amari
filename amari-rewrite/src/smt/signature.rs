// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ranked signatures for the SMT translation.
//!
//! A [`Signature`] is a canonical, validated set of ranked symbols: names
//! are unique, every arity is inside the rank ceiling, and the canonical
//! order is `(name, arity)`, so declaration order never affects a digest,
//! an ordinal, or a translation. Admission is normative and happens before
//! any sorting: an empty signature, an oversized signature, and an
//! above-ceiling rank are all rejected against the caller's own input
//! order, without allocating or canonicalizing first.

use alloc::vec::Vec;

use crate::relation::{RankedSymbol, Sha256Digest};

use super::config::push_text;
use super::SmtError;

/// Frame label for the signature digest.
const SIGNATURE_FRAME: &str = "amari.smt.signature/v1";

/// A validated, canonical ranked signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// Sorted by `(name, arity)`: declaration order never matters.
    symbols: Vec<RankedSymbol>,
}

impl Signature {
    /// Hard ceiling on ranked symbols per signature.
    pub const MAX_SYMBOLS: usize = 512;
    /// Hard ceiling on symbol rank.
    pub const MAX_RANK: usize = 16;

    /// Hard ceiling on symbol-name bytes, checked before sorting or lookup.
    pub const MAX_IDENTIFIER_BYTES: usize = 256;

    /// Validate and canonicalize a symbol set.
    ///
    /// Admission order: emptiness, symbol count, and rank all fail before
    /// sorting; duplicates and rank conflicts are then reported at their
    /// canonical ordinal.
    pub fn new(symbols: Vec<RankedSymbol>) -> Result<Self, SmtError> {
        if symbols.is_empty() {
            return Err(SmtError::EmptySignature);
        }
        if symbols.len() > Self::MAX_SYMBOLS {
            return Err(SmtError::InvalidLimit {
                resource: "smt symbols",
                value: symbols.len(),
                ceiling: Self::MAX_SYMBOLS,
            });
        }
        if let Some((ordinal, symbol)) = symbols
            .iter()
            .enumerate()
            .find(|(_, symbol)| symbol.name().len() > Self::MAX_IDENTIFIER_BYTES)
        {
            return Err(SmtError::IdentifierTooLong {
                node: ordinal,
                value: symbol.name().len(),
                limit: Self::MAX_IDENTIFIER_BYTES,
            });
        }
        if let Some((ordinal, symbol)) = symbols
            .iter()
            .enumerate()
            .find(|(_, symbol)| symbol.arity() > Self::MAX_RANK)
        {
            return Err(SmtError::RankTooLarge {
                ordinal,
                arity: symbol.arity(),
            });
        }

        let mut symbols = symbols;
        symbols.sort();
        for (index, pair) in symbols.windows(2).enumerate() {
            let [left, right] = pair else { continue };
            if left == right {
                return Err(SmtError::DuplicateSymbol { ordinal: index + 1 });
            }
            if left.name() == right.name() {
                return Err(SmtError::RankConflict {
                    ordinal: index + 1,
                    arity: right.arity(),
                    declared: left.arity(),
                });
            }
        }
        Ok(Self { symbols })
    }

    /// Canonical symbols, ordered by `(name, arity)`.
    pub fn symbols(&self) -> &[RankedSymbol] {
        &self.symbols
    }

    /// Number of declared symbols.
    pub fn symbol_count(&self) -> usize {
        self.symbols.len()
    }

    /// Declared arity for `name`, if the name is declared.
    pub fn arity_of(&self, name: &str) -> Option<usize> {
        let index = self.symbol_index(name)?;
        self.symbols.get(index).map(RankedSymbol::arity)
    }

    /// Canonical ordinal for exactly this ranked symbol.
    pub fn ordinal_of(&self, name: &str, arity: usize) -> Option<usize> {
        let index = self.symbol_index(name)?;
        let symbol = self.symbols.get(index)?;
        if symbol.arity() == arity {
            Some(index)
        } else {
            None
        }
    }

    /// Framed signature digest: the canonical symbol list.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::new();
        let count = u32::try_from(self.symbols.len()).unwrap_or(u32::MAX);
        payload.extend_from_slice(&count.to_le_bytes());
        for symbol in &self.symbols {
            push_text(&mut payload, symbol.name());
            let arity = u32::try_from(symbol.arity()).unwrap_or(u32::MAX);
            payload.extend_from_slice(&arity.to_le_bytes());
        }
        Sha256Digest::framed(SIGNATURE_FRAME, &payload)
    }

    /// Look up a name: admitted signatures declare each name once.
    fn symbol_index(&self, name: &str) -> Option<usize> {
        self.symbols
            .binary_search_by(|probe| probe.name().cmp(name))
            .ok()
    }
}
