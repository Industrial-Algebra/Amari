//! Algebra implementation for optical rotor fields.
//!
//! Provides VSA (Vector Symbolic Architecture) operations on optical
//! rotor fields using geometric algebra.

use super::rotor_field::{envelope, OpticalRotorField};
use super::{field_area, OpticalError};

/// Algebra instance for optical rotor fields.
///
/// Provides binding algebra operations on `OpticalRotorField`:
/// - **Binding**: Complex multiplication of the represented directions
///   (phase addition) with the envelope product
/// - **Bundling**: Weighted complex sum, polar-decomposed per pixel
/// - **Similarity**: Normalized inner product over the full complex field
/// - **Conjugate**: Rotor reverse (phase negation), envelope unchanged
/// - **Checked inverse**: Certified reciprocal `conj(u)/A` with identity checks
///
/// # Example
///
/// ```ignore
/// use amari_holographic::optical::{OpticalFieldAlgebra, OpticalRotorField};
/// use std::f32::consts::FRAC_PI_4;
///
/// let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();
///
/// let field_a = OpticalRotorField::random((64, 64), 1).unwrap();
/// let field_b = OpticalRotorField::random((64, 64), 2).unwrap();
///
/// // Binding adds phases
/// let bound = algebra.bind(&field_a, &field_b).unwrap();
///
/// // Checked inverse negates phase and reciprocates the envelope
/// let inv = algebra.checked_inverse(&field_a).unwrap();
///
/// // bind(a, checked_inverse(a)) ≈ identity
/// let identity = algebra.bind(&field_a, &inv).unwrap();
/// assert!((identity.phase_at(0, 0).unwrap()).abs() < 1e-5);
///
/// // Self-similarity is 1.0
/// let sim = algebra.similarity(&field_a, &field_a).unwrap();
/// assert!((sim - 1.0).abs() < 1e-5);
/// ```
#[derive(Clone, Debug)]
pub struct OpticalFieldAlgebra {
    dimensions: (usize, usize),
}

impl OpticalFieldAlgebra {
    /// Create a new algebra for fields of the given dimensions.
    ///
    /// Returns [`OpticalError::EmptyDimension`] if either axis is zero and
    /// [`OpticalError::SizeOverflow`] if the grid area or storage layout is
    /// not representable.
    pub fn new(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        field_area(dimensions)?;
        Ok(Self { dimensions })
    }

    /// Get the dimensions this algebra operates on.
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Total number of pixels.
    pub fn field_size(&self) -> usize {
        // `new` checked the shape, so this product cannot overflow.
        self.dimensions.0 * self.dimensions.1
    }

    fn check_shape(&self, field: &OpticalRotorField) -> Result<(), OpticalError> {
        if field.dimensions() != self.dimensions {
            return Err(OpticalError::ShapeMismatch);
        }
        Ok(())
    }

    /// Create the identity field for this algebra.
    ///
    /// The identity is the field with phase = 0 and amplitude = 1 everywhere.
    /// It satisfies: `bind(x, identity()) = x`.
    pub fn identity(&self) -> OpticalRotorField {
        OpticalRotorField::identity(self.dimensions)
            .expect("algebra dimensions are validated by construction")
    }

    /// Create a random field for this algebra.
    pub fn random(&self, seed: u64) -> OpticalRotorField {
        OpticalRotorField::random(self.dimensions, seed)
            .expect("algebra dimensions are validated by construction")
    }

    /// Binding via rotor multiplication (= phase addition).
    ///
    /// In geometric algebra terms, this is the geometric product of rotors:
    /// ```text
    /// (a_s + a_b·e₁₂)(b_s + b_b·e₁₂) = (a_s·b_s - a_b·b_b) + (a_s·b_b + a_b·b_s)·e₁₂
    /// ```
    ///
    /// This is isomorphic to complex multiplication, which adds phases:
    /// ```text
    /// exp(φ_a · e₁₂) · exp(φ_b · e₁₂) = exp((φ_a + φ_b) · e₁₂)
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::ShapeMismatch`] if either field has dimensions
    /// other than the algebra's checked shape. The arithmetic result is
    /// validated before it is returned, and
    /// [`OpticalError::Unrepresentable`] is returned when the envelope product
    /// overflows or a nonzero product would round to zero.
    pub fn bind(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;

        let n = a.len();
        let mut scalar = Vec::with_capacity(n);
        let mut bivector = Vec::with_capacity(n);
        let mut amplitude = Vec::with_capacity(n);

        let a_amp = a.amplitudes();
        let b_amp = b.amplitudes();

        for i in 0..n {
            // Complex multiplication of the represented directions.
            let (x, y) = a.direction(i);
            let (u, v) = b.direction(i);
            let (s, bv) = (x * u - y * v, x * v + y * u);
            let norm = s.hypot(bv);
            // Reproject the product direction separately from the envelope.
            scalar.push((s / norm) as f32);
            bivector.push((bv / norm) as f32);
            // Envelopes multiply; narrowing is checked for overflow/underflow.
            amplitude.push(envelope(f64::from(a_amp[i]) * f64::from(b_amp[i]))?);
        }

        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions)
    }

    /// Bundling via weighted rotor sum.
    ///
    /// Computes the weighted complex sum of the represented coefficients:
    /// ```text
    /// z_sum = Σ wᵢ · Aᵢ · uᵢ
    /// ```
    ///
    /// Each pixel is polar-decomposed into a unit direction and a nonnegative
    /// envelope, with no fixed tiny-signal floor. An exactly-zero resultant
    /// becomes the identity direction `(1, 0)` with envelope zero.
    ///
    /// # Arguments
    ///
    /// * `elements` - Fields to bundle
    /// * `weights` - Weights for each field
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::LengthMismatch`] if `elements` and `weights`
    /// differ in length, [`OpticalError::EmptyInput`] for an empty bundle,
    /// [`OpticalError::ShapeMismatch`] for a field with the wrong dimensions,
    /// [`OpticalError::NonFinite`] for a non-finite weight, and
    /// [`OpticalError::Unrepresentable`] when a nonzero resultant envelope
    /// overflows or would round to zero.
    pub fn bundle(
        &self,
        elements: &[OpticalRotorField],
        weights: &[f32],
    ) -> Result<OpticalRotorField, OpticalError> {
        if elements.len() != weights.len() {
            return Err(OpticalError::LengthMismatch);
        }
        if elements.is_empty() {
            return Err(OpticalError::EmptyInput);
        }

        for e in elements {
            self.check_shape(e)?;
        }

        let n = elements[0].len();
        // Accumulate the full complex sum in f64, with signed weights.
        let mut real = vec![0.0f64; n];
        let mut imag = vec![0.0f64; n];

        for (elem, &w) in elements.iter().zip(weights) {
            if !w.is_finite() {
                return Err(OpticalError::NonFinite);
            }
            let weight = f64::from(w);
            let amp = elem.amplitudes();
            for i in 0..n {
                let (s, b) = elem.direction(i);
                let scaled = weight * f64::from(amp[i]);
                real[i] += scaled * s;
                imag[i] += scaled * b;
            }
        }

        let mut scalar = Vec::with_capacity(n);
        let mut bivector = Vec::with_capacity(n);
        let mut amplitude = Vec::with_capacity(n);

        // Polar-decompose each pixel with no fixed tiny-signal floor.
        for i in 0..n {
            let r = real[i].hypot(imag[i]);
            if r == 0.0 {
                scalar.push(1.0);
                bivector.push(0.0);
                amplitude.push(0.0);
            } else {
                scalar.push((real[i] / r) as f32);
                bivector.push((imag[i] / r) as f32);
                amplitude.push(envelope(r)?);
            }
        }

        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions)
    }

    /// Bundle with uniform weights.
    ///
    /// Convenience method that bundles with equal weights (1/n).
    pub fn bundle_uniform(
        &self,
        elements: &[OpticalRotorField],
    ) -> Result<OpticalRotorField, OpticalError> {
        if elements.is_empty() {
            return Err(OpticalError::EmptyInput);
        }
        let weight = 1.0 / elements.len() as f32;
        let weights = vec![weight; elements.len()];
        self.bundle(elements, &weights)
    }

    /// Similarity via the normalized complex inner product.
    ///
    /// With `z_i = A_i·u_i` written per pixel, computes in `f64`:
    /// ```text
    /// sim(a, b) = Re Σ conj(z_a) z_b / (sqrt(Σ A_a²) · sqrt(Σ A_b²))
    /// ```
    ///
    /// # Properties
    ///
    /// - `similarity(a, a) = 1.0` for any nonzero field
    /// - Antipodal phase fields give `-1.0`; quadrature gives `0.0`
    /// - Random fields have near-zero similarity (quasi-orthogonal)
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::ShapeMismatch`] if either field has dimensions
    /// other than the algebra's checked shape, and
    /// [`OpticalError::ZeroNorm`] when either field has zero total energy
    /// (there is no fixed norm floor).
    pub fn similarity(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> Result<f32, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;

        let n = a.len();
        let mut sum = 0.0f64;
        let mut norm_a = 0.0f64;
        let mut norm_b = 0.0f64;

        let a_amp = a.amplitudes();
        let b_amp = b.amplitudes();

        for i in 0..n {
            // Re(z_a^* z_b) = A_a A_b Re(u_a^* u_b), with z = A u.
            let (ax, ay) = a.direction(i);
            let (bx, by) = b.direction(i);
            let aa = f64::from(a_amp[i]);
            let bb = f64::from(b_amp[i]);
            sum += aa * bb * (ax * bx + ay * by);
            norm_a += aa * aa;
            norm_b += bb * bb;
        }

        if norm_a == 0.0 || norm_b == 0.0 {
            return Err(OpticalError::ZeroNorm);
        }
        let denom = norm_a.sqrt() * norm_b.sqrt();
        if denom == 0.0 || !denom.is_finite() || !sum.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        // Rounding can only push a normalized inner product just outside
        // [-1, 1]; clamp so every successful result is a valid cosine.
        let result = (sum / denom).clamp(-1.0, 1.0);
        if !result.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        Ok(result as f32)
    }

    /// Conjugate via rotor reverse (= phase negation).
    ///
    /// The reverse of a rotor negates its bivector part:
    /// ```text
    /// (a_s + a_b·e₁₂)† = a_s - a_b·e₁₂
    /// ```
    ///
    /// Writing a field as `z = A·u`, conjugation maps `(u, A) → (conj(u), A)`:
    /// the represented direction is reversed but the envelope is unchanged.
    /// This is an adjoint, not a reciprocal; see [`Self::checked_inverse`] for
    /// the operation that also inverts the envelope.
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::ShapeMismatch`] for a field with dimensions
    /// other than the algebra's checked shape.
    pub fn conjugate(&self, field: &OpticalRotorField) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(field)?;
        let bivector = field.bivectors().iter().map(|&b| -b).collect();
        OpticalRotorField::from_components(
            field.scalars().to_vec(),
            bivector,
            field.amplitudes().to_vec(),
            self.dimensions,
        )
    }

    /// Certified reciprocal: `(u, A) → (conj(u), 1/A)` per pixel.
    ///
    /// Unlike [`Self::conjugate`], this also inverts the envelope, so both
    /// `bind(key, checked_inverse(key))` and `bind(checked_inverse(key), key)`
    /// reproduce the identity `1 + 0i` within the certified residual.
    ///
    /// # Errors
    ///
    /// - [`OpticalError::ShapeMismatch`] for the wrong receiver shape;
    /// - [`OpticalError::SingularEnvelope`] for any exactly-zero envelope
    ///   pixel (there is no epsilon singularity cutoff);
    /// - [`OpticalError::Unrepresentable`] when `1/A` overflows or when a
    ///   nonzero reciprocal would round to a zero `f32`;
    /// - [`OpticalError::InverseResidual`] when either full identity product
    ///   exceeds the per-pixel `5e-7` absolute residual bound.
    pub fn checked_inverse(
        &self,
        field: &OpticalRotorField,
    ) -> Result<OpticalRotorField, OpticalError> {
        const IDENTITY_RESIDUAL: f64 = 5e-7;

        self.check_shape(field)?;
        if field.amplitudes().contains(&0.0) {
            return Err(OpticalError::SingularEnvelope);
        }
        let n = field.len();
        let mut scalar = Vec::with_capacity(n);
        let mut bivector = Vec::with_capacity(n);
        let mut amplitude = Vec::with_capacity(n);

        for i in 0..n {
            let a = f64::from(field.amplitudes()[i]);
            let reciprocal = envelope(1.0 / a)?;
            let (s, b) = field.direction(i);
            scalar.push(s as f32);
            bivector.push((-b) as f32);
            amplitude.push(reciprocal);
        }

        let inverse =
            OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions)?;

        // Certify both full identity products against 1 + 0i.
        for product in [self.bind(field, &inverse)?, self.bind(&inverse, field)?] {
            for i in 0..product.len() {
                let (s, b) = product.direction(i);
                let a = f64::from(product.amplitudes()[i]);
                if (a * s - 1.0).abs() > IDENTITY_RESIDUAL || (a * b).abs() > IDENTITY_RESIDUAL {
                    return Err(OpticalError::InverseResidual);
                }
            }
        }

        Ok(inverse)
    }

    /// Unbind operation: retrieve associated value.
    ///
    /// Given `bound = bind(key, value)`, calling `unbind(key, bound)`
    /// returns (approximately) `value`.
    ///
    /// This is `bind(checked_inverse(key)?, bound)`, so a zero or
    /// unrepresentable key envelope and any arithmetic failure propagate
    /// instead of silently renormalizing.
    pub fn unbind(
        &self,
        key: &OpticalRotorField,
        bound: &OpticalRotorField,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(key)?;
        self.check_shape(bound)?;
        let key_inv = self.checked_inverse(key)?;
        self.bind(&key_inv, bound)
    }

    /// Scale a field by a real factor.
    ///
    /// The represented direction rotates by π for a negative factor, while
    /// the envelope is scaled by `|factor|` and stays nonnegative.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] for the wrong receiver shape,
    /// [`OpticalError::NonFinite`] for a non-finite factor, and
    /// [`OpticalError::Unrepresentable`] when the scaled envelope overflows or
    /// a nonzero envelope would round to zero.
    pub fn scale(
        &self,
        field: &OpticalRotorField,
        factor: f32,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(field)?;
        if !factor.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        let magnitude = f64::from(factor).abs();
        let amplitude = field
            .amplitudes()
            .iter()
            .map(|&a| envelope(f64::from(a) * magnitude))
            .collect::<Result<Vec<_>, _>>()?;
        let (scalar, bivector) = if factor < 0.0 {
            (
                field.scalars().iter().map(|&s| -s).collect(),
                field.bivectors().iter().map(|&b| -b).collect(),
            )
        } else {
            (field.scalars().to_vec(), field.bivectors().to_vec())
        };
        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions)
    }

    /// Add a constant phase to all pixels.
    ///
    /// Equivalent to binding with a uniform field of the given phase.
    pub fn add_phase(
        &self,
        field: &OpticalRotorField,
        phase: f32,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(field)?;
        if !phase.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        let uniform = OpticalRotorField::uniform(phase, 1.0, self.dimensions)?;
        self.bind(field, &uniform)
    }

    /// Compute the average phase (circular mean) of a field.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] for the wrong receiver shape,
    /// [`OpticalError::UndefinedPhase`] when the rotor resultant is exactly
    /// zero, and [`OpticalError::NonFinite`] if the angle is not finite.
    pub fn mean_phase(&self, field: &OpticalRotorField) -> Result<f32, OpticalError> {
        self.check_shape(field)?;
        let mut sum_s = 0.0f64;
        let mut sum_b = 0.0f64;
        for i in 0..field.len() {
            let (s, b) = field.direction(i);
            sum_s += s;
            sum_b += b;
        }
        if sum_s == 0.0 && sum_b == 0.0 {
            return Err(OpticalError::UndefinedPhase);
        }
        let result = sum_b.atan2(sum_s) as f32;
        if !result.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        Ok(result)
    }

    /// Compute phase variance (circular variance) of a field.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] for the wrong receiver shape, and
    /// [`OpticalError::NonFinite`] if the variance is not finite.
    pub fn phase_variance(&self, field: &OpticalRotorField) -> Result<f32, OpticalError> {
        self.check_shape(field)?;
        let n = field.len();
        let mut sum_s = 0.0f64;
        let mut sum_b = 0.0f64;
        for i in 0..n {
            let (s, b) = field.direction(i);
            sum_s += s;
            sum_b += b;
        }
        let resultant = sum_s.hypot(sum_b) / n as f64;
        let result = (1.0 - resultant) as f32;
        if !result.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() < eps
    }

    #[test]
    fn test_binding_is_phase_addition() {
        let algebra = OpticalFieldAlgebra::new((3, 1)).unwrap();

        let phase_a = vec![0.0, FRAC_PI_4, FRAC_PI_2];
        let phase_b = vec![FRAC_PI_4, FRAC_PI_4, FRAC_PI_4];

        let field_a = OpticalRotorField::from_phase(phase_a, (3, 1)).unwrap();
        let field_b = OpticalRotorField::from_phase(phase_b, (3, 1)).unwrap();

        let bound = algebra.bind(&field_a, &field_b).unwrap();

        // Phases should add
        assert!(approx_eq(bound.phase_at(0, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(bound.phase_at(1, 0).unwrap(), FRAC_PI_2, 1e-5));
        assert!(approx_eq(
            bound.phase_at(2, 0).unwrap(),
            3.0 * FRAC_PI_4,
            1e-5
        ));
    }

    #[test]
    fn test_checked_inverse_negates_phase() {
        let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();
        let field =
            OpticalRotorField::from_phase(vec![0.0, FRAC_PI_4, FRAC_PI_2, PI], (4, 1)).unwrap();

        let inv = algebra.checked_inverse(&field).unwrap();

        assert!(approx_eq(inv.phase_at(0, 0).unwrap(), 0.0, 1e-5));
        assert!(approx_eq(inv.phase_at(1, 0).unwrap(), -FRAC_PI_4, 1e-5));
        assert!(approx_eq(inv.phase_at(2, 0).unwrap(), -FRAC_PI_2, 1e-5));
        // -π and π are equivalent (wrap around)
        let phase_3 = inv.phase_at(3, 0).unwrap();
        assert!(
            approx_eq(phase_3.abs(), PI, 1e-5),
            "Expected ±π, got {}",
            phase_3
        );
    }

    #[test]
    fn test_bind_inverse_identity() {
        let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();
        let field = OpticalRotorField::random((64, 64), 42).unwrap();

        let inv = algebra.checked_inverse(&field).unwrap();
        let product = algebra.bind(&field, &inv).unwrap();

        // Should be identity (phase = 0 everywhere)
        for y in 0..64 {
            for x in 0..64 {
                let phase = product.phase_at(x, y).unwrap();
                assert!(
                    phase.abs() < 1e-5,
                    "Expected 0, got {} at ({}, {})",
                    phase,
                    x,
                    y
                );
            }
        }
    }

    #[test]
    fn test_similarity_self_is_one() {
        let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();
        let field = OpticalRotorField::random((64, 64), 42).unwrap();

        let sim = algebra.similarity(&field, &field).unwrap();
        assert!(
            approx_eq(sim, 1.0, 1e-5),
            "Self-similarity should be 1.0, got {}",
            sim
        );
    }

    #[test]
    fn test_random_fields_quasi_orthogonal() {
        let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();

        let fields: Vec<_> = (0..10)
            .map(|i| OpticalRotorField::random((64, 64), i).unwrap())
            .collect();

        // Self-similarity should be 1
        for f in &fields {
            assert!(approx_eq(algebra.similarity(f, f).unwrap(), 1.0, 1e-5));
        }

        // Cross-similarity should be small (quasi-orthogonal)
        for i in 0..fields.len() {
            for j in (i + 1)..fields.len() {
                let sim = algebra.similarity(&fields[i], &fields[j]).unwrap();
                assert!(
                    sim.abs() < 0.2,
                    "Fields {} and {} too similar: {}",
                    i,
                    j,
                    sim
                );
            }
        }
    }

    #[test]
    fn test_bundle_preserves_similarity() {
        let algebra = OpticalFieldAlgebra::new((64, 64)).unwrap();

        let field_a = OpticalRotorField::random((64, 64), 1).unwrap();
        let field_b = OpticalRotorField::random((64, 64), 2).unwrap();

        let bundled = algebra
            .bundle(&[field_a.clone(), field_b.clone()], &[0.5, 0.5])
            .unwrap();

        // Bundled should be similar to both inputs
        let sim_a = algebra.similarity(&bundled, &field_a).unwrap();
        let sim_b = algebra.similarity(&bundled, &field_b).unwrap();

        assert!(
            sim_a > 0.3,
            "Bundled should be similar to field_a: {}",
            sim_a
        );
        assert!(
            sim_b > 0.3,
            "Bundled should be similar to field_b: {}",
            sim_b
        );
    }

    #[test]
    fn test_unbind_retrieves_value() {
        let algebra = OpticalFieldAlgebra::new((32, 32)).unwrap();

        let key = OpticalRotorField::random((32, 32), 1).unwrap();
        let value = OpticalRotorField::random((32, 32), 2).unwrap();

        let bound = algebra.bind(&key, &value).unwrap();
        let retrieved = algebra.unbind(&key, &bound).unwrap();

        // Retrieved should be highly similar to original value
        let sim = algebra.similarity(&retrieved, &value).unwrap();
        assert!(
            approx_eq(sim, 1.0, 1e-4),
            "Retrieved should match value, similarity: {}",
            sim
        );
    }

    #[test]
    fn test_identity() {
        let algebra = OpticalFieldAlgebra::new((16, 16)).unwrap();
        let field = OpticalRotorField::random((16, 16), 42).unwrap();
        let identity = algebra.identity();

        let bound = algebra.bind(&field, &identity).unwrap();

        // Binding with identity should give same field
        let sim = algebra.similarity(&bound, &field).unwrap();
        assert!(approx_eq(sim, 1.0, 1e-5));

        // Phases should be identical
        for y in 0..16 {
            for x in 0..16 {
                assert!(approx_eq(
                    bound.phase_at(x, y).unwrap(),
                    field.phase_at(x, y).unwrap(),
                    1e-5
                ));
            }
        }
    }

    #[test]
    fn test_add_phase() {
        let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();
        let field =
            OpticalRotorField::from_phase(vec![0.0, FRAC_PI_4, FRAC_PI_2, PI], (4, 1)).unwrap();

        let shifted = algebra.add_phase(&field, FRAC_PI_4).unwrap();

        assert!(approx_eq(shifted.phase_at(0, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(shifted.phase_at(1, 0).unwrap(), FRAC_PI_2, 1e-5));
    }

    #[test]
    fn test_mean_phase() {
        let algebra = OpticalFieldAlgebra::new((4, 1)).unwrap();

        // Uniform phase should give that phase
        let field = OpticalRotorField::uniform(FRAC_PI_4, 1.0, (4, 1)).unwrap();
        let mean = algebra.mean_phase(&field).unwrap();
        assert!(approx_eq(mean, FRAC_PI_4, 1e-5));
    }

    #[test]
    fn test_geometry_and_receiver_shape_are_checked() {
        assert_eq!(
            OpticalFieldAlgebra::new((0, 1)).unwrap_err(),
            OpticalError::EmptyDimension
        );
        assert_eq!(
            OpticalFieldAlgebra::new((usize::MAX / 2 + 1, 2)).unwrap_err(),
            OpticalError::SizeOverflow
        );

        let algebra = OpticalFieldAlgebra::new((1, 4)).unwrap();
        let wrong = OpticalRotorField::identity((2, 2)).unwrap();
        assert_eq!(
            algebra.bind(&wrong, &wrong).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            algebra.checked_inverse(&wrong).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            algebra.conjugate(&wrong).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            algebra
                .bundle(std::slice::from_ref(&wrong), &[1.0])
                .unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            algebra.similarity(&wrong, &wrong).unwrap_err(),
            OpticalError::ShapeMismatch
        );
    }
}
