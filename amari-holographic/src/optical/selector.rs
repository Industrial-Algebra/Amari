//! Pixelwise selectors on stored phase metadata, including dark pixels.
//!
//! Hard selection ranks whole stored pixels by their angular distance to the
//! identity rotor and copies the winning pixel exactly; soft selection mixes
//! the actual complex fields with shifted softmin weights; query selection
//! scores complete fields against a query and reports the position of the
//! winning book entry. No operation here is an ordered cost or path algebra.

use super::{field_area, OpticalError, OpticalRotorField as Field};
use core::cmp::Ordering;

/// Select by absolute angular distance to identity; equal scores keep input order.
///
/// The selector stores only a validated grid shape; every operand, including
/// each element of a list, must match both axes of that grid.
///
/// # Example
///
/// A nearest-codeword scan reports the position of the winner in the
/// supplied, ordered book. The match is a reference to the original winner:
/// no field is cloned, synthesized or consumed, so the caller borrows the
/// winning field straight from its own book.
///
/// ```
/// use amari_holographic::optical::{OpticalRotorField, PhaseSelector};
///
/// let selector = PhaseSelector::new((2, 1))?;
/// let book = [
///     OpticalRotorField::uniform(0.0, 1.0, (2, 1))?,
///     OpticalRotorField::uniform(0.5, 1.0, (2, 1))?,
/// ];
/// let query = OpticalRotorField::uniform(0.4, 1.0, (2, 1))?;
///
/// let matched = selector.nearest_codeword(&query, &book)?;
///
/// // `index` refers to the original winner in the supplied book, so the
/// // selected field is borrowed, not rebuilt.
/// let winner = &book[matched.index];
/// assert!(std::ptr::eq(winner, &book[1]));
/// assert!((matched.mean_distance - 0.1).abs() <= 5e-7);
/// # Ok::<(), amari_holographic::optical::OpticalError>(())
/// ```
#[derive(Clone, Debug)]
pub struct PhaseSelector {
    dimensions: (usize, usize),
}

/// Nearest complete book entry, with angular distance in radians per pixel.
///
/// `index` is the position in the supplied, ordered book, so the original
/// winner stays with the caller: borrow it as `&book[matched.index]` rather
/// than rebuilding a field from the match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseMatch {
    /// Position in the supplied, ordered book.
    pub index: usize,
    /// Mean of the unsigned principal distances from the query.
    pub mean_distance: f64,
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

    /// Mean unsigned angular separation, independent of the envelopes.
    pub fn mean_phase_distance(&self, a: &Field, b: &Field) -> Result<f64, OpticalError> {
        self.check(a)?;
        self.check(b)?;
        let mut sum = 0.;
        for i in 0..a.len() {
            let (s, t) = (f64::from(a.scalar[i]), f64::from(a.bivector[i]));
            let (u, v) = (f64::from(b.scalar[i]), f64::from(b.bivector[i]));
            sum += (s * v - t * u).abs().atan2(s * u + t * v);
        }
        Ok(sum / a.len() as f64)
    }
    /// Scan complete fields in book order; ties retain their first index.
    pub fn nearest_codeword(
        &self,
        query: &Field,
        book: &[Field],
    ) -> Result<PhaseMatch, OpticalError> {
        self.check(query)?;
        let mut best: Option<PhaseMatch> = None;
        for (index, word) in book.iter().enumerate() {
            let mean_distance = self.mean_phase_distance(query, word)?;
            if best.is_none_or(|m| mean_distance < m.mean_distance) {
                best = Some(PhaseMatch {
                    index,
                    mean_distance,
                });
            }
        }
        best.ok_or(OpticalError::EmptyInput)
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
