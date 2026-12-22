//! GPU-accelerated holographic memory operations
//!
//! This module provides GPU acceleration for Vector Symbolic Architecture (VSA)
//! operations using WebGPU/wgpu compute shaders.
//!
//! The 0.20 public v1 surface is intentionally explicit about its validated
//! scope: `GpuHolographic` operates on the canonical 256-dimensional
//! `ProductCl3x32` representation, uses GPU kernels for batch binding and
//! similarity when batch sizes cross the GPU heuristic, and keeps unbinding and
//! bundling on the CPU correctness path. `GpuOpticalField` provides GPU-backed
//! rotor binding, similarity reduction, and Lee amplitude encoding for finite
//! optical fields with matching dimensions. Optical admission, arithmetic and
//! carrier failures surface as [`GpuHolographicError::Optical`] carrying the
//! frozen [`amari_holographic::optical::OpticalError`] variant.
//!
//! # Supported Operations
//!
//! - **Batch Binding**: GPU-accelerated geometric product for many key-value pairs
//! - **Batch Unbinding**: Parallel retrieval operations
//! - **Batch Similarity**: Efficient similarity computation across large codebooks
//! - **Batch Bundling**: Parallel superposition of multiple representations
//!
//! # Performance
//!
//! GPU acceleration is beneficial for:
//! - Batch sizes > 100 items
//! - Large codebook operations (resonator cleanup)
//! - Memory operations with many stored items
//!
//! For small operations, CPU fallback is used automatically.

use amari_holographic::{AlgebraConfig, BindingAlgebra, HolographicMemory, ProductCliffordAlgebra};
use thiserror::Error;
use wgpu::util::DeviceExt;

/// Type alias for commonly used ProductClifford algebra
pub type ProductCl3x32 = ProductCliffordAlgebra<32>;

const PRODUCT_CL3X32_DIMENSION: usize = ProductCl3x32::DIMENSION;

/// Errors specific to GPU holographic operations
#[derive(Error, Debug)]
pub enum GpuHolographicError {
    #[error("GPU initialization failed: {0}")]
    InitializationError(String),

    #[error("GPU buffer error: {0}")]
    BufferError(String),

    #[error("Shader compilation error: {0}")]
    ShaderError(String),

    #[error("Dimension mismatch: expected {expected}, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },

    #[error("Holographic algebra error: {0}")]
    AlgebraError(String),

    /// Underlying memory rejected an operation without changing its state.
    #[error(transparent)]
    Memory(#[from] amari_holographic::memory::HolographicError),

    /// Optical field law rejected the operation; the cause is the frozen
    /// typed optical error rather than a GPU-specific string.
    #[error("optical field error: {0}")]
    Optical(#[from] amari_holographic::optical::OpticalError),
}

/// Result type for GPU holographic operations
pub type GpuHolographicResult<T> = Result<T, GpuHolographicError>;

/// GPU-accelerated holographic operations
///
/// Provides batch operations for VSA using WebGPU compute shaders.
/// Automatically falls back to CPU for small batch sizes.
pub struct GpuHolographic {
    adapter_info: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
    bind_pipeline: wgpu::ComputePipeline,
    similarity_pipeline: wgpu::ComputePipeline,
    bundle_pipeline: wgpu::ComputePipeline,
    dimension: usize,
}

impl GpuHolographic {
    /// Initialize GPU context for holographic operations
    ///
    /// # Arguments
    /// * `dimension` - The dimension of the algebra. The validated v1 GPU path supports
    ///   only 256-dimensional `ProductCl3x32` vectors.
    pub async fn new(dimension: usize) -> GpuHolographicResult<Self> {
        if dimension != PRODUCT_CL3X32_DIMENSION {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: PRODUCT_CL3X32_DIMENSION,
                actual: dimension,
            });
        }

        let instance = wgpu::Instance::default();

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| {
                GpuHolographicError::InitializationError("No GPU adapter found".to_string())
            })?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Amari Holographic GPU Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await
            .map_err(|e| GpuHolographicError::InitializationError(e.to_string()))?;

        // Create compute pipelines
        let bind_pipeline = Self::create_bind_pipeline(&device, dimension)?;
        let similarity_pipeline = Self::create_similarity_pipeline(&device, dimension)?;
        let bundle_pipeline = Self::create_bundle_pipeline(&device, dimension)?;

        Ok(Self {
            device,
            queue,
            bind_pipeline,
            similarity_pipeline,
            bundle_pipeline,
            dimension,
            adapter_info: adapter.get_info(),
        })
    }

    /// Adapter actually used for GPU dispatch and readback.
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Create GPU context for ProductCl3x32 (256-dimensional)
    pub async fn new_product_cl3x32() -> GpuHolographicResult<Self> {
        Self::new(256).await
    }

    /// Batch binding operation (geometric product for holographic binding)
    ///
    /// Computes `result[i] = keys[i] ⊛ values[i]` for all i.
    ///
    /// # Arguments
    /// * `keys` - Flat array of key coefficients (batch_size * dimension)
    /// * `values` - Flat array of value coefficients (batch_size * dimension)
    ///
    /// # Returns
    /// Flat array of bound pair coefficients
    pub async fn batch_bind(&self, keys: &[f64], values: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = self.validate_flat_pair_inputs(keys, values)?;

        // For small batches, use CPU
        if batch_size < 100 {
            return self.batch_bind_cpu(keys, values);
        }

        self.batch_bind_gpu(keys, values).await
    }

    /// Batch unbinding operation.
    ///
    /// Computes `result[i] = keys[i]⁻¹ ⊛ bounds[i]` for all i. This path remains
    /// CPU-backed for correctness because the GPU inverse kernel is not part of
    /// the validated v1 surface.
    pub async fn batch_unbind(
        &self,
        keys: &[f64],
        bounds: &[f64],
    ) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = self.validate_flat_pair_inputs(keys, bounds)?;

        // For small batches, use CPU
        if batch_size < 100 {
            return self.batch_unbind_cpu(keys, bounds);
        }

        // GPU unbinding requires computing inverse first
        // For now, use CPU for correctness
        self.batch_unbind_cpu(keys, bounds)
    }

    /// Batch similarity computation
    ///
    /// Computes cosine similarity between all pairs.
    ///
    /// # Arguments
    /// * `a_batch` - First set of vectors (batch_size * dimension)
    /// * `b_batch` - Second set of vectors (batch_size * dimension)
    ///
    /// # Returns
    /// Array of similarity values (batch_size)
    pub async fn batch_similarity(
        &self,
        a_batch: &[f64],
        b_batch: &[f64],
    ) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = self.validate_flat_pair_inputs(a_batch, b_batch)?;

        // For small batches, use CPU
        if batch_size < 100 {
            return self.batch_similarity_cpu(a_batch, b_batch);
        }

        self.batch_similarity_gpu(a_batch, b_batch).await
    }

    /// Batch bundling operation.
    ///
    /// Computes `ProductCl3x32::bundle(..., beta = 1.0)` for each pair. This is
    /// intentionally CPU-backed in v1 so it matches `amari-holographic` soft
    /// bundling semantics instead of the older experimental element-wise shader.
    pub async fn batch_bundle(
        &self,
        a_batch: &[f64],
        b_batch: &[f64],
    ) -> GpuHolographicResult<Vec<f64>> {
        let _batch_size = self.validate_flat_pair_inputs(a_batch, b_batch)?;

        self.batch_bundle_cpu(a_batch, b_batch)
    }

    /// Find most similar item in codebook (for resonator cleanup)
    ///
    /// # Arguments
    /// * `query` - Query vector coefficients (dimension)
    /// * `codebook` - Codebook vectors (codebook_size * dimension)
    ///
    /// # Returns
    /// (best_index, best_similarity)
    pub async fn find_most_similar(
        &self,
        query: &[f64],
        codebook: &[f64],
    ) -> GpuHolographicResult<(usize, f64)> {
        if query.len() != self.dimension {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: self.dimension,
                actual: query.len(),
            });
        }

        self.validate_flat_input(query)?;
        self.validate_flat_input(codebook)?;
        let codebook_size = codebook.len() / self.dimension;
        if codebook_size == 0 {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: self.dimension,
                actual: 0,
            });
        }

        // Compute similarities with all codebook items
        let queries = query.repeat(codebook_size);
        let similarities = self.batch_similarity(&queries, codebook).await?;

        // Find maximum
        let (best_idx, best_sim) = similarities
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, s)| (i, *s))
            .unwrap_or((0, 0.0));

        Ok((best_idx, best_sim))
    }

    /// Heuristic to determine if GPU should be used
    pub fn should_use_gpu(batch_size: usize) -> bool {
        batch_size >= 100
    }

    fn validate_flat_pair_inputs(&self, a: &[f64], b: &[f64]) -> GpuHolographicResult<usize> {
        if a.len() != b.len() {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: a.len(),
                actual: b.len(),
            });
        }
        self.validate_flat_input(a)
    }

    fn validate_flat_input(&self, input: &[f64]) -> GpuHolographicResult<usize> {
        if !input.len().is_multiple_of(self.dimension) {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: input.len().next_multiple_of(self.dimension),
                actual: input.len(),
            });
        }
        if let Some((index, _)) = input
            .iter()
            .enumerate()
            .find(|(_, value)| !value.is_finite())
        {
            return Err(GpuHolographicError::BufferError(format!(
                "holographic coefficient {index} is not finite"
            )));
        }
        Ok(input.len() / self.dimension)
    }

    // ========================================================================
    // CPU fallback implementations
    // ========================================================================

    fn batch_bind_cpu(&self, keys: &[f64], values: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = keys.len() / self.dimension;
        let mut results = Vec::with_capacity(keys.len());

        for i in 0..batch_size {
            let start = i * self.dimension;
            let end = start + self.dimension;

            let key = ProductCl3x32::from_coefficients(&keys[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            let value = ProductCl3x32::from_coefficients(&values[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;

            let bound = key.bind(&value);
            results.extend(bound.to_coefficients());
        }

        Ok(results)
    }

    fn batch_unbind_cpu(&self, keys: &[f64], bounds: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = keys.len() / self.dimension;
        let mut results = Vec::with_capacity(keys.len());

        for i in 0..batch_size {
            let start = i * self.dimension;
            let end = start + self.dimension;

            let key = ProductCl3x32::from_coefficients(&keys[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            let bound = ProductCl3x32::from_coefficients(&bounds[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;

            let unbound = key
                .unbind(&bound)
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            results.extend(unbound.to_coefficients());
        }

        Ok(results)
    }

    fn batch_similarity_cpu(&self, a: &[f64], b: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = a.len() / self.dimension;
        let mut results = Vec::with_capacity(batch_size);

        for i in 0..batch_size {
            let start = i * self.dimension;
            let end = start + self.dimension;

            let a_vec = ProductCl3x32::from_coefficients(&a[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            let b_vec = ProductCl3x32::from_coefficients(&b[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;

            results.push(
                a_vec
                    .similarity(&b_vec)
                    .map_err(|e| GpuHolographicError::AlgebraError(e.to_string()))?,
            );
        }

        Ok(results)
    }

    fn batch_bundle_cpu(&self, a: &[f64], b: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = a.len() / self.dimension;
        let mut results = Vec::with_capacity(a.len());

        for i in 0..batch_size {
            let start = i * self.dimension;
            let end = start + self.dimension;

            let a_vec = ProductCl3x32::from_coefficients(&a[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            let b_vec = ProductCl3x32::from_coefficients(&b[start..end])
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;

            let bundled = a_vec
                .bundle(&b_vec, 1.0)
                .map_err(|e| GpuHolographicError::AlgebraError(format!("{}", e)))?;
            results.extend(bundled.to_coefficients());
        }

        Ok(results)
    }

    // ========================================================================
    // GPU implementations
    // ========================================================================

    async fn batch_bind_gpu(&self, keys: &[f64], values: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = keys.len() / self.dimension;

        // Convert to f32 for GPU
        let keys_f32: Vec<f32> = keys.iter().map(|&x| x as f32).collect();
        let values_f32: Vec<f32> = values.iter().map(|&x| x as f32).collect();

        // Create GPU buffers
        let keys_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Keys Buffer"),
                contents: bytemuck::cast_slice(&keys_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let values_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Values Buffer"),
                contents: bytemuck::cast_slice(&values_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let output_size = (keys.len() * std::mem::size_of::<f32>()) as u64;
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Output Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Staging Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.bind_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bind Compute Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: keys_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: values_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch compute shader
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Bind Compute Encoder"),
            });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Bind Compute Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&self.bind_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups(batch_size as u32, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging_buffer, 0, output_size);

        self.queue.submit(Some(encoder.finish()));

        // Read back results
        let buffer_slice = staging_buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.device.poll(wgpu::Maintain::Wait);
        receiver
            .await
            .map_err(|_| GpuHolographicError::BufferError("Channel error".to_string()))?
            .map_err(|e| GpuHolographicError::BufferError(e.to_string()))?;

        let data = buffer_slice.get_mapped_range();
        let result_f32: &[f32] = bytemuck::cast_slice(&data);
        let result: Vec<f64> = result_f32.iter().map(|&x| x as f64).collect();

        drop(data);
        staging_buffer.unmap();

        Ok(result)
    }

    async fn batch_similarity_gpu(&self, a: &[f64], b: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = a.len() / self.dimension;

        // Convert to f32 for GPU
        let a_f32: Vec<f32> = a.iter().map(|&x| x as f32).collect();
        let b_f32: Vec<f32> = b.iter().map(|&x| x as f32).collect();

        // Create GPU buffers
        let a_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("A Buffer"),
                contents: bytemuck::cast_slice(&a_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("B Buffer"),
                contents: bytemuck::cast_slice(&b_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let output_size = (batch_size * std::mem::size_of::<f32>()) as u64;
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Similarity Output Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Staging Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.similarity_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Similarity Compute Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: a_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch compute shader
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Similarity Compute Encoder"),
            });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Similarity Compute Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&self.similarity_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups(batch_size.div_ceil(64) as u32, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging_buffer, 0, output_size);

        self.queue.submit(Some(encoder.finish()));

        // Read back results
        let buffer_slice = staging_buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.device.poll(wgpu::Maintain::Wait);
        receiver
            .await
            .map_err(|_| GpuHolographicError::BufferError("Channel error".to_string()))?
            .map_err(|e| GpuHolographicError::BufferError(e.to_string()))?;

        let data = buffer_slice.get_mapped_range();
        let result_f32: &[f32] = bytemuck::cast_slice(&data);
        let result: Vec<f64> = result_f32.iter().map(|&x| x as f64).collect();

        drop(data);
        staging_buffer.unmap();

        Ok(result)
    }

    #[allow(dead_code)] // retained as redesign-pending shader path; public v1 uses CPU bundling
    async fn batch_bundle_gpu(&self, a: &[f64], b: &[f64]) -> GpuHolographicResult<Vec<f64>> {
        let batch_size = a.len() / self.dimension;

        // Convert to f32 for GPU
        let a_f32: Vec<f32> = a.iter().map(|&x| x as f32).collect();
        let b_f32: Vec<f32> = b.iter().map(|&x| x as f32).collect();

        // Create GPU buffers
        let a_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("A Buffer"),
                contents: bytemuck::cast_slice(&a_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("B Buffer"),
                contents: bytemuck::cast_slice(&b_f32),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let output_size = (a.len() * std::mem::size_of::<f32>()) as u64;
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Bundle Output Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Staging Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.bundle_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bundle Compute Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: a_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch compute shader
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Bundle Compute Encoder"),
            });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Bundle Compute Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&self.bundle_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups(batch_size as u32, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging_buffer, 0, output_size);

        self.queue.submit(Some(encoder.finish()));

        // Read back results
        let buffer_slice = staging_buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.device.poll(wgpu::Maintain::Wait);
        receiver
            .await
            .map_err(|_| GpuHolographicError::BufferError("Channel error".to_string()))?
            .map_err(|e| GpuHolographicError::BufferError(e.to_string()))?;

        let data = buffer_slice.get_mapped_range();
        let result_f32: &[f32] = bytemuck::cast_slice(&data);
        let result: Vec<f64> = result_f32.iter().map(|&x| x as f64).collect();

        drop(data);
        staging_buffer.unmap();

        Ok(result)
    }

    // ========================================================================
    // Pipeline creation
    // ========================================================================

    fn create_bind_pipeline(
        device: &wgpu::Device,
        dimension: usize,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader_source = Self::get_bind_shader(dimension);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Holographic Bind Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(shader_source)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Holographic Bind Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    fn create_similarity_pipeline(
        device: &wgpu::Device,
        dimension: usize,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader_source = Self::get_similarity_shader(dimension);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Holographic Similarity Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(shader_source)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Holographic Similarity Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    fn create_bundle_pipeline(
        device: &wgpu::Device,
        dimension: usize,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader_source = Self::get_bundle_shader(dimension);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Holographic Bundle Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(shader_source)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Holographic Bundle Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    // ========================================================================
    // WGSL Shader generation
    // ========================================================================

    fn get_bind_shader(dimension: usize) -> String {
        // Specialize once at pipeline creation from the CPU/Rayon source of truth.
        use std::fmt::Write;
        let mut terms: [String; 8] = Default::default();
        for (i, row) in amari_holographic::Cl3::PRODUCT_TABLE.iter().enumerate() {
            for (j, &(out, sign)) in row.iter().enumerate() {
                let op = if sign < 0 { '-' } else { '+' };
                write!(terms[out], " {op} a{i}*b{j}").unwrap();
            }
        }
        let product: String = terms
            .iter()
            .enumerate()
            .map(|(out, sum)| format!("    output[component_offset + {out}u] = 0.0{sum};\n"))
            .collect();
        format!(
            r#"
// Holographic binding shader (element-wise product for ProductClifford)
// For ProductClifford, binding is component-wise Cl3 geometric product

const DIMENSION: u32 = {dim}u;
const CL3_DIM: u32 = 8u;
const NUM_COMPONENTS: u32 = {dim}u / 8u;

@group(0) @binding(0)
var<storage, read> keys: array<f32>;

@group(0) @binding(1)
var<storage, read> values: array<f32>;

@group(0) @binding(2)
var<storage, read_write> output: array<f32>;

fn cl3_geometric_product(a0: f32, a1: f32, a2: f32, a3: f32, a4: f32, a5: f32, a6: f32, a7: f32,
                         b0: f32, b1: f32, b2: f32, b3: f32, b4: f32, b5: f32, b6: f32, b7: f32,
                         component_offset: u32) {{
    // Matches amari-holographic Cl3 coefficient order:
    // [s, e1, e2, e3, e12, e13, e23, e123].
{product}
}}

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {{
    let batch_idx = global_id.x;
    let offset = batch_idx * DIMENSION;

    // For each Cl3 component
    for (var comp = 0u; comp < NUM_COMPONENTS; comp = comp + 1u) {{
        let comp_offset = offset + comp * CL3_DIM;

        cl3_geometric_product(
            keys[comp_offset + 0u], keys[comp_offset + 1u], keys[comp_offset + 2u], keys[comp_offset + 3u],
            keys[comp_offset + 4u], keys[comp_offset + 5u], keys[comp_offset + 6u], keys[comp_offset + 7u],
            values[comp_offset + 0u], values[comp_offset + 1u], values[comp_offset + 2u], values[comp_offset + 3u],
            values[comp_offset + 4u], values[comp_offset + 5u], values[comp_offset + 6u], values[comp_offset + 7u],
            comp_offset
        );
    }}
}}
"#,
            dim = dimension
        )
    }

    fn get_similarity_shader(dimension: usize) -> String {
        format!(
            r#"
// Holographic similarity shader (cosine similarity)

const DIMENSION: u32 = {dim}u;

@group(0) @binding(0)
var<storage, read> a_batch: array<f32>;

@group(0) @binding(1)
var<storage, read> b_batch: array<f32>;

@group(0) @binding(2)
var<storage, read_write> output: array<f32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {{
    let batch_idx = global_id.x;
    if (batch_idx >= arrayLength(&output)) {{
        return;
    }}
    let offset = batch_idx * DIMENSION;

    var dot_product: f32 = 0.0;
    var norm_a_sq: f32 = 0.0;
    var norm_b_sq: f32 = 0.0;

    for (var i = 0u; i < DIMENSION; i = i + 1u) {{
        let a = a_batch[offset + i];
        let b = b_batch[offset + i];

        dot_product += a * b;
        norm_a_sq += a * a;
        norm_b_sq += b * b;
    }}

    let norm_a = sqrt(norm_a_sq);
    let norm_b = sqrt(norm_b_sq);

    var similarity: f32 = 0.0;
    if (norm_a > 1e-10 && norm_b > 1e-10) {{
        similarity = dot_product / (norm_a * norm_b);
        similarity = clamp(similarity, -1.0, 1.0);
    }}

    output[batch_idx] = similarity;
}}
"#,
            dim = dimension
        )
    }

    fn get_bundle_shader(dimension: usize) -> String {
        format!(
            r#"
// Holographic bundling shader (element-wise sum)

const DIMENSION: u32 = {dim}u;

@group(0) @binding(0)
var<storage, read> a_batch: array<f32>;

@group(0) @binding(1)
var<storage, read> b_batch: array<f32>;

@group(0) @binding(2)
var<storage, read_write> output: array<f32>;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {{
    let batch_idx = global_id.x;
    let offset = batch_idx * DIMENSION;

    for (var i = 0u; i < DIMENSION; i = i + 1u) {{
        output[offset + i] = a_batch[offset + i] + b_batch[offset + i];
    }}
}}
"#,
            dim = dimension
        )
    }
}

/// GPU-accelerated holographic memory
///
/// Wrapper around `HolographicMemory` that uses GPU for batch operations.
pub struct GpuHolographicMemory {
    memory: HolographicMemory<ProductCl3x32>,
    gpu: Option<GpuHolographic>,
}

impl GpuHolographicMemory {
    /// Create a new GPU-accelerated holographic memory
    pub async fn new() -> GpuHolographicResult<Self> {
        let memory = HolographicMemory::new(AlgebraConfig::default());
        let gpu = GpuHolographic::new_product_cl3x32().await.ok();

        Ok(Self { memory, gpu })
    }

    /// Store a key-value pair
    pub fn store(
        &mut self,
        key: &ProductCl3x32,
        value: &ProductCl3x32,
    ) -> GpuHolographicResult<()> {
        Ok(self.memory.store(key, value)?)
    }

    /// Store multiple key-value pairs.
    ///
    /// This wrapper currently delegates to `amari-holographic`'s validated CPU
    /// memory implementation. It validates equal batch lengths instead of
    /// silently dropping unpaired keys or values.
    pub async fn store_batch(
        &mut self,
        keys: &[ProductCl3x32],
        values: &[ProductCl3x32],
    ) -> GpuHolographicResult<()> {
        if keys.len() != values.len() {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: keys.len(),
                actual: values.len(),
            });
        }
        let pairs: Vec<_> = keys.iter().cloned().zip(values.iter().cloned()).collect();
        Ok(self.memory.store_batch(&pairs)?)
    }

    /// Retrieve a value by key
    pub fn retrieve(
        &self,
        key: &ProductCl3x32,
    ) -> GpuHolographicResult<amari_holographic::RetrievalResult<ProductCl3x32>> {
        Ok(self.memory.retrieve(key)?)
    }

    /// Get memory statistics
    pub fn capacity_info(&self) -> amari_holographic::CapacityInfo {
        self.memory.capacity_info()
    }

    /// Clear the memory
    pub fn clear(&mut self) {
        self.memory.clear();
    }

    /// Check if GPU is available
    pub fn has_gpu(&self) -> bool {
        self.gpu.is_some()
    }
}

// ============================================================================
// GPU-accelerated Optical Field Operations
// ============================================================================

use amari_holographic::optical::{
    BinaryHologram, GeometricLeeEncoder, LeeEncoderConfig, OpticalError, OpticalFieldAlgebra,
    OpticalRotorField,
};

/// GPU-accelerated optical rotor field operations.
///
/// Provides batch operations for optical fields using WebGPU compute shaders.
/// The optical field uses a SoA (Structure of Arrays) layout with separate
/// f32 arrays for scalar, bivector, and amplitude components.
///
/// # Supported Operations
///
/// - **Batch Bind**: Parallel rotor multiplication (phase addition)
/// - **Batch Similarity**: Parallel inner product computation
/// - **Batch Bundle**: Parallel weighted sum with normalization
/// - **Batch Lee Amplitude Encoding**: Parallel binary hologram generation
///
/// # Performance
///
/// GPU acceleration is beneficial for:
/// - Field dimensions ≥ 64×64 (4096 pixels)
/// - Batch operations with many fields
/// - Lee encoding of large holograms
///
/// # Example
///
/// ```ignore
/// use amari_gpu::GpuOpticalField;
/// use amari_holographic::optical::{LeeEncoderConfig, OpticalRotorField};
///
/// let gpu = GpuOpticalField::new((256, 256)).await?;
///
/// let field_a = OpticalRotorField::random((256, 256), 1)?;
/// let field_b = OpticalRotorField::random((256, 256), 2)?;
///
/// // GPU-accelerated binding
/// let bound = gpu.bind(&field_a, &field_b).await?;
///
/// // GPU-accelerated similarity
/// let sim = gpu.similarity(&field_a, &field_b).await?;
///
/// // GPU-accelerated Lee amplitude encoding
/// let config = LeeEncoderConfig::new((256, 256), 8. / 256.)?;
/// let hologram = gpu.encode_lee_amplitude(&field_a, &config).await?;
/// ```
pub struct GpuOpticalField {
    adapter_info: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
    bind_pipeline: wgpu::ComputePipeline,
    similarity_pipeline: wgpu::ComputePipeline,
    #[allow(dead_code)] // Bundle shader is placeholder - full implementation pending
    bundle_pipeline: wgpu::ComputePipeline,
    lee_encode_pipeline: wgpu::ComputePipeline,
    /// Checked field receiver for the shape; every CPU path and every
    /// shape admission routes through it.
    algebra: OpticalFieldAlgebra,
    dimensions: (usize, usize),
}

impl GpuOpticalField {
    /// Initialize GPU context for optical field operations.
    ///
    /// The receiver shape is admitted by [`OpticalFieldAlgebra`] before any
    /// device work, so a zero or overflowed area is refused with
    /// [`OpticalError::EmptyDimension`] / [`OpticalError::SizeOverflow`].
    ///
    /// # Arguments
    ///
    /// * `dimensions` - Field dimensions (width, height)
    pub async fn new(dimensions: (usize, usize)) -> GpuHolographicResult<Self> {
        let algebra = OpticalFieldAlgebra::new(dimensions)?;

        let instance = wgpu::Instance::default();

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| {
                GpuHolographicError::InitializationError("No GPU adapter found".to_string())
            })?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Amari Optical GPU Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await
            .map_err(|e| GpuHolographicError::InitializationError(e.to_string()))?;

        // Create compute pipelines
        let bind_pipeline = Self::create_bind_pipeline(&device)?;
        let similarity_pipeline = Self::create_similarity_pipeline(&device)?;
        let bundle_pipeline = Self::create_bundle_pipeline(&device)?;
        let lee_encode_pipeline = Self::create_lee_encode_pipeline(&device)?;

        Ok(Self {
            adapter_info: adapter.get_info(),
            device,
            queue,
            bind_pipeline,
            similarity_pipeline,
            bundle_pipeline,
            lee_encode_pipeline,
            algebra,
            dimensions,
        })
    }

    /// Information about the selected adapter (useful as parity evidence).
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Get the dimensions this GPU context operates on.
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Total number of pixels.
    pub fn field_size(&self) -> usize {
        self.algebra.field_size()
    }

    /// Heuristic to determine if GPU should be used.
    ///
    /// GPU is beneficial for fields larger than 64×64 (4096 pixels).
    pub fn should_use_gpu(field_size: usize) -> bool {
        field_size >= 4096
    }

    // ========================================================================
    // GPU Bind Operation
    // ========================================================================

    /// GPU-accelerated rotor multiplication (phase addition).
    ///
    /// The represented direction is the complex product of the two unit
    /// rotors and the envelope is the product of the two nonnegative
    /// envelopes, matching the checked CPU law:
    /// ```text
    /// s_out = s_a·s_b - b_a·b_b
    /// b_out = s_a·b_b + b_a·s_b
    /// A_out = A_a · A_b
    /// ```
    ///
    /// Below the GPU threshold the checked [`OpticalFieldAlgebra::bind`] path
    /// runs; above it the same arithmetic is dispatched to the bind shader and
    /// the returned direction/envelope are validated before they are admitted.
    ///
    /// # Errors
    ///
    /// Returns [`OpticalError::ShapeMismatch`] for fields outside the receiver
    /// shape and [`OpticalError::Unrepresentable`] when the envelope product
    /// overflows or rounds a nonzero product to zero.
    pub async fn bind(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> GpuHolographicResult<OpticalRotorField> {
        self.check_pair(a, b)?;

        // For small fields, use the checked CPU path.
        if !Self::should_use_gpu(self.field_size()) {
            return self.algebra.bind(a, b).map_err(Into::into);
        }

        self.bind_gpu(a, b).await
    }

    async fn bind_gpu(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> GpuHolographicResult<OpticalRotorField> {
        let n = a.len();

        // Create input buffers (interleaved: scalar, bivector, amplitude for each pixel)
        let a_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical A Scalar Buffer"),
                contents: bytemuck::cast_slice(a.scalars()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let a_biv_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical A Bivector Buffer"),
                contents: bytemuck::cast_slice(a.bivectors()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let a_amp_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical A Amplitude Buffer"),
                contents: bytemuck::cast_slice(a.amplitudes()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical B Scalar Buffer"),
                contents: bytemuck::cast_slice(b.scalars()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_biv_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical B Bivector Buffer"),
                contents: bytemuck::cast_slice(b.bivectors()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_amp_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Optical B Amplitude Buffer"),
                contents: bytemuck::cast_slice(b.amplitudes()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let component_size = (n * std::mem::size_of::<f32>()) as u64;
        let output_size = component_size * 3;

        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Optical Bind Output Buffer"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Optical Bind Staging"),
            size: output_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.bind_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Optical Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: a_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: a_biv_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: a_amp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: b_biv_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: b_amp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Optical Bind Encoder"),
            });

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Optical Bind Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.bind_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            let workgroups = n.div_ceil(256) as u32;
            pass.dispatch_workgroups(workgroups, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, output_size);

        self.queue.submit(Some(encoder.finish()));

        // Read back results as [scalar..., bivector..., amplitude...]
        let combined = self.read_buffer(&staging, n * 3).await?;

        // Admit the shader direction and the checked envelope product. A
        // non-finite direction or an unharboured envelope is refused instead
        // of being narrowed silently.
        let mut phase = Vec::with_capacity(n);
        let mut amplitude = Vec::with_capacity(n);
        for i in 0..n {
            let (s, biv) = (combined[i], combined[n + i]);
            if !s.is_finite() || !biv.is_finite() || (s == 0.0 && biv == 0.0) {
                return Err(OpticalError::Unrepresentable.into());
            }
            let product = f64::from(a.amplitudes()[i]) * f64::from(b.amplitudes()[i]);
            let rounded = product as f32;
            if !rounded.is_finite() || (product != 0.0 && rounded == 0.0) {
                return Err(OpticalError::Unrepresentable.into());
            }
            // Evaluate the direction in f64 so the stored f32 rotor keeps the
            // same phase the shader produced within its f32 rounding budget.
            phase.push(f64::from(biv).atan2(f64::from(s)) as f32);
            amplitude.push(rounded);
        }

        OpticalRotorField::new(phase, amplitude, self.dimensions).map_err(Into::into)
    }

    // ========================================================================
    // GPU Similarity Operation
    // ========================================================================

    /// GPU-accelerated similarity computation.
    ///
    /// Reports `Re Σ conj(z_a)·z_b / (sqrt(Σ A_a²) sqrt(Σ A_b²))`, reduced in
    /// f64. Identifying the two fields therefore yields exactly 1.
    ///
    /// Envelopes are rescaled on the host in f64 before dispatch so that very
    /// small (`1e-6`) or very large (`1e10`) but finite fields cannot underflow,
    /// overflow or lose the cosine to the shader's f32 range. Below the GPU
    /// threshold the checked [`OpticalFieldAlgebra::similarity`] f64 law runs.
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] for fields outside the receiver shape and
    /// [`OpticalError::ZeroNorm`] when either field has zero total energy.
    pub async fn similarity(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> GpuHolographicResult<f32> {
        self.check_pair(a, b)?;

        // Structural identity is exact, even for separately allocated clones.
        // Compare representations, not approximate coefficients or their cosine.
        let same_bits = |x: &[f32], y: &[f32]| {
            bytemuck::cast_slice::<f32, u32>(x) == bytemuck::cast_slice::<f32, u32>(y)
        };
        if same_bits(a.scalars(), b.scalars())
            && same_bits(a.bivectors(), b.bivectors())
            && same_bits(a.amplitudes(), b.amplitudes())
        {
            return if a.amplitudes().iter().any(|&amp| amp > 0.0) {
                Ok(1.0)
            } else {
                Err(OpticalError::ZeroNorm.into())
            };
        }

        // For small fields, use the checked f64 CPU law.
        if !Self::should_use_gpu(self.field_size()) {
            return self.algebra.similarity(a, b).map_err(Into::into);
        }

        self.similarity_gpu(a, b).await
    }

    /// Rescale a field's envelopes by an explicit positive host-side scale.
    ///
    /// The division is performed in f64 so a scale outside f32 range (for
    /// example the square root of `4096·(1e10)²`) cannot overflow the shader
    /// input. The returned values are exactly the shader's operand envelopes.
    fn rescaled_envelopes(field: &OpticalRotorField, scale: f64) -> Vec<f32> {
        field
            .amplitudes()
            .iter()
            .map(|&amp| (f64::from(amp) / scale) as f32)
            .collect()
    }

    async fn similarity_gpu(
        &self,
        a: &OpticalRotorField,
        b: &OpticalRotorField,
    ) -> GpuHolographicResult<f32> {
        let n = a.len();

        // Reduce the two norms on the host in f64 and rescale each field
        // separately before dispatch. This keeps the shader operands
        // dimensionless (≤ 1/sqrt(n)) for any finite f32 envelope.
        let mut norm_a = 0.0f64;
        let mut norm_b = 0.0f64;
        for i in 0..n {
            let aa = f64::from(a.amplitudes()[i]);
            let bb = f64::from(b.amplitudes()[i]);
            norm_a += aa * aa;
            norm_b += bb * bb;
        }
        if norm_a == 0.0 || norm_b == 0.0 {
            return Err(OpticalError::ZeroNorm.into());
        }
        if !norm_a.is_finite() || !norm_b.is_finite() {
            return Err(OpticalError::NonFinite.into());
        }
        let scale_a = norm_a.sqrt();
        let scale_b = norm_b.sqrt();
        let a_envelope = Self::rescaled_envelopes(a, scale_a);
        let b_envelope = Self::rescaled_envelopes(b, scale_b);

        // Create input buffers
        let a_s_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("A Scalar"),
                contents: bytemuck::cast_slice(a.scalars()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let a_b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("A Bivector"),
                contents: bytemuck::cast_slice(a.bivectors()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let a_amp_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("A Rescaled Envelope"),
                contents: bytemuck::cast_slice(&a_envelope),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_s_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("B Scalar"),
                contents: bytemuck::cast_slice(b.scalars()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("B Bivector"),
                contents: bytemuck::cast_slice(b.bivectors()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let b_amp_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("B Rescaled Envelope"),
                contents: bytemuck::cast_slice(&b_envelope),
                usage: wgpu::BufferUsages::STORAGE,
            });

        // Output buffer for partial sums (one per workgroup)
        let num_workgroups = n.div_ceil(256);
        let partial_size = (num_workgroups * 3 * std::mem::size_of::<f32>()) as u64;

        let partial_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Partial Sums"),
            size: partial_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Staging"),
            size: partial_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.similarity_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Similarity Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: a_s_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: a_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: a_amp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: b_s_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: b_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: b_amp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: partial_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Similarity Encoder"),
            });

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Similarity Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.similarity_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(num_workgroups as u32, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&partial_buffer, 0, &staging, 0, partial_size);
        self.queue.submit(Some(encoder.finish()));

        // Read partial results and reduce on CPU in f64.
        let partials = self.read_buffer(&staging, num_workgroups * 3).await?;

        let mut sum = 0.0f64;
        let mut reduced_norm_a = 0.0f64;
        let mut reduced_norm_b = 0.0f64;

        for i in 0..num_workgroups {
            sum += f64::from(partials[i * 3]);
            reduced_norm_a += f64::from(partials[i * 3 + 1]);
            reduced_norm_b += f64::from(partials[i * 3 + 2]);
        }

        if reduced_norm_a == 0.0 || reduced_norm_b == 0.0 {
            return Err(OpticalError::ZeroNorm.into());
        }
        let denom = reduced_norm_a.sqrt() * reduced_norm_b.sqrt();
        if denom == 0.0 || !denom.is_finite() || !sum.is_finite() {
            return Err(OpticalError::NonFinite.into());
        }
        // Rounding can only push a normalized inner product just outside
        // [-1, 1]; clamp so every successful result is a valid cosine.
        let result = (sum / denom).clamp(-1.0, 1.0) as f32;
        if !result.is_finite() {
            return Err(OpticalError::NonFinite.into());
        }
        Ok(result)
    }

    // ========================================================================
    // GPU Lee Hologram Encoding
    // ========================================================================

    /// GPU-accelerated Lee amplitude encoding.
    ///
    /// Encodes normalized complex field amplitude as a binary Lee hologram.
    /// Each pixel's envelope `A ∈ [0, 1]` maps to the pulse width
    /// `D = asin(A)/π`; a pixel transmits when
    /// `cos(2π f (x cos θ + y sin θ) + φ) > cos(π D)` with the field phase `φ`
    /// and carrier `(f, θ)` taken from the configuration. Widths 0 and 1 are
    /// explicitly dark and fully on.
    ///
    /// Field shape, amplitude finiteness and amplitude range are validated
    /// before any dispatch; invalid input is never clamped. Below the GPU
    /// threshold the checked CPU encoder produces the same bits.
    ///
    /// # Arguments
    ///
    /// * `field` - Input optical rotor field (envelope is the amplitude)
    /// * `config` - Lee encoder configuration
    ///
    /// # Errors
    ///
    /// [`OpticalError::ShapeMismatch`] for fields or configurations outside
    /// the receiver shape, [`OpticalError::NonFinite`] for a non-finite
    /// envelope and [`OpticalError::AmplitudeOutOfRange`] for an envelope
    /// outside `[0, 1]`.
    pub async fn encode_lee_amplitude(
        &self,
        field: &OpticalRotorField,
        config: &LeeEncoderConfig,
    ) -> GpuHolographicResult<BinaryHologram> {
        // Validate everything before dispatch; no per-frame clamp or rescale.
        if config.dimensions() != self.dimensions {
            return Err(OpticalError::ShapeMismatch.into());
        }
        self.check_field(field)?;
        if field.amplitudes().iter().any(|a| !a.is_finite()) {
            return Err(OpticalError::NonFinite.into());
        }
        if field.amplitudes().iter().any(|a| !(0.0..=1.0).contains(a)) {
            return Err(OpticalError::AmplitudeOutOfRange.into());
        }

        // For small fields, use the checked CPU encoder.
        if !Self::should_use_gpu(field.len()) {
            let encoder = GeometricLeeEncoder::new(config.clone())?;
            return encoder.encode_amplitude(field).map_err(Into::into);
        }

        self.encode_lee_amplitude_gpu(field, config).await
    }

    async fn encode_lee_amplitude_gpu(
        &self,
        field: &OpticalRotorField,
        config: &LeeEncoderConfig,
    ) -> GpuHolographicResult<BinaryHologram> {
        let n = field.len();
        let (w, h) = config.dimensions();

        // The carrier is a linear phase; build its rotor per pixel in f32.
        let cos_angle = config.carrier_angle().cos();
        let sin_angle = config.carrier_angle().sin();
        let mut carrier_s = Vec::with_capacity(n);
        let mut carrier_b = Vec::with_capacity(n);

        for y in 0..h {
            for x in 0..w {
                let t = x as f32 * cos_angle + y as f32 * sin_angle;
                let p = std::f32::consts::TAU * config.carrier_frequency() * t;
                carrier_s.push(p.cos());
                carrier_b.push(p.sin());
            }
        }

        // Pulse widths D = asin(A)/π, evaluated in f64 then rounded once.
        let duty: Vec<f32> = field
            .amplitudes()
            .iter()
            .map(|&a| (f64::from(a).asin() / std::f64::consts::PI) as f32)
            .collect();

        // Create buffers
        let field_s_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Field Scalar"),
                contents: bytemuck::cast_slice(field.scalars()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let field_b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Field Bivector"),
                contents: bytemuck::cast_slice(field.bivectors()),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let duty_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Field Pulse Width"),
                contents: bytemuck::cast_slice(&duty),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let carrier_s_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Carrier Scalar"),
                contents: bytemuck::cast_slice(&carrier_s),
                usage: wgpu::BufferUsages::STORAGE,
            });

        let carrier_b_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Carrier Bivector"),
                contents: bytemuck::cast_slice(&carrier_b),
                usage: wgpu::BufferUsages::STORAGE,
            });

        // Output: u32 packed bits
        let output_words = n.div_ceil(32);
        let output_size = (output_words * std::mem::size_of::<u32>()) as u64;

        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Lee Output"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Staging"),
            size: output_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create bind group
        let bind_group_layout = self.lee_encode_pipeline.get_bind_group_layout(0);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Lee Encode Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: field_s_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: field_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: duty_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: carrier_s_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: carrier_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        // Dispatch
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Lee Encode Encoder"),
            });

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Lee Encode Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.lee_encode_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(output_words.div_ceil(64) as u32, 1, 1);
        }

        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, output_size);
        self.queue.submit(Some(encoder.finish()));

        // Read result and convert to BinaryHologram
        let packed = self.read_buffer_u32(&staging, output_words).await?;

        // Convert to bools
        let mut pattern = Vec::with_capacity(n);
        for i in 0..n {
            let word = i / 32;
            let bit = i % 32;
            pattern.push((packed[word] >> bit) & 1 != 0);
        }

        Ok(BinaryHologram::from_bools(&pattern, config.dimensions())?)
    }

    // ========================================================================
    // GPU Batch Bind Operation
    // ========================================================================

    /// GPU-accelerated batch binding of multiple field pairs.
    ///
    /// Computes `results[i] = bind(a_batch[i], b_batch[i])` for all i.
    pub async fn batch_bind(
        &self,
        a_batch: &[OpticalRotorField],
        b_batch: &[OpticalRotorField],
    ) -> GpuHolographicResult<Vec<OpticalRotorField>> {
        if a_batch.len() != b_batch.len() {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: a_batch.len(),
                actual: b_batch.len(),
            });
        }

        for (a, b) in a_batch.iter().zip(b_batch.iter()) {
            self.check_pair(a, b)?;
        }

        let mut results = Vec::with_capacity(a_batch.len());
        for (a, b) in a_batch.iter().zip(b_batch.iter()) {
            results.push(self.bind(a, b).await?);
        }
        Ok(results)
    }

    /// GPU-accelerated batch similarity of multiple field pairs.
    ///
    /// Computes `results[i] = similarity(a_batch[i], b_batch[i])` for all i.
    pub async fn batch_similarity(
        &self,
        a_batch: &[OpticalRotorField],
        b_batch: &[OpticalRotorField],
    ) -> GpuHolographicResult<Vec<f32>> {
        if a_batch.len() != b_batch.len() {
            return Err(GpuHolographicError::DimensionMismatch {
                expected: a_batch.len(),
                actual: b_batch.len(),
            });
        }

        for (a, b) in a_batch.iter().zip(b_batch.iter()) {
            self.check_pair(a, b)?;
        }

        let mut results = Vec::with_capacity(a_batch.len());
        for (a, b) in a_batch.iter().zip(b_batch.iter()) {
            results.push(self.similarity(a, b).await?);
        }
        Ok(results)
    }

    // ========================================================================
    // Helper Methods
    // ========================================================================

    fn check_pair(&self, a: &OpticalRotorField, b: &OpticalRotorField) -> GpuHolographicResult<()> {
        self.check_field(a)?;
        self.check_field(b)
    }

    /// Require the receiver's exact shape and admit the stored components.
    ///
    /// Fields can only be built through checked constructors, so a
    /// non-representable entry here means the caller reached the GPU path with
    /// data outside the optical law and is refused rather than dispatched.
    fn check_field(&self, field: &OpticalRotorField) -> GpuHolographicResult<()> {
        if field.dimensions() != self.dimensions || field.len() != self.field_size() {
            return Err(OpticalError::ShapeMismatch.into());
        }

        let finite = field
            .scalars()
            .iter()
            .chain(field.bivectors().iter())
            .chain(field.amplitudes().iter())
            .all(|value| value.is_finite());
        if !finite {
            return Err(OpticalError::NonFinite.into());
        }

        Ok(())
    }

    async fn read_buffer(
        &self,
        buffer: &wgpu::Buffer,
        len: usize,
    ) -> GpuHolographicResult<Vec<f32>> {
        let slice = buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.device.poll(wgpu::Maintain::Wait);

        receiver
            .await
            .map_err(|_| GpuHolographicError::BufferError("Channel error".to_string()))?
            .map_err(|e| GpuHolographicError::BufferError(e.to_string()))?;

        let data = slice.get_mapped_range();
        let result: Vec<f32> = bytemuck::cast_slice(&data)[..len].to_vec();
        drop(data);
        buffer.unmap();

        Ok(result)
    }

    async fn read_buffer_u32(
        &self,
        buffer: &wgpu::Buffer,
        len: usize,
    ) -> GpuHolographicResult<Vec<u32>> {
        let slice = buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.device.poll(wgpu::Maintain::Wait);

        receiver
            .await
            .map_err(|_| GpuHolographicError::BufferError("Channel error".to_string()))?
            .map_err(|e| GpuHolographicError::BufferError(e.to_string()))?;

        let data = slice.get_mapped_range();
        let result: Vec<u32> = bytemuck::cast_slice(&data)[..len].to_vec();
        drop(data);
        buffer.unmap();

        Ok(result)
    }

    // ========================================================================
    // Pipeline Creation
    // ========================================================================

    fn create_bind_pipeline(device: &wgpu::Device) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Optical Bind Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(OPTICAL_BIND_SHADER)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Optical Bind Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    fn create_similarity_pipeline(
        device: &wgpu::Device,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Optical Similarity Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(OPTICAL_SIMILARITY_SHADER)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Optical Similarity Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    fn create_bundle_pipeline(
        device: &wgpu::Device,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Optical Bundle Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(OPTICAL_BUNDLE_SHADER)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Optical Bundle Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }

    fn create_lee_encode_pipeline(
        device: &wgpu::Device,
    ) -> GpuHolographicResult<wgpu::ComputePipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Lee Encode Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(LEE_ENCODE_SHADER)),
        });

        Ok(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Lee Encode Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            }),
        )
    }
}

// ============================================================================
// WGSL Compute Shaders for Optical Operations
// ============================================================================

/// Optical rotor bind shader.
///
/// Computes element-wise rotor product:
/// scalar_out = a_s * b_s - a_b * b_b
/// bivector_out = a_s * b_b + a_b * b_s
/// amplitude_out = a_amp * b_amp
const OPTICAL_BIND_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> a_scalar: array<f32>;
@group(0) @binding(1) var<storage, read> a_bivector: array<f32>;
@group(0) @binding(2) var<storage, read> a_amplitude: array<f32>;
@group(0) @binding(3) var<storage, read> b_scalar: array<f32>;
@group(0) @binding(4) var<storage, read> b_bivector: array<f32>;
@group(0) @binding(5) var<storage, read> b_amplitude: array<f32>;
@group(0) @binding(6) var<storage, read_write> output: array<f32>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    let n = arrayLength(&a_scalar);
    if (idx >= n) {
        return;
    }

    let a_s = a_scalar[idx];
    let a_b = a_bivector[idx];
    let b_s = b_scalar[idx];
    let b_b = b_bivector[idx];

    // Rotor product: (a_s + a_b*e12)(b_s + b_b*e12).
    // Packed output layout: [scalar..., bivector..., amplitude...].
    output[idx] = a_s * b_s - a_b * b_b;
    output[n + idx] = a_s * b_b + a_b * b_s;
    output[2u * n + idx] = a_amplitude[idx] * b_amplitude[idx];
}
"#;

/// Optical similarity shader with workgroup reduction.
///
/// Computes partial sums of: inner_product, norm_a_sq, norm_b_sq
const OPTICAL_SIMILARITY_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> a_scalar: array<f32>;
@group(0) @binding(1) var<storage, read> a_bivector: array<f32>;
@group(0) @binding(2) var<storage, read> a_amplitude: array<f32>;
@group(0) @binding(3) var<storage, read> b_scalar: array<f32>;
@group(0) @binding(4) var<storage, read> b_bivector: array<f32>;
@group(0) @binding(5) var<storage, read> b_amplitude: array<f32>;
@group(0) @binding(6) var<storage, read_write> partials: array<f32>;

var<workgroup> shared_sum: array<f32, 256>;
var<workgroup> shared_norm_a: array<f32, 256>;
var<workgroup> shared_norm_b: array<f32, 256>;

@compute @workgroup_size(256)
fn main(
    @builtin(global_invocation_id) global_id: vec3<u32>,
    @builtin(local_invocation_id) local_id: vec3<u32>,
    @builtin(workgroup_id) wg_id: vec3<u32>
) {
    let idx = global_id.x;
    let lid = local_id.x;
    let n = arrayLength(&a_scalar);

    // Load and compute local values
    var local_sum: f32 = 0.0;
    var local_norm_a: f32 = 0.0;
    var local_norm_b: f32 = 0.0;

    if (idx < n) {
        let a_s = a_scalar[idx];
        let a_b = a_bivector[idx];
        let b_s = b_scalar[idx];
        let b_b = b_bivector[idx];
        let a_amp = a_amplitude[idx];
        let b_amp = b_amplitude[idx];

        // Coefficients store near-unit rotors. The represented phase is their
        // direction, so envelope normalization alone is not enough.
        let u = normalize(vec2<f32>(a_s, a_b));
        let v = normalize(vec2<f32>(b_s, b_b));
        let inner = dot(u, v);
        local_sum = a_amp * b_amp * inner;
        local_norm_a = a_amp * a_amp;
        local_norm_b = b_amp * b_amp;
    }

    shared_sum[lid] = local_sum;
    shared_norm_a[lid] = local_norm_a;
    shared_norm_b[lid] = local_norm_b;
    workgroupBarrier();

    // Tree reduction
    for (var s = 128u; s > 0u; s = s >> 1u) {
        if (lid < s) {
            shared_sum[lid] += shared_sum[lid + s];
            shared_norm_a[lid] += shared_norm_a[lid + s];
            shared_norm_b[lid] += shared_norm_b[lid + s];
        }
        workgroupBarrier();
    }

    // Write partial result
    if (lid == 0u) {
        let wg = wg_id.x;
        partials[wg * 3u] = shared_sum[0];
        partials[wg * 3u + 1u] = shared_norm_a[0];
        partials[wg * 3u + 2u] = shared_norm_b[0];
    }
}
"#;

/// Optical bundle shader (placeholder - full implementation would handle variable-length input).
const OPTICAL_BUNDLE_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> input_scalar: array<f32>;
@group(0) @binding(1) var<storage, read> input_bivector: array<f32>;
@group(0) @binding(2) var<storage, read> input_amplitude: array<f32>;
@group(0) @binding(3) var<storage, read> weights: array<f32>;
@group(0) @binding(4) var<storage, read_write> out_scalar: array<f32>;
@group(0) @binding(5) var<storage, read_write> out_bivector: array<f32>;
@group(0) @binding(6) var<storage, read_write> out_amplitude: array<f32>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    // Placeholder - full implementation would handle multi-field bundle
    let idx = global_id.x;
    if (idx >= arrayLength(&input_scalar)) {
        return;
    }
    out_scalar[idx] = input_scalar[idx];
    out_bivector[idx] = input_bivector[idx];
    out_amplitude[idx] = input_amplitude[idx];
}
"#;

/// Lee hologram encoding shader.
///
/// Each thread handles 32 pixels and packs results into a u32. The transmitted
/// condition is the contract predicate for a pulse width `D`:
/// `cos(2π f·t + φ) > cos(π D)`, evaluated from the field rotor and the
/// carrier rotor, with `D = 0` dark and `D = 1` fully on.
const LEE_ENCODE_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> field_scalar: array<f32>;
@group(0) @binding(1) var<storage, read> field_bivector: array<f32>;
@group(0) @binding(2) var<storage, read> field_duty: array<f32>;
@group(0) @binding(3) var<storage, read> carrier_scalar: array<f32>;
@group(0) @binding(4) var<storage, read> carrier_bivector: array<f32>;
@group(0) @binding(5) var<storage, read_write> output: array<u32>;

const PI: f32 = 3.14159265359;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let word_idx = global_id.x;
    if (word_idx >= arrayLength(&output)) {
        return;
    }

    let n = arrayLength(&field_scalar);
    var packed: u32 = 0u;

    for (var bit = 0u; bit < 32u; bit = bit + 1u) {
        let pixel_idx = word_idx * 32u + bit;
        if (pixel_idx >= n) {
            break;
        }

        let f_s = field_scalar[pixel_idx];
        let f_b = field_bivector[pixel_idx];
        let c_s = carrier_scalar[pixel_idx];
        let c_b = carrier_bivector[pixel_idx];
        let duty = field_duty[pixel_idx];

        // Modulated scalar = c_s * f_s - c_b * f_b = cos(carrier + phase).
        let modulated = c_s * f_s - c_b * f_b;

        var on: bool = false;
        if (duty >= 1.0) {
            on = true;
        } else if (duty > 0.0) {
            on = modulated > cos(PI * duty);
        }

        if (on) {
            packed = packed | (1u << bit);
        }
    }

    output[word_idx] = packed;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_use_gpu() {
        assert!(!GpuHolographic::should_use_gpu(10));
        assert!(GpuHolographic::should_use_gpu(100));
        assert!(GpuHolographic::should_use_gpu(1000));
    }

    #[ignore] // Requires GPU initialization
    #[tokio::test]
    async fn test_batch_similarity_cpu() {
        // Test CPU fallback
        let dim = 256;

        // Create test data
        let a: Vec<f64> = (0..dim).map(|i| (i as f64) / dim as f64).collect();
        let b = a.clone();

        // Use CPU path directly (small batch)
        if let Ok(gpu) = GpuHolographic::new(dim).await {
            let result = gpu.batch_similarity_cpu(&a, &b).unwrap();
            assert_eq!(result.len(), 1);
            // Self-similarity should be close to 1.0
            assert!((result[0] - 1.0).abs() < 0.01);
        }
    }

    #[ignore] // Requires GPU initialization
    #[tokio::test]
    async fn test_batch_bundle_cpu() {
        // Test CPU fallback for bundling
        let dim = 256;

        // Use small values to avoid numerical issues
        let a: Vec<f64> = (0..dim).map(|i| (i as f64) / 1000.0).collect();
        let b: Vec<f64> = (0..dim).map(|i| (i as f64) / 500.0).collect();

        {
            let gpu = GpuHolographic::new(dim)
                .await
                .expect("explicit adapter-backed bundle test requires a device");
            let result = gpu.batch_bundle(&a, &b).await.unwrap();
            assert_eq!(result.len(), dim);
            // beta=1: one norm-weighted pair, not additive memory storage.
            let na = a.iter().fold(0.0_f64, |n, x| n.hypot(*x));
            let nb = b.iter().fold(0.0_f64, |n, x| n.hypot(*x));
            let odds = (na - nb).exp();
            for i in 0..dim {
                let expected = (odds * a[i] + b[i]) / (1. + odds);
                assert!((result[i] - expected).abs() <= 1e-12);
            }
            let mut invalid = b.clone();
            invalid[dim - 1] = f64::NAN;
            assert!(gpu.batch_bundle(&a, &invalid).await.is_err());
        }
    }

    // ========================================================================
    // GPU Optical Field Tests
    // ========================================================================

    #[test]
    fn test_optical_should_use_gpu() {
        // Field size < 4096 should use CPU
        assert!(!GpuOpticalField::should_use_gpu(100));
        assert!(!GpuOpticalField::should_use_gpu(4095));

        // Field size >= 4096 should use GPU
        assert!(GpuOpticalField::should_use_gpu(4096));
        assert!(GpuOpticalField::should_use_gpu(65536)); // 256x256
    }

    #[ignore] // Requires GPU initialization
    #[tokio::test]
    async fn test_optical_bind_cpu() {
        // Test CPU fallback for bind operation (small field)
        let dims = (16, 16); // 256 pixels - uses CPU fallback

        if let Ok(gpu) = GpuOpticalField::new(dims).await {
            // Create two fields with known phases
            let field_a = OpticalRotorField::uniform(0.0, 1.0, dims).unwrap();
            let field_b =
                OpticalRotorField::uniform(std::f32::consts::FRAC_PI_4, 1.0, dims).unwrap();

            let bound = gpu.bind(&field_a, &field_b).await.unwrap();

            // Binding adds phases: 0 + π/4 = π/4
            for y in 0..16 {
                for x in 0..16 {
                    let phase = bound.phase_at(x, y).unwrap();
                    assert!(
                        (phase - std::f32::consts::FRAC_PI_4).abs() < 1e-5,
                        "Phase mismatch at ({}, {}): {}",
                        x,
                        y,
                        phase
                    );
                }
            }
        }
    }

    #[ignore] // Requires GPU initialization
    #[tokio::test]
    async fn test_optical_similarity_cpu() {
        // Test CPU fallback for similarity
        let dims = (16, 16);

        if let Ok(gpu) = GpuOpticalField::new(dims).await {
            let field_a = OpticalRotorField::random(dims, 42).unwrap();
            let field_b = field_a.clone();

            // Self-similarity should be 1.0
            let sim = gpu.similarity(&field_a, &field_b).await.unwrap();
            assert!(
                (sim - 1.0).abs() < 1e-5,
                "Self-similarity should be 1.0, got {}",
                sim
            );

            // Different fields should have low similarity
            let field_c = OpticalRotorField::random(dims, 99).unwrap();
            let sim2 = gpu.similarity(&field_a, &field_c).await.unwrap();
            assert!(
                sim2.abs() < 0.3,
                "Random fields should have low similarity, got {}",
                sim2
            );
        }
    }

    #[ignore] // Requires GPU initialization
    #[tokio::test]
    async fn test_optical_lee_encode_cpu() {
        // Test CPU fallback for Lee encoding
        let dims = (32, 32);

        if let Ok(gpu) = GpuOpticalField::new(dims).await {
            let field = OpticalRotorField::uniform(0.0, 0.5, dims).unwrap();
            let config = LeeEncoderConfig::new(dims, 0.25).unwrap();

            let hologram = gpu.encode_lee_amplitude(&field, &config).await.unwrap();

            assert_eq!(hologram.dimensions(), dims);

            // Fill factor should be reasonable
            let fill = hologram.fill_factor();
            assert!(fill > 0.2 && fill < 0.8, "Unexpected fill factor: {}", fill);
        }
    }
}
