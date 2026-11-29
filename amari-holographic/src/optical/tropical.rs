//! Tropical operations on optical rotor fields.
//!
//! Extends `OpticalFieldAlgebra` with tropical semiring operations
//! for attractor dynamics and shortest-path computations.

use super::algebra::OpticalFieldAlgebra;
use super::rotor_field::OpticalRotorField;
use super::OpticalError;

/// Tropical operations on optical fields.
///
/// The tropical semiring uses (min, +) operations instead of (+, ×).
/// This is useful for:
/// - Attractor dynamics (finding minimum-distance states)
/// - Shortest-path computations on phase space
/// - Winner-take-all operations
///
/// # Example
///
/// ```ignore
/// use amari_holographic::optical::{TropicalOpticalAlgebra, OpticalRotorField};
///
/// let tropical = TropicalOpticalAlgebra::new((64, 64)).unwrap();
///
/// let field_a = OpticalRotorField::random((64, 64), 1).unwrap();
/// let field_b = OpticalRotorField::random((64, 64), 2).unwrap();
///
/// // Tropical add: point-wise minimum phase magnitude
/// let result = tropical.tropical_add(&field_a, &field_b).unwrap();
/// ```
#[derive(Debug)]
pub struct TropicalOpticalAlgebra {
    inner: OpticalFieldAlgebra,
}

impl TropicalOpticalAlgebra {
    /// Create a new tropical algebra for fields of the given dimensions.
    ///
    /// Returns [`OpticalError::EmptyDimension`] if either axis is zero and
    /// [`OpticalError::SizeOverflow`] if the grid area or storage layout is
    /// not representable.
    pub fn new(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        Ok(Self {
            inner: OpticalFieldAlgebra::new(dimensions)?,
        })
    }

    /// Access the underlying optical field algebra.
    pub fn inner(&self) -> &OpticalFieldAlgebra {
        &self.inner
    }

    /// Get the dimensions.
    pub fn dimensions(&self) -> (usize, usize) {
        self.inner.dimensions()
    }

    fn check_shape(&self, field: &OpticalRotorField) -> Result<(), OpticalError> {
        if field.dimensions() != self.dimensions() {
            return Err(OpticalError::ShapeMismatch);
        }
        Ok(())
    }

    /// Tropical addition: point-wise minimum of phase magnitudes.
    ///
    /// For each pixel, selects the rotor with smaller absolute phase.
    /// This corresponds to the "nearest to identity" rotor at each point.
    ///
    /// Useful for computing "nearest" in phase space.
    pub fn tropical_add(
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

        for i in 0..n {
            let phase_a = a.bivectors()[i].atan2(a.scalars()[i]).abs();
            let phase_b = b.bivectors()[i].atan2(b.scalars()[i]).abs();

            if phase_a <= phase_b {
                scalar.push(a.scalars()[i]);
                bivector.push(a.bivectors()[i]);
                amplitude.push(a.amplitudes()[i]);
            } else {
                scalar.push(b.scalars()[i]);
                bivector.push(b.bivectors()[i]);
                amplitude.push(b.amplitudes()[i]);
            }
        }

        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions())
    }

    /// Tropical maximum: point-wise maximum of phase magnitudes.
    ///
    /// For each pixel, selects the rotor with larger absolute phase.
    /// This is the dual operation to tropical_add.
    pub fn tropical_max(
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

        for i in 0..n {
            let phase_a = a.bivectors()[i].atan2(a.scalars()[i]).abs();
            let phase_b = b.bivectors()[i].atan2(b.scalars()[i]).abs();

            if phase_a >= phase_b {
                scalar.push(a.scalars()[i]);
                bivector.push(a.bivectors()[i]);
                amplitude.push(a.amplitudes()[i]);
            } else {
                scalar.push(b.scalars()[i]);
                bivector.push(b.bivectors()[i]);
                amplitude.push(b.amplitudes()[i]);
            }
        }

        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions())
    }

    /// Tropical multiplication: binding operation from the inner algebra.
    ///
    /// In tropical semiring terms, this is the "additive" operation
    /// that corresponds to path concatenation.
    pub fn tropical_mul(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;
        self.inner.bind(a, b)
    }

    /// Find the minimum phase field from a collection.
    ///
    /// Returns the field that is "closest to identity" at each pixel
    /// (tropical sum over all fields).
    pub fn tropical_sum<'a>(
        &self,
        fields: impl IntoIterator<Item = &'a OpticalRotorField>,
    ) -> Result<Option<OpticalRotorField>, OpticalError> {
        let mut iter = fields.into_iter();
        let Some(first) = iter.next() else {
            return Ok(None);
        };
        self.check_shape(first)?;
        let mut result = first.clone();

        for field in iter {
            result = self.tropical_add(&result, field)?;
        }

        Ok(Some(result))
    }

    /// Find the maximum phase field from a collection.
    pub fn tropical_max_all<'a>(
        &self,
        fields: impl IntoIterator<Item = &'a OpticalRotorField>,
    ) -> Result<Option<OpticalRotorField>, OpticalError> {
        let mut iter = fields.into_iter();
        let Some(first) = iter.next() else {
            return Ok(None);
        };
        self.check_shape(first)?;
        let mut result = first.clone();

        for field in iter {
            result = self.tropical_max(&result, field)?;
        }

        Ok(Some(result))
    }

    /// Compute phase distance between two fields.
    ///
    /// Returns the sum of absolute phase differences.
    pub fn phase_distance(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> Result<f32, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;

        let mut distance = 0.0f32;
        for i in 0..a.len() {
            let phase_a = a.bivectors()[i].atan2(a.scalars()[i]);
            let phase_b = b.bivectors()[i].atan2(b.scalars()[i]);
            let diff = (phase_a - phase_b).abs();
            // Handle wrap-around
            let wrapped = diff.min(std::f32::consts::TAU - diff);
            distance += wrapped;
        }

        if !distance.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        Ok(distance)
    }

    /// Compute normalized phase distance (average per pixel).
    pub fn normalized_phase_distance(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> Result<f32, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;
        if a.is_empty() {
            return Ok(0.0);
        }
        let distance = self.phase_distance(a, b)?;
        let result = distance / a.len() as f32;
        if !result.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        Ok(result)
    }

    /// Soft tropical addition using logsumexp-style smoothing.
    ///
    /// Instead of hard min, uses softmin with temperature parameter `beta`:
    /// - Large `beta` → hard minimum (standard tropical)
    /// - Small `beta` → soft average
    pub fn soft_tropical_add(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
        beta: f32,
    ) -> Result<OpticalRotorField, OpticalError> {
        self.check_shape(a)?;
        self.check_shape(b)?;
        if !beta.is_finite() {
            return Err(OpticalError::NonFinite);
        }

        let n = a.len();
        let mut scalar = Vec::with_capacity(n);
        let mut bivector = Vec::with_capacity(n);
        let mut amplitude = Vec::with_capacity(n);

        for i in 0..n {
            let phase_a = a.bivectors()[i].atan2(a.scalars()[i]).abs();
            let phase_b = b.bivectors()[i].atan2(b.scalars()[i]).abs();

            // Softmin using exp(-beta * phase)
            let exp_a = (-beta * phase_a).exp();
            let exp_b = (-beta * phase_b).exp();
            let sum = exp_a + exp_b;

            // A fully underflowed softmin has no representable selector result.
            if !sum.is_finite() || sum <= 0.0 {
                return Err(OpticalError::Unrepresentable);
            }

            // Weights for soft interpolation
            let w_a = exp_a / sum;
            let w_b = exp_b / sum;

            // Interpolate the rotor components
            let s = w_a * a.scalars()[i] + w_b * b.scalars()[i];
            let bv = w_a * a.bivectors()[i] + w_b * b.bivectors()[i];
            let amp = w_a * a.amplitudes()[i] + w_b * b.amplitudes()[i];

            // Re-normalize the rotor part
            let r = (s * s + bv * bv).sqrt();
            if !s.is_finite() || !bv.is_finite() || !amp.is_finite() || !r.is_finite() {
                return Err(OpticalError::Unrepresentable);
            }
            if r > 1e-10 {
                scalar.push(s / r);
                bivector.push(bv / r);
            } else {
                scalar.push(1.0);
                bivector.push(0.0);
            }
            amplitude.push(amp);
        }

        OpticalRotorField::from_components(scalar, bivector, amplitude, self.dimensions())
            .map_err(|_| OpticalError::Unrepresentable)
    }

    /// Apply tropical iteration for attractor dynamics.
    ///
    /// Given a current state and a set of attractor fields, computes
    /// one iteration of tropical dynamics:
    ///
    /// `new_state = tropical_add(attractors[0], tropical_add(attractors[1], ...))`
    ///
    /// This drives the state toward the "nearest" attractor at each pixel.
    pub fn attractor_step(
        &self,
        current: &OpticalRotorField,
        attractors: &[OpticalRotorField],
    ) -> Result<Option<OpticalRotorField>, OpticalError> {
        self.check_shape(current)?;
        if attractors.is_empty() {
            return Ok(None);
        }

        self.tropical_sum(attractors.iter())
    }

    /// Iterate attractor dynamics until convergence.
    ///
    /// # Arguments
    ///
    /// * `initial` - Starting state
    /// * `attractors` - Set of attractor fields
    /// * `max_iterations` - Maximum number of iterations
    /// * `tolerance` - Convergence tolerance for phase distance
    ///
    /// # Returns
    ///
    /// Final state and number of iterations taken.
    pub fn attractor_converge(
        &self,
        initial: &OpticalRotorField,
        attractors: &[OpticalRotorField],
        max_iterations: usize,
        tolerance: f32,
    ) -> Result<(OpticalRotorField, usize), OpticalError> {
        self.check_shape(initial)?;
        for attractor in attractors {
            self.check_shape(attractor)?;
        }

        if !tolerance.is_finite() {
            return Err(OpticalError::NonFinite);
        }
        let mut current = initial.clone();

        for i in 0..max_iterations {
            let next = match self.attractor_step(&current, attractors)? {
                Some(n) => n,
                None => return Ok((current, i)),
            };

            let dist = self.normalized_phase_distance(&current, &next)?;
            current = next;

            if dist < tolerance {
                return Ok((current, i + 1));
            }
        }

        Ok((current, max_iterations))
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
    fn test_tropical_add_selects_smaller_phase() {
        let tropical = TropicalOpticalAlgebra::new((4, 1)).unwrap();

        // Field a: phases [0, π/4, π/2, π]
        let field_a =
            OpticalRotorField::from_phase(vec![0.0, FRAC_PI_4, FRAC_PI_2, PI], (4, 1)).unwrap();

        // Field b: phases [π/4, π/4, π/4, π/4]
        let field_b =
            OpticalRotorField::from_phase(vec![FRAC_PI_4, FRAC_PI_4, FRAC_PI_4, FRAC_PI_4], (4, 1))
                .unwrap();

        let result = tropical.tropical_add(&field_a, &field_b).unwrap();

        // Should select smaller |phase| at each point:
        // i=0: |0| < |π/4|, select a (phase 0)
        // i=1: |π/4| == |π/4|, select a (tie goes to a)
        // i=2: |π/2| > |π/4|, select b (phase π/4)
        // i=3: |π| > |π/4|, select b (phase π/4)

        assert!(approx_eq(result.phase_at(0, 0).unwrap(), 0.0, 1e-5));
        assert!(approx_eq(result.phase_at(1, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(result.phase_at(2, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(result.phase_at(3, 0).unwrap(), FRAC_PI_4, 1e-5));
    }

    #[test]
    fn test_tropical_max_selects_larger_phase() {
        let tropical = TropicalOpticalAlgebra::new((4, 1)).unwrap();

        let field_a =
            OpticalRotorField::from_phase(vec![0.0, FRAC_PI_4, FRAC_PI_2, PI], (4, 1)).unwrap();
        let field_b =
            OpticalRotorField::from_phase(vec![FRAC_PI_4, FRAC_PI_4, FRAC_PI_4, FRAC_PI_4], (4, 1))
                .unwrap();

        let result = tropical.tropical_max(&field_a, &field_b).unwrap();

        // Should select larger |phase| at each point
        assert!(approx_eq(result.phase_at(0, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(result.phase_at(1, 0).unwrap(), FRAC_PI_4, 1e-5));
        assert!(approx_eq(result.phase_at(2, 0).unwrap(), FRAC_PI_2, 1e-5));
        // For |π| vs |π/4|, π wins. Note: atan2 may return -π or π
        assert!(approx_eq(result.phase_at(3, 0).unwrap().abs(), PI, 1e-5));
    }

    #[test]
    fn test_tropical_mul_is_binding() {
        let tropical = TropicalOpticalAlgebra::new((8, 8)).unwrap();

        let field_a = OpticalRotorField::random((8, 8), 1).unwrap();
        let field_b = OpticalRotorField::random((8, 8), 2).unwrap();

        let trop_mul = tropical.tropical_mul(&field_a, &field_b).unwrap();
        let inner_bind = tropical.inner().bind(&field_a, &field_b).unwrap();

        // Should be identical
        assert_eq!(trop_mul.scalars(), inner_bind.scalars());
        assert_eq!(trop_mul.bivectors(), inner_bind.bivectors());
    }

    #[test]
    fn test_phase_distance() {
        let tropical = TropicalOpticalAlgebra::new((4, 1)).unwrap();

        let field_a = OpticalRotorField::from_phase(vec![0.0, 0.0, 0.0, 0.0], (4, 1)).unwrap();
        let field_b =
            OpticalRotorField::from_phase(vec![FRAC_PI_4, FRAC_PI_4, FRAC_PI_4, FRAC_PI_4], (4, 1))
                .unwrap();

        let dist = tropical.phase_distance(&field_a, &field_b).unwrap();
        assert!(approx_eq(dist, 4.0 * FRAC_PI_4, 1e-5));

        let norm_dist = tropical
            .normalized_phase_distance(&field_a, &field_b)
            .unwrap();
        assert!(approx_eq(norm_dist, FRAC_PI_4, 1e-5));
    }

    #[test]
    fn test_tropical_sum() {
        let tropical = TropicalOpticalAlgebra::new((4, 1)).unwrap();

        let field_a = OpticalRotorField::from_phase(vec![0.0, PI, 0.0, PI], (4, 1)).unwrap();
        let field_b =
            OpticalRotorField::from_phase(vec![FRAC_PI_2, 0.0, FRAC_PI_4, 0.0], (4, 1)).unwrap();
        let field_c =
            OpticalRotorField::from_phase(vec![FRAC_PI_4, FRAC_PI_4, PI, FRAC_PI_4], (4, 1))
                .unwrap();

        let result = tropical
            .tropical_sum([&field_a, &field_b, &field_c].iter().copied())
            .unwrap()
            .unwrap();

        // Should have minimum |phase| at each point
        assert!(approx_eq(result.phase_at(0, 0).unwrap(), 0.0, 1e-5)); // min(0, π/2, π/4) = 0
        assert!(approx_eq(result.phase_at(1, 0).unwrap(), 0.0, 1e-5)); // min(π, 0, π/4) = 0
        assert!(approx_eq(result.phase_at(2, 0).unwrap(), 0.0, 1e-5)); // min(0, π/4, π) = 0
        assert!(approx_eq(result.phase_at(3, 0).unwrap(), 0.0, 1e-5)); // min(π, 0, π/4) = 0
    }

    #[test]
    fn test_soft_tropical_add() {
        let tropical = TropicalOpticalAlgebra::new((4, 1)).unwrap();

        let field_a = OpticalRotorField::from_phase(vec![0.0, 0.0, 0.0, 0.0], (4, 1)).unwrap();
        let field_b =
            OpticalRotorField::from_phase(vec![FRAC_PI_2, FRAC_PI_2, FRAC_PI_2, FRAC_PI_2], (4, 1))
                .unwrap();

        // High beta should approach hard tropical add
        let hard = tropical
            .soft_tropical_add(&field_a, &field_b, 100.0)
            .unwrap();
        assert!(approx_eq(hard.phase_at(0, 0).unwrap(), 0.0, 1e-3));

        // Low beta should give something closer to average
        let soft = tropical.soft_tropical_add(&field_a, &field_b, 0.1).unwrap();
        let soft_phase = soft.phase_at(0, 0).unwrap().abs();
        // Should be between 0 and π/4 (closer to mean)
        assert!(soft_phase < FRAC_PI_2);
        assert!(soft_phase > 0.1);
    }

    #[test]
    fn test_attractor_convergence() {
        let tropical = TropicalOpticalAlgebra::new((8, 8)).unwrap();

        // Create some attractor fields
        let attractors = vec![
            OpticalRotorField::uniform(0.0, 1.0, (8, 8)).unwrap(),
            OpticalRotorField::uniform(FRAC_PI_4, 1.0, (8, 8)).unwrap(),
        ];

        // Start from random state
        let initial = OpticalRotorField::random((8, 8), 42).unwrap();

        let (final_state, iterations) = tropical
            .attractor_converge(&initial, &attractors, 10, 1e-6)
            .unwrap();

        // Should converge quickly to the zero-phase attractor (smallest |phase|)
        assert!(iterations <= 2);
        assert!(approx_eq(final_state.phase_at(0, 0).unwrap(), 0.0, 1e-5));
    }

    #[test]
    fn test_shape_before_singleton_and_selector_representability() {
        assert_eq!(
            TropicalOpticalAlgebra::new((0, 1)).unwrap_err(),
            OpticalError::EmptyDimension
        );

        let tropical = TropicalOpticalAlgebra::new((1, 4)).unwrap();
        let wrong = OpticalRotorField::identity((2, 2)).unwrap();

        assert_eq!(
            tropical.tropical_sum([&wrong]).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            tropical
                .tropical_sum(std::iter::empty::<&OpticalRotorField>())
                .unwrap(),
            None
        );
        assert_eq!(
            tropical.attractor_step(&wrong, &[]).unwrap_err(),
            OpticalError::ShapeMismatch
        );
        assert_eq!(
            tropical
                .attractor_converge(&tropical.inner().identity(), &[wrong], 0, 0.0)
                .unwrap_err(),
            OpticalError::ShapeMismatch
        );

        let field = OpticalRotorField::uniform(2.0, 1.0, (1, 4)).unwrap();
        assert_eq!(
            tropical
                .soft_tropical_add(&field, &field, 200.0)
                .unwrap_err(),
            OpticalError::Unrepresentable
        );
    }
}
