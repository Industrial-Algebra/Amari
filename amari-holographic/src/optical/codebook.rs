//! Codebook for mapping symbols to optical rotor fields.
//!
//! Codebooks are deterministically generated from seeds, enabling
//! regeneration without storing full fields.

use super::field_area;
use super::rotor_field::OpticalRotorField;
use super::OpticalError;
use alloc::collections::BTreeMap;
use alloc::string::String;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Registration {
    ExplicitOnly,
    V1,
}

fn seed_octets(base_seed: u64, symbol: &SymbolId) -> impl Iterator<Item = u8> + '_ {
    base_seed
        .to_le_bytes()
        .into_iter()
        .chain(symbol.as_str().bytes())
        .chain([0xff])
}

#[cfg(feature = "serialize")]
use serde::{Deserialize, Serialize};

/// Unique identifier for a symbol in the VSA.
///
/// Symbols are named entities that can be bound, bundled, and compared
/// in the vector symbolic architecture.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serialize", derive(Serialize, Deserialize))]
pub struct SymbolId(pub String);

impl SymbolId {
    /// Create a new symbol ID from a string.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Get the symbol name as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SymbolId {
    fn from(s: &str) -> Self {
        Self(s.into())
    }
}

impl From<String> for SymbolId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl core::fmt::Display for SymbolId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Deterministic codebook generation parameters.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "serialize", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serialize", serde(try_from = "BookConfigWire"))]
pub struct CodebookConfig {
    /// Grid dimensions for all fields.
    dimensions: (usize, usize),
    /// Base seed for deterministic generation.
    ///
    /// Symbol-specific seeds are derived from this base seed
    /// combined with the symbol name.
    base_seed: u64,
}

#[cfg(feature = "serialize")]
#[derive(Deserialize)]
struct BookConfigWire {
    dimensions: (usize, usize),
    base_seed: u64,
}
#[cfg(feature = "serialize")]
impl TryFrom<BookConfigWire> for CodebookConfig {
    type Error = OpticalError;
    fn try_from(w: BookConfigWire) -> Result<Self, Self::Error> {
        Self::new(w.dimensions, w.base_seed)
    }
}

impl CodebookConfig {
    /// Create a new configuration.
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::EmptyDimension`] if either axis is zero and
    /// [`OpticalError::SizeOverflow`] if the grid area is not representable.
    pub fn new(dimensions: (usize, usize), base_seed: u64) -> Result<Self, OpticalError> {
        field_area(dimensions)?;
        Ok(Self {
            dimensions,
            base_seed,
        })
    }

    /// Grid dimensions for all fields (width, height).
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Base seed for deterministic generation.
    pub fn base_seed(&self) -> u64 {
        self.base_seed
    }
}

/// Maps symbols to optical rotor fields.
///
/// Codebooks are deterministically generated from seeds, enabling
/// regeneration without storing full fields. This is crucial for
/// systems like Minuet that need compact checkpointing.
///
/// # Seed-Based Generation
///
/// Saved seeds are authoritative. Replaying a field requires the same grid
/// and a compatible field generator; portable seeds do not guarantee portable
/// floating-point trigonometry or future PRNG output.
///
/// # Example
///
/// ```
/// use amari_holographic::optical::{OpticalCodebook, CodebookConfig, SymbolId};
///
/// let config = CodebookConfig::new((64, 64), 12345).unwrap();
/// let mut codebook = OpticalCodebook::new(config).unwrap();
///
/// // Register symbols
/// codebook.register("AGENT".into()).unwrap();
/// codebook.register("ACTION".into()).unwrap();
///
/// // Get field (generated on first access, cached thereafter)
/// let agent_field = codebook.get(&"AGENT".into()).unwrap();
/// ```
pub struct OpticalCodebook {
    config: CodebookConfig,
    registration: Registration,
    /// Symbol to seed mapping (seed determines field)
    seeds: BTreeMap<SymbolId, u64>,
    /// Cached generated fields
    cache: BTreeMap<SymbolId, OpticalRotorField>,
}

impl OpticalCodebook {
    /// Create a new empty codebook with the given configuration.
    ///
    /// An empty codebook (no registered symbols) is valid; the configuration
    /// grid itself must be nonempty and representable.
    ///
    /// # Errors
    ///
    /// Re-admits the configuration grid, so a config that bypassed the
    /// checked constructor (for example through a deserializer) cannot install
    /// an empty or overflowing shape.
    pub fn new(config: CodebookConfig) -> Result<Self, OpticalError> {
        field_area(config.dimensions)?;
        Ok(Self {
            config,
            registration: Registration::V1,
            seeds: BTreeMap::new(),
            cache: BTreeMap::new(),
        })
    }

    /// Register a symbol with a specific seed.
    ///
    /// Overwrites any existing registration for this symbol.
    /// Invalidates cached field for this symbol.
    pub fn register_with_seed(&mut self, symbol: SymbolId, seed: u64) {
        self.seeds.insert(symbol.clone(), seed);
        self.cache.remove(&symbol);
    }

    /// Register a symbol with auto-generated seed.
    ///
    /// The seed is derived deterministically from the base seed
    /// and the symbol name.
    /// Deliberate re-registration overwrites even a restored explicit seed.
    pub fn register(&mut self, symbol: SymbolId) -> Result<(), OpticalError> {
        self.register_all([symbol])
    }

    /// Register multiple symbols, refusing the entire request in explicit-only mode.
    pub fn register_all(
        &mut self,
        symbols: impl IntoIterator<Item = SymbolId>,
    ) -> Result<(), OpticalError> {
        if self.registration == Registration::ExplicitOnly {
            return Err(OpticalError::SeedProtocolRequired);
        }
        for symbol in symbols {
            let seed = Self::derive_seed_v1(self.config.base_seed, &symbol);
            self.register_with_seed(symbol, seed);
        }
        Ok(())
    }

    /// Enable v1 derivation for future registrations only. No seeds or fields change.
    pub fn enable_v1_registration(&mut self) {
        self.registration = Registration::V1;
    }

    /// Get or generate field for a symbol.
    ///
    /// Returns `None` if the symbol is not registered.
    /// On first access, generates and caches the field.
    pub fn get(&mut self, symbol: &SymbolId) -> Option<&OpticalRotorField> {
        if !self.seeds.contains_key(symbol) {
            return None;
        }

        if !self.cache.contains_key(symbol) {
            let seed = self.seeds[symbol];
            // The configuration grid was admitted by `new`, so generation
            // cannot fail on shape; treat any refusal as no field rather than
            // caching an invalid one.
            let field = OpticalRotorField::random(self.config.dimensions, seed).ok()?;
            self.cache.insert(symbol.clone(), field);
        }

        self.cache.get(symbol)
    }

    /// Get field without caching (always regenerates).
    ///
    /// Useful when memory is constrained.
    pub fn generate(&self, symbol: &SymbolId) -> Option<OpticalRotorField> {
        let &seed = self.seeds.get(symbol)?;
        OpticalRotorField::random(self.config.dimensions, seed).ok()
    }

    /// Check if a symbol is registered.
    pub fn contains(&self, symbol: &SymbolId) -> bool {
        self.seeds.contains_key(symbol)
    }

    /// Get the seed for a registered symbol.
    pub fn get_seed(&self, symbol: &SymbolId) -> Option<u64> {
        self.seeds.get(symbol).copied()
    }

    /// Number of registered symbols.
    pub fn len(&self) -> usize {
        self.seeds.len()
    }

    /// Check if codebook is empty.
    pub fn is_empty(&self) -> bool {
        self.seeds.is_empty()
    }

    /// Iterate over registered symbol IDs.
    pub fn symbols(&self) -> impl Iterator<Item = &SymbolId> {
        self.seeds.keys()
    }

    /// Clear the field cache (seeds are retained).
    ///
    /// Useful for freeing memory while keeping symbol registrations.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Remove a symbol from the codebook.
    pub fn remove(&mut self, symbol: &SymbolId) -> bool {
        self.cache.remove(symbol);
        self.seeds.remove(symbol).is_some()
    }

    /// Export seeds for persistence.
    ///
    /// This is the minimal data needed to reconstruct the codebook.
    pub fn export_seeds(&self) -> BTreeMap<SymbolId, u64> {
        self.seeds.clone()
    }

    /// Import seeds (for restoration).
    ///
    /// Clears existing registrations and cache.
    pub fn import_seeds(&mut self, seeds: BTreeMap<SymbolId, u64>) {
        self.seeds = seeds;
        self.cache.clear();
    }

    /// Get the configuration.
    pub fn config(&self) -> &CodebookConfig {
        &self.config
    }

    /// FNV-1a-64 over little-endian base, exact UTF-8 and a single FF octet.
    /// Not collision-resistant: the symbol, not the seed, identifies the entry.
    pub fn derive_seed_v1(base_seed: u64, symbol: &SymbolId) -> u64 {
        seed_octets(base_seed, symbol).fold(0xcbf29ce484222325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
    }
}

#[cfg(feature = "serialize")]
const V1: &str = "fnv1a64-le-utf8-ff-v1";
#[cfg(feature = "serialize")]
fn explicit_only() -> String {
    String::from("explicit-only")
}

#[cfg(feature = "serialize")]
impl Serialize for OpticalCodebook {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let mut state = serializer.serialize_struct("OpticalCodebook", 3)?;
        state.serialize_field(
            "seed_derivation",
            match self.registration {
                Registration::V1 => V1,
                Registration::ExplicitOnly => "explicit-only",
            },
        )?;
        state.serialize_field("config", &self.config)?;

        // Convert BTreeMap to Vec of tuples for serialization
        let seeds_vec: Vec<_> = self.seeds.iter().collect();
        state.serialize_field("seeds", &seeds_vec)?;
        state.end()
    }
}

#[cfg(feature = "serialize")]
impl<'de> Deserialize<'de> for OpticalCodebook {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct CodebookData {
            #[serde(default = "explicit_only")]
            seed_derivation: String,
            config: CodebookConfig,
            seeds: Vec<(SymbolId, u64)>,
        }

        let data = CodebookData::deserialize(deserializer)?;
        let registration = match data.seed_derivation.as_str() {
            V1 => Registration::V1,
            "explicit-only" => Registration::ExplicitOnly,
            _ => {
                return Err(serde::de::Error::custom(
                    OpticalError::UnsupportedSeedVersion,
                ))
            }
        };
        let mut seeds = BTreeMap::new();
        for (symbol, seed) in data.seeds {
            if seeds.insert(symbol, seed).is_some() {
                return Err(serde::de::Error::custom(OpticalError::DuplicateSymbol));
            }
        }
        Ok(Self {
            config: data.config,
            registration,
            seeds,
            cache: BTreeMap::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_seed_wire_v1() {
        let base = 0x0102030405060708u64;
        let x = SymbolId::from("X");
        assert_eq!(
            seed_octets(base, &x).collect::<Vec<_>>(),
            [8, 7, 6, 5, 4, 3, 2, 1, 0x58, 0xff]
        );
        assert_eq!(
            OpticalCodebook::derive_seed_v1(base.swap_bytes(), &x),
            0x8ff883bd769f9f50
        );
        for (name, expected) in [
            ("X", 0x6ad4880886c80eb8),
            ("", 0x9604b6611f7f825e),
            ("é", 0x4a6d5e7abfceffca),
            ("e\u{301}", 0xde815b99afe883b0),
            ("x\0y", 0x1980ad7cc618c3a1),
        ] {
            assert_eq!(
                OpticalCodebook::derive_seed_v1(base, &name.into()),
                expected
            );
        }
    }

    #[cfg(feature = "serialize")]
    #[test]
    fn authoritative_checkpoint_modes() {
        let legacy = r#"{"config":{"dimensions":[2,1],"base_seed":72623859790382856},"seeds":[["X",18446744073709551614]]}"#;
        let mut b: OpticalCodebook = serde_json::from_str(legacy).unwrap();
        let x = SymbolId::from("X");
        let field = b.get(&x).unwrap().clone();
        let roundtrip = |b: &OpticalCodebook, tag: &str| {
            let wire = serde_json::to_value(b).unwrap();
            assert_eq!(wire["seed_derivation"], tag);
            assert_eq!(wire["seeds"][0][1].as_u64(), Some(u64::MAX - 1));
            assert!(wire.get("cache").is_none());
            serde_json::from_value::<OpticalCodebook>(wire).unwrap()
        };
        let mut b = roundtrip(&b, "explicit-only");
        assert_eq!(
            b.register(x.clone()),
            Err(OpticalError::SeedProtocolRequired)
        );
        assert_eq!(
            b.register_all(["Y".into(), "Z".into()]),
            Err(OpticalError::SeedProtocolRequired)
        );
        assert_eq!(b.len(), 1);
        b.import_seeds(b.export_seeds());
        assert_eq!(b.register_all([]), Err(OpticalError::SeedProtocolRequired));
        b.register_with_seed(x.clone(), u64::MAX - 1);
        assert_eq!(b.get(&x), Some(&field));
        b.enable_v1_registration();
        assert_eq!(b.get(&x), Some(&field));
        let mut b = roundtrip(&b, "fnv1a64-le-utf8-ff-v1");
        assert_eq!(b.get(&x), Some(&field));
        b.register(x.clone()).unwrap();
        assert_eq!(b.get_seed(&x), Some(0x6ad4880886c80eb8));
        assert_ne!(b.get(&x), Some(&field));
        b.register_all(["Y".into(), "Z".into()]).unwrap();
        b.import_seeds([(x.clone(), u64::MAX - 1)].into());
        assert_eq!(b.len(), 1);
        assert_eq!(b.get(&x), Some(&field));
        for (wire, reason) in [
            (
                legacy.replace("\"seeds\"", "\"seed_derivation\":\"v7\",\"seeds\""),
                "UnsupportedSeedVersion",
            ),
            (
                legacy.replace("[[\"X\"", "[[\"X\",0],[\"X\""),
                "DuplicateSymbol",
            ),
        ] {
            assert!(serde_json::from_str::<OpticalCodebook>(&wire)
                .err()
                .unwrap()
                .to_string()
                .contains(reason));
        }
    }

    #[test]
    fn test_symbol_id() {
        let id1 = SymbolId::new("AGENT");
        let id2: SymbolId = "AGENT".into();
        let id3: SymbolId = String::from("AGENT").into();

        assert_eq!(id1, id2);
        assert_eq!(id2, id3);
        assert_eq!(id1.as_str(), "AGENT");
    }

    #[test]
    fn test_codebook_registration() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        assert!(codebook.is_empty());

        codebook.register("AGENT".into()).unwrap();
        codebook.register("ACTION".into()).unwrap();

        assert_eq!(codebook.len(), 2);
        assert!(codebook.contains(&"AGENT".into()));
        assert!(codebook.contains(&"ACTION".into()));
        assert!(!codebook.contains(&"UNKNOWN".into()));
    }

    #[test]
    fn test_codebook_deterministic() {
        let config = CodebookConfig::new((64, 64), 12345).unwrap();

        let mut codebook1 = OpticalCodebook::new(config.clone()).unwrap();
        let mut codebook2 = OpticalCodebook::new(config).unwrap();

        codebook1.register("AGENT".into()).unwrap();
        codebook2.register("AGENT".into()).unwrap();

        let field1 = codebook1.get(&"AGENT".into()).unwrap();
        let field2 = codebook2.get(&"AGENT".into()).unwrap();

        // Should be identical
        assert_eq!(field1.scalars(), field2.scalars());
        assert_eq!(field1.bivectors(), field2.bivectors());
    }

    #[test]
    fn test_codebook_different_symbols() {
        let config = CodebookConfig::new((64, 64), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register("AGENT".into()).unwrap();
        codebook.register("ACTION".into()).unwrap();

        let field1 = codebook.get(&"AGENT".into()).unwrap().clone();
        let field2 = codebook.get(&"ACTION".into()).unwrap();

        // Should be different
        assert_ne!(field1.scalars(), field2.scalars());
    }

    #[test]
    fn test_codebook_caching() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register("AGENT".into()).unwrap();

        // First access generates and caches
        let field1_ptr = codebook.get(&"AGENT".into()).unwrap() as *const _;

        // Second access should return cached
        let field2_ptr = codebook.get(&"AGENT".into()).unwrap() as *const _;

        assert_eq!(field1_ptr, field2_ptr);
    }

    #[test]
    fn test_codebook_clear_cache() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register("AGENT".into()).unwrap();
        let _ = codebook.get(&"AGENT".into()); // Populate cache

        codebook.clear_cache();

        // Symbol should still be registered
        assert!(codebook.contains(&"AGENT".into()));

        // But cache should be cleared (new pointer on next access)
        let _ = codebook.get(&"AGENT".into());
    }

    #[test]
    fn test_export_import_seeds() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook1 = OpticalCodebook::new(config.clone()).unwrap();

        codebook1.register("AGENT".into()).unwrap();
        codebook1.register("ACTION".into()).unwrap();
        let _ = codebook1.get(&"AGENT".into()); // Populate cache

        // Export
        let seeds = codebook1.export_seeds();

        // Import into fresh codebook
        let mut codebook2 = OpticalCodebook::new(config).unwrap();
        codebook2.import_seeds(seeds);

        // Should regenerate same fields
        let field1 = codebook1.generate(&"AGENT".into()).unwrap();
        let field2 = codebook2.get(&"AGENT".into()).unwrap();

        assert_eq!(field1.scalars(), field2.scalars());
    }

    #[test]
    fn test_register_with_seed() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register_with_seed("CUSTOM".into(), 99999);

        assert_eq!(codebook.get_seed(&"CUSTOM".into()), Some(99999));
    }

    #[test]
    fn test_remove() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register("AGENT".into()).unwrap();
        assert!(codebook.contains(&"AGENT".into()));

        assert!(codebook.remove(&"AGENT".into()));
        assert!(!codebook.contains(&"AGENT".into()));

        // Removing non-existent returns false
        assert!(!codebook.remove(&"UNKNOWN".into()));
    }

    #[test]
    fn test_symbols_iterator() {
        let config = CodebookConfig::new((32, 32), 12345).unwrap();
        let mut codebook = OpticalCodebook::new(config).unwrap();

        codebook.register("ALPHA".into()).unwrap();
        codebook.register("BETA".into()).unwrap();
        codebook.register("GAMMA".into()).unwrap();

        let symbols: Vec<_> = codebook.symbols().collect();
        assert_eq!(symbols.len(), 3);

        // BTreeMap is ordered, so symbols should be sorted
        assert_eq!(symbols[0].as_str(), "ALPHA");
        assert_eq!(symbols[1].as_str(), "BETA");
        assert_eq!(symbols[2].as_str(), "GAMMA");
    }
}
