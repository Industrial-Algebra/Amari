//! Optical rotor field representation.
//!
//! A spatially-discretized rotor field representing an optical wavefront
//! in the even subalgebra of Cl(2,0).

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use super::{field_area, index, OpticalError};

#[cfg(feature = "serialize")]
use serde::{Deserialize, Serialize};

/// Maximum admitted drift of a stored rotor direction from unit length.
///
/// `hypot` is evaluated in f64 so the tolerance is well above the f32
/// rounding budget of `(cos φ, sin φ)` and far below any gross corruption.
const ROTOR_NORM_TOLERANCE: f64 = 2e-7;

/// Convert a phase in radians to the stored rotor `(cos φ, sin φ)`.
///
/// The trigonometry is evaluated in f64 and rounded once to f32 so that the
/// stored pair satisfies the unit-length admission law even for extreme
/// finite phases.
fn phase_rotor(phase: f32) -> (f32, f32) {
    let phase = phase as f64;
    (phase.cos() as f32, phase.sin() as f32)
}

/// A rotor field discretized on a 2D grid.
///
/// Each point holds an element of the even subalgebra of Cl(2,0),
/// which is isomorphic to the complex numbers.
///
/// # Memory Layout
///
/// Memory layout optimized for SIMD: separate arrays per grade.
/// - `scalar`: cos(φ) terms (grade-0)
/// - `bivector`: sin(φ)·e₁₂ coefficients (grade-2)
/// - `amplitude`: Separate amplitude envelope
///
/// # Shape and storage law
///
/// Both grid axes must be positive and their product must be representable as
/// an f32 storage layout ([`OpticalError::EmptyDimension`],
/// [`OpticalError::SizeOverflow`]). Every component array must be exactly that
/// area long ([`OpticalError::LengthMismatch`]); every entry must be finite
/// ([`OpticalError::NonFinite`]); every envelope must be nonnegative
/// ([`OpticalError::NegativeAmplitude`]); and every stored rotor must be unit
/// length within an absolute tolerance of `2e-7` ([`OpticalError::InvalidRotor`]).
/// Pixel coordinates are checked against the receiver shape before flattening
/// ([`OpticalError::OutOfBounds`]).
///
/// # Mathematical Background
///
/// The even subalgebra of Cl(2,0) has basis {1, e₁₂} where (e₁₂)² = -1.
/// This is isomorphic to complex numbers via:
///
/// ```text
/// z = a + bi  ↔  R = a + b·e₁₂
/// ```
///
/// A rotor R = cos(φ) + sin(φ)·e₁₂ = exp(φ·e₁₂) represents a rotation
/// by angle 2φ in the e₁-e₂ plane.
/// Safe code cannot obtain a mutable coefficient slice (`no_mutable_escape`).
///
/// ```compile_fail,E0599
/// use amari_holographic::optical::OpticalRotorField;
/// fn no_mutable_escape(f: &mut OpticalRotorField) { f.scalars_mut()[0] = 2.; }
/// ```
///
/// ```compile_fail,E0599
/// use amari_holographic::optical::OpticalRotorField;
/// fn no_mutable_escape(f: &mut OpticalRotorField) { f.bivectors_mut()[0] = 2.; }
/// ```
///
/// ```compile_fail,E0599
/// use amari_holographic::optical::OpticalRotorField;
/// fn no_mutable_escape(f: &mut OpticalRotorField) { f.amplitudes_mut()[0] = 2.; }
/// ```
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serialize", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serialize", serde(try_from = "FieldWire"))]
pub struct OpticalRotorField {
    /// Scalar parts: cos(φ) terms
    pub(crate) scalar: Vec<f32>,
    /// Bivector parts: sin(φ)·e₁₂ coefficients
    pub(crate) bivector: Vec<f32>,
    /// Amplitude envelope (separate from phase)
    pub(crate) amplitude: Vec<f32>,
    /// Grid dimensions (width, height)
    pub(crate) dimensions: (usize, usize),
}

#[cfg(feature = "serialize")]
#[derive(Deserialize)]
struct FieldWire {
    scalar: Vec<f32>,
    bivector: Vec<f32>,
    amplitude: Vec<f32>,
    dimensions: (usize, usize),
}
#[cfg(feature = "serialize")]
impl TryFrom<FieldWire> for OpticalRotorField {
    type Error = OpticalError;
    fn try_from(w: FieldWire) -> Result<Self, Self::Error> {
        Self::from_components(w.scalar, w.bivector, w.amplitude, w.dimensions)
    }
}

/// Admit an arithmetic envelope without erasing a nonzero value on narrowing.
pub(super) fn envelope(value: f64) -> Result<f32, OpticalError> {
    let rounded = value as f32;
    if !rounded.is_finite() || value < 0.0 || (value != 0.0 && rounded == 0.0) {
        Err(OpticalError::Unrepresentable)
    } else {
        Ok(rounded)
    }
}

impl OpticalRotorField {
    pub(super) fn direction(&self, i: usize) -> (f64, f64) {
        let (s, b) = (f64::from(self.scalar[i]), f64::from(self.bivector[i]));
        let norm = s.hypot(b);
        (s / norm, b / norm)
    }

    /// Checked constructor from stored subalgebra components.
    ///
    /// This is the single validated ingress for already-separated scalar,
    /// bivector and envelope arrays. [`Self::new`] funnels through it, and the
    /// restore path specified by H4/U5 uses it to admit wire data.
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::EmptyDimension`] or
    /// [`OpticalError::SizeOverflow`] for an inadmissible shape, then
    /// [`OpticalError::LengthMismatch`], [`OpticalError::NonFinite`],
    /// [`OpticalError::NegativeAmplitude`] or [`OpticalError::InvalidRotor`]
    /// for inadmissible storage.
    pub(super) fn from_components(
        scalar: Vec<f32>,
        bivector: Vec<f32>,
        amplitude: Vec<f32>,
        dimensions: (usize, usize),
    ) -> Result<Self, OpticalError> {
        let n = field_area(dimensions)?;
        if scalar.len() != n || bivector.len() != n || amplitude.len() != n {
            return Err(OpticalError::LengthMismatch);
        }
        if scalar.iter().any(|v| !v.is_finite())
            || bivector.iter().any(|v| !v.is_finite())
            || amplitude.iter().any(|v| !v.is_finite())
        {
            return Err(OpticalError::NonFinite);
        }
        if amplitude.iter().any(|a| *a < 0.0) {
            return Err(OpticalError::NegativeAmplitude);
        }
        for i in 0..n {
            let norm = (scalar[i] as f64).hypot(bivector[i] as f64);
            if (norm - 1.0).abs() > ROTOR_NORM_TOLERANCE {
                return Err(OpticalError::InvalidRotor);
            }
        }

        Ok(Self {
            scalar,
            bivector,
            amplitude,
            dimensions,
        })
    }

    /// Create from explicit phase and amplitude arrays.
    ///
    /// # Arguments
    ///
    /// * `phase` - Phase values in radians
    /// * `amplitude` - Nonnegative amplitude values
    /// * `dimensions` - Grid dimensions (width, height)
    ///
    /// # Errors
    ///
    /// Returns the shape, storage or value error described on the type.
    pub fn new(
        phase: Vec<f32>,
        amplitude: Vec<f32>,
        dimensions: (usize, usize),
    ) -> Result<Self, OpticalError> {
        let n = field_area(dimensions)?;
        if phase.len() != n || amplitude.len() != n {
            return Err(OpticalError::LengthMismatch);
        }
        if phase.iter().any(|p| !p.is_finite()) {
            return Err(OpticalError::NonFinite);
        }

        let mut scalar = Vec::with_capacity(n);
        let mut bivector = Vec::with_capacity(n);
        for &p in &phase {
            let (s, b) = phase_rotor(p);
            scalar.push(s);
            bivector.push(b);
        }

        Self::from_components(scalar, bivector, amplitude, dimensions)
    }

    /// Create from phase array with uniform amplitude of 1.0.
    ///
    /// # Arguments
    ///
    /// * `phase` - Phase values in radians
    /// * `dimensions` - Grid dimensions (width, height)
    ///
    /// # Errors
    ///
    /// Returns the shape, storage or value error described on the type.
    pub fn from_phase(phase: Vec<f32>, dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        let n = field_area(dimensions)?;
        if phase.len() != n {
            return Err(OpticalError::LengthMismatch);
        }
        if phase.iter().any(|p| !p.is_finite()) {
            return Err(OpticalError::NonFinite);
        }
        let amplitude = vec![1.0; n];
        Self::new(phase, amplitude, dimensions)
    }

    /// Create with random phase (deterministic from seed).
    ///
    /// Uses ChaCha8 RNG for reproducible random number generation.
    /// Phases are uniformly distributed in [0, 2π).
    ///
    /// # Arguments
    ///
    /// * `dimensions` - Grid dimensions (width, height)
    /// * `seed` - Random seed for deterministic generation
    ///
    /// # Errors
    ///
    /// Returns the shape or storage error described on the type. The shape is
    /// admitted before any size-dependent generation begins.
    pub fn random(dimensions: (usize, usize), seed: u64) -> Result<Self, OpticalError> {
        use rand::RngExt;

        let n = field_area(dimensions)?;
        let mut rng = ChaCha8Rng::seed_from_u64(seed);

        let phase: Vec<f32> = (0..n)
            .map(|_| rng.random::<f32>() * std::f32::consts::TAU)
            .collect();

        Self::from_phase(phase, dimensions)
    }

    /// Create uniform field (constant phase and amplitude).
    ///
    /// # Arguments
    ///
    /// * `phase` - Uniform phase value in radians
    /// * `amplitude` - Uniform nonnegative amplitude value
    /// * `dimensions` - Grid dimensions (width, height)
    ///
    /// # Errors
    ///
    /// Returns the shape or value error described on the type. Values are
    /// admitted before the storage is allocated.
    pub fn uniform(
        phase: f32,
        amplitude: f32,
        dimensions: (usize, usize),
    ) -> Result<Self, OpticalError> {
        let n = field_area(dimensions)?;
        if !phase.is_finite() || !amplitude.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        if amplitude < 0.0 {
            return Err(OpticalError::NegativeAmplitude);
        }
        Self::new(vec![phase; n], vec![amplitude; n], dimensions)
    }

    /// Create an identity field (phase = 0 everywhere, amplitude = 1).
    ///
    /// The identity rotor is R = 1 + 0·e₁₂ = 1.
    ///
    /// # Errors
    ///
    /// Returns the shape or storage error described on the type.
    pub fn identity(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        Self::uniform(0.0, 1.0, dimensions)
    }

    /// Grid dimensions (width, height).
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Total number of points in the field.
    pub fn len(&self) -> usize {
        self.dimensions.0 * self.dimensions.1
    }

    /// Check if the field is empty.
    ///
    /// A constructed field always has a positive area, so this is always
    /// `false`; it exists for slice-like ergonomics.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Write the phase and envelope of a single pixel.
    ///
    /// Both values are admitted before anything is stored, and coordinates are
    /// checked against the receiver shape before the flat index is formed, so
    /// a rejected write leaves every stored component unchanged.
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when `x >= width || y >= height`,
    /// [`OpticalError::NonFinite`] for a non-finite phase or amplitude, and
    /// [`OpticalError::NegativeAmplitude`] for an envelope below zero.
    pub fn set_pixel(
        &mut self,
        x: usize,
        y: usize,
        phase: f32,
        amplitude: f32,
    ) -> Result<(), OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        if !phase.is_finite() || !amplitude.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        if amplitude < 0.0 {
            return Err(OpticalError::NegativeAmplitude);
        }
        let (s, b) = phase_rotor(phase);
        self.scalar[idx] = s;
        self.bivector[idx] = b;
        self.amplitude[idx] = amplitude;
        Ok(())
    }

    /// Extract phase at a point (in radians, range [-π, π]).
    ///
    /// # Arguments
    ///
    /// * `x` - X coordinate (column)
    /// * `y` - Y coordinate (row)
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn phase_at(&self, x: usize, y: usize) -> Result<f32, OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        Ok(self.bivector[idx].atan2(self.scalar[idx]))
    }

    /// Extract amplitude at a point.
    ///
    /// # Arguments
    ///
    /// * `x` - X coordinate (column)
    /// * `y` - Y coordinate (row)
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn amplitude_at(&self, x: usize, y: usize) -> Result<f32, OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        Ok(self.amplitude[idx])
    }

    /// Extract the rotor at a specific point.
    ///
    /// Returns (scalar, bivector, amplitude) tuple.
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn rotor_at(&self, x: usize, y: usize) -> Result<(f32, f32, f32), OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        Ok((self.scalar[idx], self.bivector[idx], self.amplitude[idx]))
    }

    /// Raw access to scalar components (for SIMD operations).
    pub fn scalars(&self) -> &[f32] {
        &self.scalar
    }

    /// Raw access to bivector components (for SIMD operations).
    pub fn bivectors(&self) -> &[f32] {
        &self.bivector
    }

    /// Raw access to amplitudes (for SIMD operations).
    pub fn amplitudes(&self) -> &[f32] {
        &self.amplitude
    }

    /// Compute the total energy (sum of squared amplitudes) in f64.
    pub fn total_energy(&self) -> f64 {
        self.amplitude
            .iter()
            .map(|a| f64::from(*a) * f64::from(*a))
            .sum()
    }

    /// Normalize the field so total energy equals 1.
    ///
    /// Only the envelope is rescaled; stored rotor directions are untouched.
    /// A failed normalization leaves the field unchanged.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ZeroNorm`] when every envelope is zero, and
    /// [`OpticalError::Unrepresentable`] when a nonzero normalized pixel would round to zero.
    pub fn normalize(&mut self) -> Result<(), OpticalError> {
        let energy = self.total_energy();
        if energy == 0.0 {
            return Err(OpticalError::ZeroNorm);
        }
        let norm = energy.sqrt();
        self.amplitude = self
            .amplitude
            .iter()
            .map(|&a| envelope(f64::from(a) / norm))
            .collect::<Result<_, _>>()?;
        Ok(())
    }

    /// Create a normalized copy of the field.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Self::normalize`].
    pub fn normalized(&self) -> Result<Self, OpticalError> {
        let mut result = self.clone();
        result.normalize()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

    #[test]
    fn test_from_phase() {
        let phases = vec![0.0, FRAC_PI_4, FRAC_PI_2, PI];
        let field = OpticalRotorField::from_phase(phases.clone(), (4, 1)).unwrap();

        assert_eq!(field.dimensions(), (4, 1));
        assert_eq!(field.len(), 4);

        // Check phases are preserved (handling ±π equivalence)
        for (i, &p) in phases.iter().enumerate() {
            let extracted = field.phase_at(i, 0).unwrap();
            let diff = (extracted - p).abs();
            // Handle wrap-around at ±π
            let wrapped_diff = diff.min(TAU - diff);
            assert!(
                wrapped_diff < 1e-5,
                "Phase mismatch at {}: {} vs {}",
                i,
                extracted,
                p
            );
        }

        // Check amplitudes are 1.0
        for i in 0..4 {
            assert!((field.amplitude_at(i, 0).unwrap() - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn test_random_deterministic() {
        let field1 = OpticalRotorField::random((16, 16), 42).unwrap();
        let field2 = OpticalRotorField::random((16, 16), 42).unwrap();

        assert_eq!(field1.scalars(), field2.scalars());
        assert_eq!(field1.bivectors(), field2.bivectors());

        // Different seed should produce different result
        let field3 = OpticalRotorField::random((16, 16), 43).unwrap();
        assert_ne!(field1.scalars(), field3.scalars());
    }

    #[test]
    fn test_uniform() {
        let field = OpticalRotorField::uniform(FRAC_PI_4, 0.5, (8, 8)).unwrap();

        assert_eq!(field.dimensions(), (8, 8));
        assert_eq!(field.len(), 64);

        for y in 0..8 {
            for x in 0..8 {
                assert!((field.phase_at(x, y).unwrap() - FRAC_PI_4).abs() < 1e-6);
                assert!((field.amplitude_at(x, y).unwrap() - 0.5).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn test_identity() {
        let field = OpticalRotorField::identity((4, 4)).unwrap();

        for y in 0..4 {
            for x in 0..4 {
                assert!((field.phase_at(x, y).unwrap()).abs() < 1e-6);
                assert!((field.amplitude_at(x, y).unwrap() - 1.0).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn test_rotor_normalization() {
        // Rotors should be unit normalized: scalar² + bivector² = 1
        let field = OpticalRotorField::random((32, 32), 12345).unwrap();

        for i in 0..field.len() {
            let s = field.scalars()[i];
            let b = field.bivectors()[i];
            let norm_sq = f64::from(s) * f64::from(s) + f64::from(b) * f64::from(b);
            assert!(
                (norm_sq - 1.0).abs() < 2e-7,
                "Rotor not normalized at {}: {}",
                i,
                norm_sq
            );
        }
    }

    #[test]
    fn test_phase_wrap() {
        // Test that phase correctly wraps from atan2
        let phases = vec![-PI, -FRAC_PI_2, 0.0, FRAC_PI_2, PI - 0.001];
        let field = OpticalRotorField::from_phase(phases.clone(), (5, 1)).unwrap();

        for (i, &p) in phases.iter().enumerate() {
            let extracted = field.phase_at(i, 0).unwrap();
            // Handle wrap-around at ±π
            let diff = (extracted - p).abs();
            let wrapped_diff = (TAU - diff).abs().min(diff);
            assert!(
                wrapped_diff < 1e-5,
                "Phase mismatch at {}: {} vs {}",
                i,
                extracted,
                p
            );
        }
    }

    #[test]
    fn test_normalize() {
        let mut field = OpticalRotorField::uniform(0.0, 2.0, (4, 4)).unwrap();
        let original_energy = field.total_energy();
        assert!((original_energy - 64.0).abs() < 1e-6);

        field.normalize().unwrap();
        assert!((field.total_energy() - 1.0).abs() < 1e-6);
    }
}
