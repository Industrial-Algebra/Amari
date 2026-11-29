//! Pixelwise selectors on stored phase metadata, including dark pixels.
use super::{field_area, OpticalError, OpticalRotorField as Field};
use core::cmp::Ordering;

/// Select by absolute angular distance to identity; equal scores keep input order.
#[derive(Clone, Debug)]
pub struct PhaseSelector {
    dimensions: (usize, usize),
}

fn radius(f: &Field, i: usize) -> f64 {
    f64::from(f.bivector[i]).abs().atan2(f64::from(f.scalar[i]))
}

impl PhaseSelector {
    /// Admit a nonempty rectangular grid with representable storage.
    pub fn new(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        field_area(dimensions)?;
        Ok(Self { dimensions })
    }
    /// Grid used for every operand.
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    fn check(&self, f: &Field) -> Result<(), OpticalError> {
        if f.dimensions() != self.dimensions {
            Err(OpticalError::ShapeMismatch)
        } else {
            Ok(())
        }
    }

    /// Copy the closest pixel to identity at each position (first on ties).
    pub fn min_abs_phase(&self, fields: &[Field]) -> Result<Field, OpticalError> {
        self.select(fields.iter(), Ordering::Less)
    }
    /// Copy the farthest pixel from identity at each position (first on ties).
    pub fn max_abs_phase(&self, fields: &[Field]) -> Result<Field, OpticalError> {
        self.select(fields.iter(), Ordering::Greater)
    }
    /// Mix complex fields coherently, weighting by absolute phase. Positive
    /// infinity selects a hard minimum; negative or NaN beta is invalid.
    pub fn soft_min_pair(&self, a: &Field, b: &Field, beta: f32) -> Result<Field, OpticalError> {
        if beta == f32::INFINITY {
            return self.select([a, b].into_iter(), Ordering::Less);
        }
        self.check(a)?;
        self.check(b)?;
        if beta.is_nan() || beta < 0. {
            return Err(OpticalError::InvalidBeta);
        }
        let mut result = a.clone();
        for i in 0..a.len() {
            let (ra, rb) = (radius(a, i), radius(b, i));
            let m = ra.min(rb);
            let t = |r: f64| (-f64::from(beta) * (r - m)).exp();
            let (ta, tb) = (t(ra), t(rb));
            let sum = ta + tb;
            let (aa, ab) = (
                ta / sum * f64::from(a.amplitude[i]),
                tb / sum * f64::from(b.amplitude[i]),
            );
            let ((sa, ba), (sb, bb)) = (a.direction(i), b.direction(i));
            let (x, y) = (aa * sa + ab * sb, aa * ba + ab * bb);
            let norm = x.hypot(y);
            (result.scalar[i], result.bivector[i]) = if norm == 0. {
                (1., 0.)
            } else {
                ((x / norm) as f32, (y / norm) as f32)
            };
            result.amplitude[i] = super::rotor_field::envelope(norm)?;
        }
        Field::from_components(
            result.scalar,
            result.bivector,
            result.amplitude,
            self.dimensions,
        )
    }

    fn select<'a>(
        &self,
        mut fields: impl Iterator<Item = &'a Field> + Clone,
        order: Ordering,
    ) -> Result<Field, OpticalError> {
        let first = fields.next().ok_or(OpticalError::EmptyInput)?;
        self.check(first)?;
        for f in fields.clone() {
            self.check(f)?;
        }
        let mut result = first.clone();
        for i in 0..result.len() {
            let mut score = radius(first, i);
            for f in fields.clone() {
                let candidate = radius(f, i);
                if candidate.partial_cmp(&score) == Some(order) {
                    score = candidate;
                    result.scalar[i] = f.scalar[i];
                    result.bivector[i] = f.bivector[i];
                    result.amplitude[i] = f.amplitude[i];
                }
            }
        }
        Ok(result)
    }
}
