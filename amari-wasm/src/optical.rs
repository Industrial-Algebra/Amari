//! WASM bindings for GA-native optical field operations.
//!
//! Provides WebAssembly bindings for Lee hologram encoding and Vector Symbolic
//! Architecture (VSA) operations using geometric algebra rotor fields.
//!
//! Every shape, index and value is admitted by the checked Rust surface. A
//! rejected call throws a JavaScript `Error` whose `code` is the corresponding
//! `OpticalError` variant name; it is never a `WebAssembly.RuntimeError` trap.
//! Incoming dimensions and indices are validated as finite, nonnegative,
//! integral numbers in the wasm32 `usize` range before narrowing.
//!
//! # JavaScript Usage
//!
//! ```javascript
//! import {
//!     WasmOpticalRotorField,
//!     WasmBinaryHologram,
//!     WasmGeometricLeeEncoder,
//!     WasmOpticalFieldAlgebra,
//!     WasmOpticalCodebook
//! } from 'amari-wasm';
//!
//! // Create a random rotor field
//! const field = WasmOpticalRotorField.random(64, 64, 12345n);
//!
//! // Encode normalized field amplitude as a binary Lee hologram
//! const encoder = WasmGeometricLeeEncoder.withFrequency(64, 64, 0.25);
//! const hologram = encoder.encodeAmplitude(field);
//!
//! // VSA operations
//! const algebra = new WasmOpticalFieldAlgebra(64, 64);
//! const bound = algebra.bind(field1, field2);
//! const similarity = algebra.similarity(field1, field2);
//! ```

use amari_holographic::optical::{
    BinaryHologram, CodebookConfig, GeometricLeeEncoder, LeeEncoderConfig, OpticalCodebook,
    OpticalError, OpticalFieldAlgebra, OpticalRotorField, PhaseSelector, SymbolId,
};
use wasm_bindgen::prelude::*;

/// Convert a checked optical error into a JavaScript `Error` with `code` set
/// to the Rust variant name.
fn to_js_error(error: OpticalError) -> JsValue {
    let name = format!("{error:?}");
    let err = js_sys::Error::new(&name);
    let target: &JsValue = err.as_ref();
    let _ = js_sys::Reflect::set(
        target,
        &JsValue::from_str("code"),
        &JsValue::from_str(&name),
    );
    JsValue::from(err)
}

fn checked<T>(result: Result<T, OpticalError>) -> Result<T, JsValue> {
    result.map_err(to_js_error)
}

/// Validate a JavaScript number before narrowing it to a wasm32 `usize`.
///
/// Rejects non-finite values, negative values, fractional values and values
/// above `u32::MAX`, so a JS `-1`, `0.5` or `2**32 + 1` can never wrap into a
/// valid dimension or index.
fn parse_integer(value: f64) -> Result<usize, OpticalError> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > f64::from(u32::MAX) {
        return Err(OpticalError::InvalidInteger);
    }
    Ok(value as usize)
}

fn parse_dimensions(width: f64, height: f64) -> Result<(usize, usize), JsValue> {
    let width = parse_integer(width).map_err(to_js_error)?;
    let height = parse_integer(height).map_err(to_js_error)?;
    Ok((width, height))
}

fn parse_point(x: f64, y: f64) -> Result<(usize, usize), JsValue> {
    let x = parse_integer(x).map_err(to_js_error)?;
    let y = parse_integer(y).map_err(to_js_error)?;
    Ok((x, y))
}

/// WASM wrapper for OpticalRotorField.
///
/// Represents an optical wavefront as a grid of rotors in Cl(2,0).
/// Each point has phase (rotor angle) and a nonnegative amplitude envelope.
#[wasm_bindgen]
pub struct WasmOpticalRotorField {
    inner: OpticalRotorField,
}

#[wasm_bindgen]
impl WasmOpticalRotorField {
    /// Create from phase and amplitude arrays.
    ///
    /// # Arguments
    /// * `phase` - Phase values in radians (length = width * height)
    /// * `amplitude` - Nonnegative amplitude values (length = width * height)
    /// * `width` - Grid width
    /// * `height` - Grid height
    #[wasm_bindgen(constructor)]
    pub fn new(
        phase: &[f32],
        amplitude: &[f32],
        width: f64,
        height: f64,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalRotorField::new(
            phase.to_vec(),
            amplitude.to_vec(),
            dimensions,
        ))?;
        Ok(Self { inner })
    }

    /// Create from phase array with uniform amplitude of 1.0.
    #[wasm_bindgen(js_name = fromPhase)]
    pub fn from_phase(
        phase: &[f32],
        width: f64,
        height: f64,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalRotorField::from_phase(phase.to_vec(), dimensions))?;
        Ok(Self { inner })
    }

    /// Create with random phase (deterministic from seed).
    #[wasm_bindgen]
    pub fn random(width: f64, height: f64, seed: u64) -> Result<WasmOpticalRotorField, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalRotorField::random(dimensions, seed))?;
        Ok(Self { inner })
    }

    /// Create uniform field (constant phase and amplitude).
    #[wasm_bindgen]
    pub fn uniform(
        phase: f32,
        amplitude: f32,
        width: f64,
        height: f64,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalRotorField::uniform(phase, amplitude, dimensions))?;
        Ok(Self { inner })
    }

    /// Create identity field (phase = 0, amplitude = 1).
    #[wasm_bindgen]
    pub fn identity(width: f64, height: f64) -> Result<WasmOpticalRotorField, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalRotorField::identity(dimensions))?;
        Ok(Self { inner })
    }

    /// Get grid width.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.inner.dimensions().0
    }

    /// Get grid height.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> usize {
        self.inner.dimensions().1
    }

    /// Get total number of points.
    #[wasm_bindgen(getter)]
    pub fn length(&self) -> usize {
        self.inner.len()
    }

    /// Get phase at a point (in radians, range [-π, π]).
    #[wasm_bindgen(js_name = phaseAt)]
    pub fn phase_at(&self, x: f64, y: f64) -> Result<f32, JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.phase_at(x, y))
    }

    /// Get amplitude at a point.
    #[wasm_bindgen(js_name = amplitudeAt)]
    pub fn amplitude_at(&self, x: f64, y: f64) -> Result<f32, JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.amplitude_at(x, y))
    }

    /// Write the phase and envelope of a single pixel.
    ///
    /// A rejected write leaves every stored component unchanged.
    #[wasm_bindgen(js_name = setPixel)]
    pub fn set_pixel(&mut self, x: f64, y: f64, phase: f32, amplitude: f32) -> Result<(), JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.set_pixel(x, y, phase, amplitude))
    }

    /// Get all scalar (cos φ) components.
    #[wasm_bindgen(js_name = getScalars)]
    pub fn get_scalars(&self) -> Vec<f32> {
        self.inner.scalars().to_vec()
    }

    /// Get all bivector (sin φ) components.
    #[wasm_bindgen(js_name = getBivectors)]
    pub fn get_bivectors(&self) -> Vec<f32> {
        self.inner.bivectors().to_vec()
    }

    /// Get all amplitude components.
    #[wasm_bindgen(js_name = getAmplitudes)]
    pub fn get_amplitudes(&self) -> Vec<f32> {
        self.inner.amplitudes().to_vec()
    }

    /// Compute total energy (sum of squared amplitudes) in f64.
    #[wasm_bindgen(js_name = totalEnergy)]
    pub fn total_energy(&self) -> f64 {
        self.inner.total_energy()
    }

    /// Create a normalized copy (total energy = 1).
    #[wasm_bindgen]
    pub fn normalized(&self) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.normalized())?;
        Ok(Self { inner })
    }

    /// Clone this field.
    #[wasm_bindgen(js_name = clone)]
    pub fn clone_field(&self) -> WasmOpticalRotorField {
        Self {
            inner: self.inner.clone(),
        }
    }
}

/// WASM wrapper for BinaryHologram.
///
/// Bit-packed binary pattern for DMD display, the output of Lee encoding.
#[wasm_bindgen]
pub struct WasmBinaryHologram {
    inner: BinaryHologram,
}

#[wasm_bindgen]
impl WasmBinaryHologram {
    /// Create from a byte array of binary values (0 or 1).
    ///
    /// Any other byte value is rejected with `InvalidBit`; it is not treated
    /// as `true`.
    #[wasm_bindgen(constructor)]
    pub fn new(pattern: &[u8], width: f64, height: f64) -> Result<WasmBinaryHologram, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        if pattern.iter().any(|&b| b > 1) {
            return Err(to_js_error(OpticalError::InvalidBit));
        }
        let bools: Vec<bool> = pattern.iter().map(|&b| b != 0).collect();
        let inner = checked(BinaryHologram::from_bools(&bools, dimensions))?;
        Ok(Self { inner })
    }

    /// Admit already bit-packed bytes.
    ///
    /// Bits are LSB-first in row-major order; unused high bits of the final
    /// byte must be zero.
    #[wasm_bindgen(js_name = fromPacked)]
    pub fn from_packed(
        data: Vec<u8>,
        width: f64,
        height: f64,
    ) -> Result<WasmBinaryHologram, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(BinaryHologram::from_packed(data, dimensions))?;
        Ok(Self { inner })
    }

    /// Create an all-zeros hologram.
    #[wasm_bindgen]
    pub fn zeros(width: f64, height: f64) -> Result<WasmBinaryHologram, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(BinaryHologram::zeros(dimensions))?;
        Ok(Self { inner })
    }

    /// Create an all-ones hologram.
    #[wasm_bindgen]
    pub fn ones(width: f64, height: f64) -> Result<WasmBinaryHologram, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(BinaryHologram::ones(dimensions))?;
        Ok(Self { inner })
    }

    /// Get grid width.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.inner.dimensions().0
    }

    /// Get grid height.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> usize {
        self.inner.dimensions().1
    }

    /// Get total number of pixels.
    #[wasm_bindgen(getter)]
    pub fn length(&self) -> usize {
        self.inner.len()
    }

    /// Get pixel value at (x, y).
    #[wasm_bindgen]
    pub fn get(&self, x: f64, y: f64) -> Result<bool, JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.get(x, y))
    }

    /// Set pixel value at (x, y).
    #[wasm_bindgen]
    pub fn set(&mut self, x: f64, y: f64, value: bool) -> Result<(), JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.set(x, y, value))
    }

    /// Toggle pixel at (x, y).
    #[wasm_bindgen]
    pub fn toggle(&mut self, x: f64, y: f64) -> Result<(), JsValue> {
        let (x, y) = parse_point(x, y)?;
        checked(self.inner.toggle(x, y))
    }

    /// Get packed binary data (for hardware interface).
    #[wasm_bindgen(js_name = asBytes)]
    pub fn as_bytes(&self) -> Vec<u8> {
        self.inner.as_bytes().to_vec()
    }

    /// Count of "on" pixels.
    #[wasm_bindgen]
    pub fn popcount(&self) -> usize {
        self.inner.popcount()
    }

    /// Fill factor (fraction of "on" pixels, 0 to 1).
    #[wasm_bindgen(js_name = fillFactor)]
    pub fn fill_factor(&self) -> f32 {
        self.inner.fill_factor()
    }

    /// Compute Hamming distance between two holograms.
    #[wasm_bindgen(js_name = hammingDistance)]
    pub fn hamming_distance(&self, other: &WasmBinaryHologram) -> Result<usize, JsValue> {
        checked(self.inner.hamming_distance(&other.inner))
    }

    /// Compute normalized Hamming distance (0 to 1).
    #[wasm_bindgen(js_name = normalizedHammingDistance)]
    pub fn normalized_hamming_distance(&self, other: &WasmBinaryHologram) -> Result<f32, JsValue> {
        checked(self.inner.normalized_hamming_distance(&other.inner))
    }

    /// XOR two holograms.
    #[wasm_bindgen]
    pub fn xor(&self, other: &WasmBinaryHologram) -> Result<WasmBinaryHologram, JsValue> {
        let inner = checked(self.inner.xor(&other.inner))?;
        Ok(Self { inner })
    }

    /// Create an inverted copy.
    #[wasm_bindgen]
    pub fn inverted(&self) -> WasmBinaryHologram {
        Self {
            inner: self.inner.inverted(),
        }
    }

    /// Convert to boolean array (as u8: 0 = false, 1 = true).
    #[wasm_bindgen(js_name = toBools)]
    pub fn to_bools(&self) -> Vec<u8> {
        self.inner.to_bools().iter().map(|&b| b as u8).collect()
    }
}

/// WASM wrapper for GeometricLeeEncoder.
///
/// Encodes optical rotor fields to binary holograms using Lee's method.
#[wasm_bindgen]
pub struct WasmGeometricLeeEncoder {
    inner: GeometricLeeEncoder,
}

#[wasm_bindgen]
impl WasmGeometricLeeEncoder {
    /// Create encoder with configuration.
    ///
    /// # Arguments
    /// * `width` - Grid width
    /// * `height` - Grid height
    /// * `carrier_frequency` - Carrier frequency in cycles per pixel
    /// * `carrier_angle` - Carrier direction angle (radians, 0 = horizontal)
    #[wasm_bindgen(constructor)]
    pub fn new(
        width: f64,
        height: f64,
        carrier_frequency: f32,
        carrier_angle: f32,
    ) -> Result<WasmGeometricLeeEncoder, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let config = checked(LeeEncoderConfig::with_angle(
            dimensions,
            carrier_frequency,
            carrier_angle,
        ))?;
        let inner = checked(GeometricLeeEncoder::new(config))?;
        Ok(Self { inner })
    }

    /// Create encoder with horizontal carrier (angle = 0).
    #[wasm_bindgen(js_name = withFrequency)]
    pub fn with_frequency(
        width: f64,
        height: f64,
        carrier_frequency: f32,
    ) -> Result<WasmGeometricLeeEncoder, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(GeometricLeeEncoder::with_frequency(
            dimensions,
            carrier_frequency,
        ))?;
        Ok(Self { inner })
    }

    /// Encode normalized field amplitude, with positive-order gain 1/π.
    #[wasm_bindgen(js_name = encodeAmplitude)]
    pub fn encode_amplitude(
        &self,
        field: &WasmOpticalRotorField,
    ) -> Result<WasmBinaryHologram, JsValue> {
        let inner = checked(self.inner.encode_amplitude(&field.inner))?;
        Ok(WasmBinaryHologram { inner })
    }

    /// Encode independent pulse widths; the phase field's envelope is ignored.
    #[wasm_bindgen(js_name = encodeDuty)]
    pub fn encode_duty(
        &self,
        phase: &WasmOpticalRotorField,
        duty: &[f32],
    ) -> Result<WasmBinaryHologram, JsValue> {
        let inner = checked(self.inner.encode_duty(&phase.inner, duty))?;
        Ok(WasmBinaryHologram { inner })
    }

    /// Pixel mean of local ideal one-order power relative to incident intensity.
    #[wasm_bindgen(js_name = idealOrderPowerAmplitude)]
    pub fn ideal_order_power_amplitude(
        &self,
        field: &WasmOpticalRotorField,
    ) -> Result<f64, JsValue> {
        checked(self.inner.ideal_order_power_amplitude(&field.inner))
    }

    /// Local ideal one-order power averaged across widths, not measured bin power.
    #[wasm_bindgen(js_name = idealOrderPowerDuty)]
    pub fn ideal_order_power_duty(&self, duty: &[f32]) -> Result<f64, JsValue> {
        checked(self.inner.ideal_order_power_duty(duty))
    }

    /// Compute the modulated rotor field (before thresholding).
    #[wasm_bindgen]
    pub fn modulate(
        &self,
        field: &WasmOpticalRotorField,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.modulate(&field.inner))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Get carrier frequency.
    #[wasm_bindgen(getter, js_name = carrierFrequency)]
    pub fn carrier_frequency(&self) -> f32 {
        self.inner.config().carrier_frequency()
    }

    /// Get carrier angle.
    #[wasm_bindgen(getter, js_name = carrierAngle)]
    pub fn carrier_angle(&self) -> f32 {
        self.inner.config().carrier_angle()
    }

    /// Get encoder width.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.inner.dimensions().0
    }

    /// Get encoder height.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> usize {
        self.inner.dimensions().1
    }
}

/// WASM wrapper for OpticalFieldAlgebra.
///
/// Provides VSA operations on rotor fields: bind, bundle, similarity, and
/// certified reciprocal unbinding.
#[wasm_bindgen]
pub struct WasmOpticalFieldAlgebra {
    inner: OpticalFieldAlgebra,
}

#[wasm_bindgen]
impl WasmOpticalFieldAlgebra {
    /// Create new algebra instance for fields of the given dimensions.
    #[wasm_bindgen(constructor)]
    pub fn new(width: f64, height: f64) -> Result<WasmOpticalFieldAlgebra, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let inner = checked(OpticalFieldAlgebra::new(dimensions))?;
        Ok(Self { inner })
    }

    /// Get algebra width.
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> usize {
        self.inner.dimensions().0
    }

    /// Get algebra height.
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> usize {
        self.inner.dimensions().1
    }

    /// Create identity field (phase = 0, amplitude = 1).
    #[wasm_bindgen]
    pub fn identity(&self) -> WasmOpticalRotorField {
        WasmOpticalRotorField {
            inner: self.inner.identity(),
        }
    }

    /// Create random field.
    #[wasm_bindgen]
    pub fn random(&self, seed: u64) -> WasmOpticalRotorField {
        WasmOpticalRotorField {
            inner: self.inner.random(seed),
        }
    }

    /// Bind two fields (pointwise rotor product).
    ///
    /// Creates an association: bound = A ⊗ B.
    /// Unbind with: B ≈ unbind(A, bound).
    #[wasm_bindgen]
    pub fn bind(
        &self,
        a: &WasmOpticalRotorField,
        b: &WasmOpticalRotorField,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.bind(&a.inner, &b.inner))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Bundle multiple fields (weighted superposition).
    ///
    /// # Arguments
    /// * `fields` - Fields to bundle
    /// * `weights` - Weights for each field
    #[wasm_bindgen]
    pub fn bundle(
        &self,
        fields: Vec<WasmOpticalRotorField>,
        weights: &[f32],
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let owned_fields: Vec<OpticalRotorField> = fields.into_iter().map(|f| f.inner).collect();
        let inner = checked(self.inner.bundle(&owned_fields, weights))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Bundle with uniform weights (1/n).
    #[wasm_bindgen(js_name = bundleUniform)]
    pub fn bundle_uniform(
        &self,
        fields: Vec<WasmOpticalRotorField>,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let owned_fields: Vec<OpticalRotorField> = fields.into_iter().map(|f| f.inner).collect();
        let inner = checked(self.inner.bundle_uniform(&owned_fields))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Compute similarity between two fields.
    ///
    /// Returns normalized inner product.
    /// Range: [-1, 1], where 1 = identical phase.
    #[wasm_bindgen]
    pub fn similarity(
        &self,
        a: &WasmOpticalRotorField,
        b: &WasmOpticalRotorField,
    ) -> Result<f32, JsValue> {
        checked(self.inner.similarity(&a.inner, &b.inner))
    }

    /// Conjugate a field (rotor reverse / phase negation).
    ///
    /// The envelope is unchanged. This is an adjoint, not a reciprocal.
    #[wasm_bindgen]
    pub fn conjugate(
        &self,
        field: &WasmOpticalRotorField,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.conjugate(&field.inner))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Certified reciprocal: conjugate direction and invert the envelope.
    #[wasm_bindgen(js_name = checkedInverse)]
    pub fn checked_inverse(
        &self,
        field: &WasmOpticalRotorField,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.checked_inverse(&field.inner))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Unbind operation: retrieve an associated value.
    ///
    /// Given `bound = bind(key, value)`, calling `unbind(key, bound)`
    /// returns (approximately) `value`.
    #[wasm_bindgen]
    pub fn unbind(
        &self,
        key: &WasmOpticalRotorField,
        bound: &WasmOpticalRotorField,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.unbind(&key.inner, &bound.inner))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Scale a field's amplitude by a constant factor.
    #[wasm_bindgen]
    pub fn scale(
        &self,
        field: &WasmOpticalRotorField,
        factor: f32,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.scale(&field.inner, factor))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Add a constant phase to all pixels.
    #[wasm_bindgen(js_name = addPhase)]
    pub fn add_phase(
        &self,
        field: &WasmOpticalRotorField,
        phase: f32,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        let inner = checked(self.inner.add_phase(&field.inner, phase))?;
        Ok(WasmOpticalRotorField { inner })
    }

    /// Compute the average phase (circular mean) of a field.
    #[wasm_bindgen(js_name = meanPhase)]
    pub fn mean_phase(&self, field: &WasmOpticalRotorField) -> Result<f32, JsValue> {
        checked(self.inner.mean_phase(&field.inner))
    }

    /// Compute phase variance (circular variance) of a field.
    #[wasm_bindgen(js_name = phaseVariance)]
    pub fn phase_variance(&self, field: &WasmOpticalRotorField) -> Result<f32, JsValue> {
        checked(self.inner.phase_variance(&field.inner))
    }
}

/// WASM wrapper for OpticalCodebook.
///
/// Maps symbols to deterministically-generated rotor fields.
#[wasm_bindgen]
pub struct WasmOpticalCodebook {
    inner: OpticalCodebook,
}

#[wasm_bindgen]
impl WasmOpticalCodebook {
    /// Create a new codebook.
    ///
    /// # Arguments
    /// * `width` - Field grid width
    /// * `height` - Field grid height
    /// * `base_seed` - Base seed for deterministic generation
    #[wasm_bindgen(constructor)]
    pub fn new(width: f64, height: f64, base_seed: u64) -> Result<WasmOpticalCodebook, JsValue> {
        let dimensions = parse_dimensions(width, height)?;
        let config = checked(CodebookConfig::new(dimensions, base_seed))?;
        let inner = checked(OpticalCodebook::new(config))?;
        Ok(Self { inner })
    }

    /// Register a symbol with auto-generated seed.
    #[wasm_bindgen]
    pub fn register(&mut self, symbol: &str) -> Result<(), JsValue> {
        checked(self.inner.register(SymbolId::new(symbol)))
    }

    /// Register a symbol with specific seed.
    #[wasm_bindgen(js_name = registerWithSeed)]
    pub fn register_with_seed(&mut self, symbol: &str, seed: u64) {
        self.inner.register_with_seed(SymbolId::new(symbol), seed);
    }

    /// Change only future derivations.
    #[wasm_bindgen(js_name = enableV1Registration)]
    pub fn enable_v1_registration(&mut self) {
        self.inner.enable_v1_registration();
    }

    /// Register multiple symbols at once.
    #[wasm_bindgen(js_name = registerAll)]
    pub fn register_all(&mut self, symbols: Vec<String>) -> Result<(), JsValue> {
        let ids: Vec<SymbolId> = symbols.into_iter().map(SymbolId::new).collect();
        checked(self.inner.register_all(ids))
    }

    /// Get or generate field for a symbol.
    #[wasm_bindgen]
    pub fn get(&mut self, symbol: &str) -> Option<WasmOpticalRotorField> {
        self.inner
            .get(&SymbolId::new(symbol))
            .map(|f| WasmOpticalRotorField { inner: f.clone() })
    }

    /// Generate field without caching.
    #[wasm_bindgen]
    pub fn generate(&self, symbol: &str) -> Option<WasmOpticalRotorField> {
        self.inner
            .generate(&SymbolId::new(symbol))
            .map(|f| WasmOpticalRotorField { inner: f })
    }

    /// Check if a symbol is registered.
    #[wasm_bindgen]
    pub fn contains(&self, symbol: &str) -> bool {
        self.inner.contains(&SymbolId::new(symbol))
    }

    /// Get the seed for a registered symbol.
    #[wasm_bindgen(js_name = getSeed)]
    pub fn get_seed(&self, symbol: &str) -> Option<u64> {
        self.inner.get_seed(&SymbolId::new(symbol))
    }

    /// Number of registered symbols.
    #[wasm_bindgen(getter)]
    pub fn length(&self) -> usize {
        self.inner.len()
    }

    /// Check if codebook is empty.
    #[wasm_bindgen(js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Get all registered symbol names.
    #[wasm_bindgen]
    pub fn symbols(&self) -> Vec<String> {
        self.inner
            .symbols()
            .map(|s| s.as_str().to_string())
            .collect()
    }

    /// Clear the field cache (seeds retained).
    #[wasm_bindgen(js_name = clearCache)]
    pub fn clear_cache(&mut self) {
        self.inner.clear_cache();
    }

    /// Remove a symbol from the codebook.
    #[wasm_bindgen]
    pub fn remove(&mut self, symbol: &str) -> bool {
        self.inner.remove(&SymbolId::new(symbol))
    }
}

/// Ordered phase selection on a checked grid; list calls borrow their inputs.
#[wasm_bindgen]
pub struct WasmPhaseSelector {
    inner: PhaseSelector,
}

// Unlike the infallible js_sys binding, this catches a revoked array proxy.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = Array, js_name = isArray)]
    fn checked_is_array(value: &JsValue) -> Result<bool, JsValue>;
}

// Vec<WasmOpticalRotorField> transfers ownership through wasm-bindgen. Instead
// bridge each JS handle as a shared Rust reference for the synchronous call.
fn copy_fields(fields: &JsValue) -> Result<Vec<OpticalRotorField>, JsValue> {
    let invalid = || to_js_error(OpticalError::InvalidFieldList);
    if !checked_is_array(fields).map_err(|_| invalid())? {
        return Err(invalid());
    }
    // Snapshot JS references first. A proxy may throw on length or an index,
    // and a getter can run arbitrary JS. Never run it inside a field borrow.
    let length = js_sys::Reflect::get(fields, &"length".into())
        .map_err(|_| invalid())?
        .as_f64()
        .ok_or_else(invalid)?;
    let length = parse_integer(length).map_err(|_| invalid())?;
    let mut handles = Vec::new();
    for i in 0..length {
        let handle = js_sys::Reflect::get_u32(fields, i as u32).map_err(|_| invalid())?;
        if !handle.is_object() {
            return Err(invalid());
        }
        handles.push(handle);
    }
    let mut result = Vec::new();
    {
        let mut copy = |f: &WasmOpticalRotorField| result.push(f.inner.clone());
        let callback=wasm_bindgen::closure::ScopedClosure::<dyn FnMut(&WasmOpticalRotorField)>::borrow_mut_assert_unwind_safe(&mut copy);
        let function: &js_sys::Function = callback.as_ref().unchecked_ref();
        for handle in handles {
            function
                .call1(&JsValue::UNDEFINED, &handle)
                .map_err(|_| invalid())?;
        }
    }
    Ok(result)
}

#[wasm_bindgen(typescript_custom_section)]
const MATCH_TYPE: &str =
    "export interface OpticalPhaseMatch { index: number; meanDistance: number; }";

#[wasm_bindgen]
impl WasmPhaseSelector {
    /// Create a selector on (width,height).
    #[wasm_bindgen(constructor)]
    pub fn new(width: f64, height: f64) -> Result<WasmPhaseSelector, JsValue> {
        Ok(Self {
            inner: checked(PhaseSelector::new(parse_dimensions(width, height)?))?,
        })
    }
    /// Pixelwise minimum of absolute principal phase, first on exact ties.
    #[wasm_bindgen(js_name=minAbsPhase)]
    pub fn min_abs_phase(
        &self,
        #[wasm_bindgen(unchecked_param_type = "WasmOpticalRotorField[]")] fields: &JsValue,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        Ok(WasmOpticalRotorField {
            inner: checked(self.inner.min_abs_phase(&copy_fields(fields)?))?,
        })
    }
    /// Pixelwise maximum of absolute principal phase, first on exact ties.
    #[wasm_bindgen(js_name=maxAbsPhase)]
    pub fn max_abs_phase(
        &self,
        #[wasm_bindgen(unchecked_param_type = "WasmOpticalRotorField[]")] fields: &JsValue,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        Ok(WasmOpticalRotorField {
            inner: checked(self.inner.max_abs_phase(&copy_fields(fields)?))?,
        })
    }
    /// Coherently mix complex fields with distance-dependent weights.
    #[wasm_bindgen(js_name=softMinPair)]
    pub fn soft_min_pair(
        &self,
        a: &WasmOpticalRotorField,
        b: &WasmOpticalRotorField,
        beta: f32,
    ) -> Result<WasmOpticalRotorField, JsValue> {
        Ok(WasmOpticalRotorField {
            inner: checked(self.inner.soft_min_pair(&a.inner, &b.inner, beta))?,
        })
    }
    /// Principal angle in radians, averaged across all pixels.
    #[wasm_bindgen(js_name=meanPhaseDistance)]
    pub fn mean_phase_distance(
        &self,
        a: &WasmOpticalRotorField,
        b: &WasmOpticalRotorField,
    ) -> Result<f64, JsValue> {
        checked(self.inner.mean_phase_distance(&a.inner, &b.inner))
    }
    /// Return the index and score of the closest complete book entry.
    #[wasm_bindgen(js_name=nearestCodeword,unchecked_return_type="OpticalPhaseMatch")]
    pub fn nearest_codeword(
        &self,
        query: &WasmOpticalRotorField,
        #[wasm_bindgen(unchecked_param_type = "WasmOpticalRotorField[]")] book: &JsValue,
    ) -> Result<JsValue, JsValue> {
        let m = checked(
            self.inner
                .nearest_codeword(&query.inner, &copy_fields(book)?),
        )?;
        let obj = js_sys::Object::new();
        js_sys::Reflect::set(&obj, &"index".into(), &m.index.into())?;
        js_sys::Reflect::set(&obj, &"meanDistance".into(), &m.mean_distance.into())?;
        Ok(obj.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::*;

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_rotor_field_creation() {
        let field = WasmOpticalRotorField::random(32.0, 32.0, 42).unwrap();
        assert_eq!(field.width(), 32);
        assert_eq!(field.height(), 32);
        assert_eq!(field.length(), 1024);
    }

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_hologram_creation() {
        let zeros = WasmBinaryHologram::zeros(16.0, 16.0).unwrap();
        assert_eq!(zeros.popcount(), 0);

        let ones = WasmBinaryHologram::ones(16.0, 16.0).unwrap();
        assert_eq!(ones.popcount(), 256);
    }

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_lee_encoding() {
        let field = WasmOpticalRotorField::uniform(0.0, 0.5, 32.0, 32.0).unwrap();
        let encoder = WasmGeometricLeeEncoder::with_frequency(32.0, 32.0, 0.25).unwrap();
        let hologram = encoder.encode_amplitude(&field).unwrap();

        assert_eq!(hologram.width(), 32);
        assert_eq!(hologram.height(), 32);
    }

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_field_algebra() {
        let algebra = WasmOpticalFieldAlgebra::new(16.0, 16.0).unwrap();
        let field1 = WasmOpticalRotorField::random(16.0, 16.0, 42).unwrap();
        let field2 = WasmOpticalRotorField::random(16.0, 16.0, 43).unwrap();

        let bound = algebra.bind(&field1, &field2).unwrap();
        assert_eq!(bound.width(), 16);

        let sim = algebra.similarity(&field1, &field1).unwrap();
        assert!((sim - 1.0).abs() < 1e-5);
    }

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_codebook() {
        let mut codebook = WasmOpticalCodebook::new(32.0, 32.0, 12345).unwrap();
        codebook.register("AGENT").unwrap();
        codebook.register("ACTION").unwrap();

        assert_eq!(codebook.length(), 2);
        assert!(codebook.contains("AGENT"));
        assert!(!codebook.contains("UNKNOWN"));

        let field = codebook.get("AGENT").unwrap();
        assert_eq!(field.width(), 32);
    }

    #[wasm_bindgen_test]
    #[allow(dead_code)]
    fn test_phase_selector() {
        let selector = WasmPhaseSelector::new(8.0, 8.0).unwrap();
        let field1 = WasmOpticalRotorField::random(8.0, 8.0, 1).unwrap();
        let field2 = WasmOpticalRotorField::random(8.0, 8.0, 2).unwrap();

        let result = selector.soft_min_pair(&field1, &field2, 1.0).unwrap();
        assert_eq!(result.width(), 8);
    }

    #[test]
    fn test_js_integer_boundary() {
        assert_eq!(parse_integer(0.0).unwrap(), 0);
        assert_eq!(parse_integer(1024.0).unwrap(), 1024);
        assert_eq!(
            parse_integer(f64::from(u32::MAX)).unwrap(),
            u32::MAX as usize
        );
        for bad in [
            -1.0,
            0.5,
            f64::from(u32::MAX) + 1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(
                parse_integer(bad).unwrap_err(),
                OpticalError::InvalidInteger
            );
        }
    }
}
