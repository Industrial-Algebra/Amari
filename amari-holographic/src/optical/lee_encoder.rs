//! Lee hologram encoder using geometric algebra.
//!
//! The Lee method encodes complex optical fields as binary patterns
//! by modulating with a spatial carrier frequency and thresholding.
//!
//! In geometric algebra terms, the carrier is a rotor field varying
//! linearly in space:
//!
//! ```text
//! Carrier(x) = exp(2π·f_c·x · e₁₂)
//!            = cos(2π·f_c·x) + sin(2π·f_c·x)·e₁₂
//! ```

use super::field_area;
use super::hologram::BinaryHologram;
use super::rotor_field::OpticalRotorField;
use super::OpticalError;

#[cfg(feature = "serialize")]
use serde::{Deserialize, Serialize};

/// Configuration for Lee hologram encoding.
///
/// The grid shape is admitted by the checked constructors; the fields are
/// private so an invalid shape cannot be installed afterwards.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serialize", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serialize", serde(try_from = "LeeConfigWire"))]
pub struct LeeEncoderConfig {
    /// Carrier spatial frequency (cycles per pixel).
    ///
    /// Higher frequency increases phase resolution but requires
    /// finer spatial resolution. Typical values: 0.1 to 0.5.
    carrier_frequency: f32,

    /// Carrier direction angle (radians, 0 = horizontal).
    ///
    /// The carrier wave propagates in this direction.
    /// 0 = horizontal (x direction), π/2 = vertical (y direction).
    carrier_angle: f32,

    /// Grid dimensions (width, height).
    dimensions: (usize, usize),
}

#[cfg(feature = "serialize")]
#[derive(Deserialize)]
struct LeeConfigWire {
    carrier_frequency: f32,
    carrier_angle: f32,
    dimensions: (usize, usize),
}
#[cfg(feature = "serialize")]
impl TryFrom<LeeConfigWire> for LeeEncoderConfig {
    type Error = OpticalError;
    fn try_from(w: LeeConfigWire) -> Result<Self, Self::Error> {
        Self::with_angle(w.dimensions, w.carrier_frequency, w.carrier_angle)
    }
}

impl LeeEncoderConfig {
    /// Create a new configuration with default carrier angle (horizontal).
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::EmptyDimension`] if either axis is zero and
    /// [`OpticalError::SizeOverflow`] if the grid area is not representable.
    pub fn new(dimensions: (usize, usize), carrier_frequency: f32) -> Result<Self, OpticalError> {
        Self::checked(dimensions, carrier_frequency, 0.0)
    }

    /// Create configuration with angled carrier.
    ///
    /// # Errors
    ///
    /// As [`LeeEncoderConfig::new`].
    pub fn with_angle(
        dimensions: (usize, usize),
        carrier_frequency: f32,
        carrier_angle: f32,
    ) -> Result<Self, OpticalError> {
        Self::checked(dimensions, carrier_frequency, carrier_angle)
    }

    /// Validate the grid shape before any size-dependent work.
    fn checked(
        dimensions: (usize, usize),
        carrier_frequency: f32,
        carrier_angle: f32,
    ) -> Result<Self, OpticalError> {
        field_area(dimensions)?;
        if !carrier_frequency.is_finite() || !carrier_angle.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        if !(0.0..=0.5).contains(&carrier_frequency) {
            return Err(OpticalError::InvalidCarrier);
        }
        Ok(Self {
            carrier_frequency,
            carrier_angle,
            dimensions,
        })
    }

    /// Carrier spatial frequency (cycles per pixel).
    pub fn carrier_frequency(&self) -> f32 {
        self.carrier_frequency
    }

    /// Carrier direction angle (radians, 0 = horizontal).
    pub fn carrier_angle(&self) -> f32 {
        self.carrier_angle
    }

    /// Grid dimensions (width, height).
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }
}

/// Lee hologram encoder using geometric algebra.
///
/// Encodes optical rotor fields as binary patterns suitable for
/// display on DMD (digital micromirror device) or similar binary
/// spatial light modulators.
///
/// The positive carrier order of an ideal 0/1 amplitude mask is
/// `exp(iφ) sin(πD)/π`. Amplitude mode selects the narrow duty arc
/// `D=asin(A)/π`; duty mode takes that width directly. One order's ideal
/// power is relative to unit incident intensity, not transmitted power.
///
/// This is an encoder, not a decoder. For a positive horizontal carrier `f`
/// and baseband half-width `W`, even avoiding DC and Nyquist requires
/// `W < min(f, 0.5-f)`. Finite apertures, binary harmonics, DC modulation,
/// off-bin or oblique carriers and aliasing can still mix the orders.
#[derive(Debug)]
pub struct GeometricLeeEncoder {
    config: LeeEncoderConfig,
    /// Pre-computed carrier rotor field
    carrier: OpticalRotorField,
}

impl GeometricLeeEncoder {
    /// Create encoder with specified configuration.
    ///
    /// # Errors
    ///
    /// Propagates shape admission from the config and any rejection of the
    /// computed carrier field (for example a non-finite carrier phase).
    pub fn new(config: LeeEncoderConfig) -> Result<Self, OpticalError> {
        let carrier = Self::compute_carrier(&config)?;
        Ok(Self { config, carrier })
    }

    /// Simple constructor with horizontal carrier.
    ///
    /// # Arguments
    ///
    /// * `dimensions` - Grid dimensions (width, height)
    /// * `carrier_frequency` - Carrier frequency in cycles per pixel
    ///
    /// # Errors
    ///
    /// As [`LeeEncoderConfig::new`] and [`GeometricLeeEncoder::new`].
    pub fn with_frequency(
        dimensions: (usize, usize),
        carrier_frequency: f32,
    ) -> Result<Self, OpticalError> {
        Self::new(LeeEncoderConfig::new(dimensions, carrier_frequency)?)
    }

    /// Compute the carrier rotor field for the given configuration.
    fn compute_carrier(config: &LeeEncoderConfig) -> Result<OpticalRotorField, OpticalError> {
        let (w, h) = config.dimensions;
        let n = field_area(config.dimensions)?;
        let mut phase = Vec::with_capacity(n);

        let cos_angle = config.carrier_angle.cos();
        let sin_angle = config.carrier_angle.sin();

        for y in 0..h {
            for x in 0..w {
                let t = x as f32 * cos_angle + y as f32 * sin_angle;
                let p = std::f32::consts::TAU * config.carrier_frequency * t;
                phase.push(p);
            }
        }

        OpticalRotorField::from_phase(phase, config.dimensions)
    }

    /// Require the exact encoder shape before flattening or indexing.
    fn check_dimensions(&self, field: &OpticalRotorField) -> Result<(), OpticalError> {
        if field.dimensions() != self.config.dimensions {
            return Err(OpticalError::ShapeMismatch);
        }
        Ok(())
    }

    fn validate(values: &[f32], range_error: OpticalError) -> Result<(), OpticalError> {
        if values.iter().any(|x| !x.is_finite()) {
            return Err(OpticalError::NonFinite);
        }
        if values.iter().any(|x| !(0.0..=1.0).contains(x)) {
            return Err(range_error);
        }
        Ok(())
    }

    fn mask(
        &self,
        field: &OpticalRotorField,
        widths: impl Iterator<Item = f64>,
    ) -> Result<BinaryHologram, OpticalError> {
        let (w, h) = self.dimensions();
        let mut mask = BinaryHologram::zeros((w, h))?;
        let (sin, cos) = f64::from(self.config.carrier_angle).sin_cos();
        let omega = std::f64::consts::TAU * f64::from(self.config.carrier_frequency);
        for (i, d) in widths.enumerate() {
            let (x, y) = (i % w, i / w);
            let t = omega * (x as f64 * cos + y as f64 * sin);
            let phi = f64::from(field.bivectors()[i]).atan2(f64::from(field.scalars()[i]));
            if d == 1. || (d != 0. && (t + phi).cos() > (std::f64::consts::PI * d).cos()) {
                mask.set(x, y, true)?;
            }
        }
        Ok(mask)
    }

    /// Encode normalized field amplitude, with positive-order field gain 1/π.
    pub fn encode_amplitude(
        &self,
        field: &OpticalRotorField,
    ) -> Result<BinaryHologram, OpticalError> {
        self.check_dimensions(field)?;
        Self::validate(field.amplitudes(), OpticalError::AmplitudeOutOfRange)?;
        self.mask(
            field,
            field
                .amplitudes()
                .iter()
                .map(|&a| f64::from(a).asin() / std::f64::consts::PI),
        )
    }
    fn check_duty(&self, duty: &[f32]) -> Result<(), OpticalError> {
        if duty.len() != self.carrier.len() {
            return Err(OpticalError::LengthMismatch);
        }
        Self::validate(duty, OpticalError::DutyOutOfRange)
    }
    /// Encode independent pulse widths; the phase field's envelope is ignored.
    pub fn encode_duty(
        &self,
        phase: &OpticalRotorField,
        duty: &[f32],
    ) -> Result<BinaryHologram, OpticalError> {
        self.check_dimensions(phase)?;
        self.check_duty(duty)?;
        self.mask(phase, duty.iter().copied().map(f64::from))
    }
    /// Pixel mean of local ideal one-order power relative to incident intensity.
    pub fn ideal_order_power_amplitude(
        &self,
        field: &OpticalRotorField,
    ) -> Result<f64, OpticalError> {
        self.check_dimensions(field)?;
        Self::validate(field.amplitudes(), OpticalError::AmplitudeOutOfRange)?;
        Ok(field.total_energy() / field.len() as f64 / std::f64::consts::PI.powi(2))
    }
    /// Local ideal one-order power averaged across widths, not measured bin power.
    pub fn ideal_order_power_duty(&self, duty: &[f32]) -> Result<f64, OpticalError> {
        self.check_duty(duty)?;
        let pi = std::f64::consts::PI;
        Ok(duty
            .iter()
            .map(|&d| {
                if d == 0. || d == 1. {
                    0.
                } else {
                    (pi * f64::from(d)).sin().powi(2)
                }
            })
            .sum::<f64>()
            / duty.len() as f64
            / pi.powi(2))
    }

    /// Get encoder configuration.
    pub fn config(&self) -> &LeeEncoderConfig {
        &self.config
    }

    /// Get reference to pre-computed carrier field.
    pub fn carrier(&self) -> &OpticalRotorField {
        &self.carrier
    }

    /// Get encoder dimensions.
    pub fn dimensions(&self) -> (usize, usize) {
        self.config.dimensions
    }

    /// Compute the modulated rotor field (before thresholding).
    ///
    /// This is useful for analysis or visualization.
    ///
    /// # Arguments
    ///
    /// * `field` - Input optical rotor field
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::ShapeMismatch`] if the field shape differs
    /// from the encoder grid.
    pub fn modulate(&self, field: &OpticalRotorField) -> Result<OpticalRotorField, OpticalError> {
        self.check_dimensions(field)?;

        let n = field_area(self.config.dimensions)?;
        let mut phase = Vec::with_capacity(n);

        let c_s = self.carrier.scalars();
        let c_b = self.carrier.bivectors();
        let f_s = field.scalars();
        let f_b = field.bivectors();

        for i in 0..n {
            // Rotor product
            let scalar = c_s[i] * f_s[i] - c_b[i] * f_b[i];
            let bivector = c_s[i] * f_b[i] + c_b[i] * f_s[i];
            phase.push(bivector.atan2(scalar));
        }

        OpticalRotorField::new(phase, field.amplitudes().to_vec(), self.config.dimensions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn test_encoder_creation() {
        let encoder = GeometricLeeEncoder::with_frequency((64, 64), 0.25).unwrap();
        assert_eq!(encoder.dimensions(), (64, 64));
        assert!((encoder.config().carrier_frequency() - 0.25).abs() < 1e-6);
        assert_eq!(encoder.config().carrier_angle(), 0.0);
        assert_eq!(encoder.config().dimensions(), (64, 64));
    }

    #[test]
    fn test_config_rejects_invalid_shapes() {
        assert_eq!(
            LeeEncoderConfig::new((0, 4), 0.25).unwrap_err(),
            OpticalError::EmptyDimension
        );
        assert_eq!(
            LeeEncoderConfig::with_angle((4, 0), 0.25, 0.0).unwrap_err(),
            OpticalError::EmptyDimension
        );
        assert_eq!(
            LeeEncoderConfig::new((usize::MAX / 2 + 1, 2), 0.25).unwrap_err(),
            OpticalError::SizeOverflow
        );
        assert_eq!(
            GeometricLeeEncoder::with_frequency((0, 1), 0.25).unwrap_err(),
            OpticalError::EmptyDimension
        );
    }

    #[test]
    fn test_carrier_computation() {
        let encoder = GeometricLeeEncoder::with_frequency((4, 1), 0.25).unwrap();
        let carrier = encoder.carrier();

        // At x=0, phase should be 0
        assert!(carrier.phase_at(0, 0).unwrap().abs() < 1e-6);

        // At x=1, phase should be 2π * 0.25 = π/2
        let expected = std::f32::consts::FRAC_PI_2;
        assert!(
            (carrier.phase_at(1, 0).unwrap() - expected).abs() < 1e-5,
            "Phase at x=1: {} vs expected {}",
            carrier.phase_at(1, 0).unwrap(),
            expected
        );

        // At x=2, phase should be π (but atan2 may return -π)
        let phase_2 = carrier.phase_at(2, 0).unwrap();
        assert!(
            (phase_2.abs() - PI).abs() < 1e-5,
            "Phase at x=2: {} vs expected ±{}",
            phase_2,
            PI
        );
    }

    #[test]
    fn test_encode_produces_binary() {
        let encoder = GeometricLeeEncoder::with_frequency((128, 128), 0.25).unwrap();
        // Use amplitude 0.5 for reasonable fill factor
        let phase: Vec<f32> = (0..128 * 128)
            .map(|i| {
                use rand::RngExt;
                use rand::SeedableRng;
                let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(42 + i as u64);
                rng.random::<f32>() * std::f32::consts::TAU
            })
            .collect();
        let amplitude = vec![0.5; 128 * 128];
        let field = OpticalRotorField::new(phase, amplitude, (128, 128)).unwrap();

        let hologram = encoder.encode_amplitude(&field).unwrap();

        assert_eq!(hologram.dimensions(), (128, 128));

        // Fill factor should be reasonable (not all 0s or all 1s)
        let fill = hologram.fill_factor();
        assert!(
            (fill - 1. / 6.).abs() < 0.02,
            "Unexpected fill factor: {}",
            fill
        );
    }

    #[test]
    fn test_uniform_field_encoding() {
        let encoder = GeometricLeeEncoder::with_frequency((64, 64), 0.25).unwrap();

        // Uniform phase = 0 field
        let field = OpticalRotorField::uniform(0.0, 0.5, (64, 64)).unwrap();
        let hologram = encoder.encode_amplitude(&field).unwrap();

        // Should produce a regular pattern (carrier-dominated)
        // One sample out of four lies inside the narrow arc.
        let fill = hologram.fill_factor();
        assert!(
            fill == 0.25,
            "Unexpected fill factor for uniform field: {}",
            fill
        );
    }

    #[test]
    fn test_ideal_order_power() {
        let encoder = GeometricLeeEncoder::with_frequency((64, 64), 0.25).unwrap();

        // For uniform amplitude = 0.5, one order receives 0.25/π².
        let field = OpticalRotorField::uniform(0.0, 0.5, (64, 64)).unwrap();
        let efficiency = encoder.ideal_order_power_amplitude(&field).unwrap();

        let expected = 0.25 / std::f64::consts::PI.powi(2);
        assert!(
            (efficiency - expected).abs() < 1e-5,
            "Efficiency {} vs expected {}",
            efficiency,
            expected
        );
    }

    #[test]
    fn test_modulate() {
        let encoder = GeometricLeeEncoder::with_frequency((32, 32), 0.25).unwrap();
        let field = OpticalRotorField::uniform(0.0, 1.0, (32, 32)).unwrap();

        let modulated = encoder.modulate(&field).unwrap();

        // Modulated should have same dimensions
        assert_eq!(modulated.dimensions(), field.dimensions());

        // Amplitudes should be preserved
        assert_eq!(modulated.amplitudes(), field.amplitudes());

        // Phase should be carrier phase (since signal phase is 0)
        for y in 0..32 {
            for x in 0..32 {
                let carrier_phase = encoder.carrier().phase_at(x, y).unwrap();
                let mod_phase = modulated.phase_at(x, y).unwrap();
                let diff = (carrier_phase - mod_phase).abs();
                // Handle wrap-around
                let wrapped_diff = diff.min(std::f32::consts::TAU - diff);
                assert!(
                    wrapped_diff < 1e-5,
                    "Phase mismatch at ({}, {}): {} vs {}",
                    x,
                    y,
                    mod_phase,
                    carrier_phase
                );
            }
        }
    }

    #[test]
    fn test_angled_carrier() {
        use std::f32::consts::FRAC_PI_4;

        let config = LeeEncoderConfig::with_angle((32, 32), 0.25, FRAC_PI_4).unwrap();
        let encoder = GeometricLeeEncoder::new(config).unwrap();

        // For 45 degree angle, phase should increase along both x and y
        let carrier = encoder.carrier();

        // Phase at (1, 1) should be greater than at (1, 0)
        let phase_11 = carrier.phase_at(1, 1).unwrap();
        let phase_10 = carrier.phase_at(1, 0).unwrap();
        assert!(phase_11 > phase_10);
    }

    #[test]
    fn test_dimension_mismatch() {
        let encoder = GeometricLeeEncoder::with_frequency((64, 64), 0.25).unwrap();
        let field = OpticalRotorField::random((32, 32), 42).unwrap();
        assert_eq!(
            encoder.encode_amplitude(&field).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            encoder.encode_duty(&field, &[]).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            encoder.modulate(&field).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            encoder.ideal_order_power_amplitude(&field).unwrap_err(),
            OpticalError::ShapeMismatch
        );
    }

    #[test]
    fn test_equal_area_is_not_equal_shape() {
        let encoder = GeometricLeeEncoder::with_frequency((1, 4), 0.25).unwrap();
        let field = OpticalRotorField::uniform(0.0, 0.5, (2, 2)).unwrap();
        assert_eq!(
            encoder.encode_amplitude(&field).unwrap_err(),
            OpticalError::ShapeMismatch
        );
    }
}
