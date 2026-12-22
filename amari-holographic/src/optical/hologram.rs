//! Binary hologram pattern for DMD display.
//!
//! The output of Lee encoding is a binary pattern that can be
//! displayed on a digital micromirror device (DMD) or similar
//! binary spatial light modulator.

use super::{area, index, OpticalError};

#[cfg(feature = "serialize")]
use serde::{Deserialize, Serialize};

/// Number of packed bytes needed for `n` pixels.
///
/// Packed length is `n / 8 + usize::from(n % 8 != 0)`; the bits above `n` in
/// the final byte are padding and must stay zero.
fn packed_len(n: usize) -> usize {
    n / 8 + usize::from(!n.is_multiple_of(8))
}

/// Binary hologram pattern for DMD display.
///
/// Stores a bit-packed binary pattern where each pixel is represented
/// by a single bit. This is the output of Lee hologram encoding.
///
/// # Memory Layout
///
/// Bits are packed LSB-first within each byte, in row-major order:
/// - Bit 0 of byte 0 = pixel (0, 0)
/// - Bit 1 of byte 0 = pixel (1, 0)
/// - Bit 0 of byte 1 = pixel (8, 0) (for width > 8)
///
/// # Shape and storage law
///
/// Both grid axes must be positive and their product representable
/// ([`OpticalError::EmptyDimension`], [`OpticalError::SizeOverflow`]), which
/// is checked before any size-dependent allocation or indexing. Packed input
/// must be exactly `n / 8 + usize::from(n % 8 != 0)` bytes long
/// ([`OpticalError::LengthMismatch`]) with every unused high bit of the final
/// byte zero ([`OpticalError::NonZeroPadding`]). Pixel coordinates are checked
/// against the receiver shape before the flat index is formed
/// ([`OpticalError::OutOfBounds`]).
///
/// # Example
///
/// ```
/// use amari_holographic::optical::BinaryHologram;
///
/// let pattern = vec![true, false, true, false];
/// let hologram = BinaryHologram::from_bools(&pattern, (4, 1)).unwrap();
///
/// assert!(hologram.get(0, 0).unwrap());
/// assert!(!hologram.get(1, 0).unwrap());
/// assert!(hologram.get(2, 0).unwrap());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serialize", serde(try_from = "MaskWire"))]
pub struct BinaryHologram {
    /// Packed binary pattern (1 bit per pixel)
    data: Vec<u8>,
    /// Pattern dimensions (width, height)
    dimensions: (usize, usize),
}

#[cfg(feature = "serialize")]
#[derive(Deserialize)]
struct MaskWire {
    data: Vec<u8>,
    dimensions: (usize, usize),
}
#[cfg(feature = "serialize")]
impl TryFrom<MaskWire> for BinaryHologram {
    type Error = OpticalError;
    fn try_from(w: MaskWire) -> Result<Self, Self::Error> {
        Self::from_packed(w.data, w.dimensions)
    }
}

impl BinaryHologram {
    /// Create from boolean array.
    ///
    /// # Arguments
    ///
    /// * `pattern` - Boolean values in row-major order
    /// * `dimensions` - Grid dimensions (width, height)
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::EmptyDimension`] or
    /// [`OpticalError::SizeOverflow`] for an inadmissible shape, and
    /// [`OpticalError::LengthMismatch`] unless `pattern` is exactly the area
    /// long.
    pub fn from_bools(pattern: &[bool], dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        let n = area(dimensions)?;
        if pattern.len() != n {
            return Err(OpticalError::LengthMismatch);
        }

        let mut data = vec![0u8; packed_len(n)];
        for (i, &b) in pattern.iter().enumerate() {
            if b {
                data[i / 8] |= 1 << (i % 8);
            }
        }

        Ok(Self { data, dimensions })
    }

    /// Create an empty (all zeros) hologram.
    ///
    /// # Errors
    ///
    /// Returns the shape error described on the type.
    pub fn zeros(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        let n = area(dimensions)?;
        Ok(Self {
            data: vec![0u8; packed_len(n)],
            dimensions,
        })
    }

    /// Create a filled (all ones) hologram.
    ///
    /// # Errors
    ///
    /// Returns the shape error described on the type.
    pub fn ones(dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        let n = area(dimensions)?;
        let mut data = vec![0xFFu8; packed_len(n)];

        // Clear extra bits in the last byte
        let extra_bits = n % 8;
        if extra_bits > 0 {
            let last_idx = data.len() - 1;
            data[last_idx] = (1u8 << extra_bits) - 1;
        }

        Ok(Self { data, dimensions })
    }

    /// Admit an already bit-packed pattern.
    ///
    /// Bits are LSB-first in row-major order. Unused high bits of the final
    /// byte are padding and must be zero; malformed input is rejected rather
    /// than trimmed or repaired.
    ///
    /// # Errors
    ///
    /// Returns the shape error described on the type,
    /// [`OpticalError::LengthMismatch`] for a wrong packed length, and
    /// [`OpticalError::NonZeroPadding`] when a padding bit is set.
    pub fn from_packed(data: Vec<u8>, dimensions: (usize, usize)) -> Result<Self, OpticalError> {
        let n = area(dimensions)?;
        if data.len() != packed_len(n) {
            return Err(OpticalError::LengthMismatch);
        }
        let extra_bits = n % 8;
        if extra_bits > 0 {
            let padding_mask = u8::MAX << extra_bits;
            if data[data.len() - 1] & padding_mask != 0 {
                return Err(OpticalError::NonZeroPadding);
            }
        }

        Ok(Self { data, dimensions })
    }

    /// Get pixel value at (x, y).
    ///
    /// # Arguments
    ///
    /// * `x` - X coordinate (column)
    /// * `y` - Y coordinate (row)
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn get(&self, x: usize, y: usize) -> Result<bool, OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        Ok((self.data[idx / 8] >> (idx % 8)) & 1 != 0)
    }

    /// Set pixel value at (x, y).
    ///
    /// Coordinates are checked before the flat index is formed, so a rejected
    /// write leaves the pattern unchanged.
    ///
    /// # Arguments
    ///
    /// * `x` - X coordinate (column)
    /// * `y` - Y coordinate (row)
    /// * `value` - New pixel value
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn set(&mut self, x: usize, y: usize, value: bool) -> Result<(), OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        if value {
            self.data[idx / 8] |= 1 << (idx % 8);
        } else {
            self.data[idx / 8] &= !(1 << (idx % 8));
        }
        Ok(())
    }

    /// Toggle pixel value at (x, y).
    ///
    /// # Errors
    ///
    /// [`OpticalError::OutOfBounds`] when the coordinate is outside the grid.
    pub fn toggle(&mut self, x: usize, y: usize) -> Result<(), OpticalError> {
        let idx = index(self.dimensions, x, y)?;
        self.data[idx / 8] ^= 1 << (idx % 8);
        Ok(())
    }

    /// Grid dimensions (width, height).
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Total number of pixels.
    pub fn len(&self) -> usize {
        self.dimensions.0 * self.dimensions.1
    }

    /// Check if the hologram is empty.
    ///
    /// A constructed hologram always has a positive area, so this is always
    /// `false`; it exists for slice-like ergonomics.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Raw packed data (for hardware interface).
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Count of "on" pixels.
    pub fn popcount(&self) -> usize {
        self.data.iter().map(|b| b.count_ones() as usize).sum()
    }

    /// Fill factor (fraction of "on" pixels).
    ///
    /// Returns a value in [0, 1].
    pub fn fill_factor(&self) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        self.popcount() as f32 / self.len() as f32
    }

    /// Compute XOR of two holograms (Hamming distance base).
    ///
    /// Returns a new hologram where each pixel is the XOR of
    /// the corresponding pixels in the inputs.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] when the receiver and `other` do not
    /// have exactly the same shape, checked before any flattening.
    pub fn xor(&self, other: &Self) -> Result<Self, OpticalError> {
        if self.dimensions != other.dimensions {
            return Err(OpticalError::ShapeMismatch);
        }
        let data = self
            .data
            .iter()
            .zip(other.data.iter())
            .map(|(a, b)| a ^ b)
            .collect();
        Ok(Self {
            data,
            dimensions: self.dimensions,
        })
    }

    /// Compute Hamming distance between two holograms.
    ///
    /// Returns the number of differing pixels.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Self::xor`].
    pub fn hamming_distance(&self, other: &Self) -> Result<usize, OpticalError> {
        Ok(self.xor(other)?.popcount())
    }

    /// Compute normalized Hamming distance.
    ///
    /// Returns distance / total_pixels, in range [0, 1].
    ///
    /// # Errors
    ///
    /// Returns the error of [`Self::hamming_distance`].
    pub fn normalized_hamming_distance(&self, other: &Self) -> Result<f32, OpticalError> {
        let distance = self.hamming_distance(other)?;
        if self.is_empty() {
            return Ok(0.0);
        }
        Ok(distance as f32 / self.len() as f32)
    }

    /// Convert to boolean vector.
    pub fn to_bools(&self) -> Vec<bool> {
        let n = self.len();
        (0..n)
            .map(|i| (self.data[i / 8] >> (i % 8)) & 1 != 0)
            .collect()
    }

    /// Invert all pixels (NOT operation).
    ///
    /// Padding bits in the final byte are cleared after the inversion, so the
    /// stored packed form always satisfies the padding law.
    pub fn invert(&mut self) {
        for byte in &mut self.data {
            *byte = !*byte;
        }
        // Clear extra bits in last byte
        let extra_bits = self.len() % 8;
        if extra_bits > 0 && !self.data.is_empty() {
            let last_idx = self.data.len() - 1;
            self.data[last_idx] &= (1u8 << extra_bits) - 1;
        }
    }

    /// Create an inverted copy.
    pub fn inverted(&self) -> Self {
        let mut result = self.clone();
        result.invert();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_bools() {
        let pattern = vec![true, false, true, true, false, false, true, false];
        let hologram = BinaryHologram::from_bools(&pattern, (8, 1)).unwrap();

        assert_eq!(hologram.dimensions(), (8, 1));
        assert_eq!(hologram.len(), 8);

        for (i, &expected) in pattern.iter().enumerate() {
            assert_eq!(
                hologram.get(i, 0).unwrap(),
                expected,
                "Mismatch at position {}",
                i
            );
        }
    }

    #[test]
    fn test_zeros_and_ones() {
        let zeros = BinaryHologram::zeros((16, 16)).unwrap();
        assert_eq!(zeros.popcount(), 0);
        assert!((zeros.fill_factor()).abs() < 1e-6);

        let ones = BinaryHologram::ones((16, 16)).unwrap();
        assert_eq!(ones.popcount(), 256);
        assert!((ones.fill_factor() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_set_and_get() {
        let mut hologram = BinaryHologram::zeros((8, 8)).unwrap();

        hologram.set(3, 2, true).unwrap();
        assert!(hologram.get(3, 2).unwrap());
        assert!(!hologram.get(2, 3).unwrap());

        hologram.set(3, 2, false).unwrap();
        assert!(!hologram.get(3, 2).unwrap());
    }

    #[test]
    fn test_toggle() {
        let mut hologram = BinaryHologram::zeros((4, 4)).unwrap();

        hologram.toggle(1, 1).unwrap();
        assert!(hologram.get(1, 1).unwrap());

        hologram.toggle(1, 1).unwrap();
        assert!(!hologram.get(1, 1).unwrap());
    }

    #[test]
    fn test_xor_and_hamming() {
        let a = BinaryHologram::from_bools(&[true, true, false, false], (4, 1)).unwrap();
        let b = BinaryHologram::from_bools(&[true, false, true, false], (4, 1)).unwrap();

        let xored = a.xor(&b).unwrap();
        assert!(!xored.get(0, 0).unwrap()); // true ^ true = false
        assert!(xored.get(1, 0).unwrap()); // true ^ false = true
        assert!(xored.get(2, 0).unwrap()); // false ^ true = true
        assert!(!xored.get(3, 0).unwrap()); // false ^ false = false

        assert_eq!(a.hamming_distance(&b).unwrap(), 2);
        assert!((a.normalized_hamming_distance(&b).unwrap() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_invert() {
        let original = BinaryHologram::from_bools(&[true, false, true, false], (4, 1)).unwrap();
        let inverted = original.inverted();

        assert!(!inverted.get(0, 0).unwrap());
        assert!(inverted.get(1, 0).unwrap());
        assert!(!inverted.get(2, 0).unwrap());
        assert!(inverted.get(3, 0).unwrap());
    }

    #[test]
    fn test_to_bools() {
        let pattern = vec![true, false, true, true, false];
        let hologram = BinaryHologram::from_bools(&pattern, (5, 1)).unwrap();
        let recovered = hologram.to_bools();

        assert_eq!(pattern, recovered);
    }

    #[test]
    fn test_2d_indexing() {
        let mut hologram = BinaryHologram::zeros((4, 3)).unwrap();

        // Set a checkerboard pattern: true where (x + y) is even
        for y in 0..3 {
            for x in 0..4 {
                hologram.set(x, y, (x + y) % 2 == 0).unwrap();
            }
        }

        // Verify pattern: (x + y) even -> true
        assert!(hologram.get(0, 0).unwrap()); // 0 + 0 = 0 (even) -> true
        assert!(!hologram.get(1, 0).unwrap()); // 1 + 0 = 1 (odd)  -> false
        assert!(hologram.get(2, 0).unwrap()); // 2 + 0 = 2 (even) -> true
        assert!(hologram.get(1, 1).unwrap()); // 1 + 1 = 2 (even) -> true
        assert!(!hologram.get(1, 2).unwrap()); // 1 + 2 = 3 (odd)  -> false
    }

    #[test]
    fn test_fill_factor() {
        let all_on = BinaryHologram::ones((10, 10)).unwrap();
        assert!((all_on.fill_factor() - 1.0).abs() < 1e-6);

        let half = BinaryHologram::from_bools(&[true, false, true, false], (4, 1)).unwrap();
        assert!((half.fill_factor() - 0.5).abs() < 1e-6);
    }
}
