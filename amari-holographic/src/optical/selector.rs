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
        self.select(fields, Ordering::Less)
    }
    /// Copy the farthest pixel from identity at each position (first on ties).
    pub fn max_abs_phase(&self, fields: &[Field]) -> Result<Field, OpticalError> {
        self.select(fields, Ordering::Greater)
    }
    fn select(&self, fields: &[Field], order: Ordering) -> Result<Field, OpticalError> {
        let (first, rest) = fields.split_first().ok_or(OpticalError::EmptyInput)?;
        for f in fields {
            self.check(f)?;
        }
        let mut result = first.clone();
        for i in 0..result.len() {
            let mut score = radius(first, i);
            for f in rest {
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
