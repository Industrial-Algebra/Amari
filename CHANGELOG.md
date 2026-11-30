# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Holographic binding domains and numerical policy (breaking)

Rust retrieval keys now distinguish certified keys, general inversion and correlation. Norms and cosines return typed errors; signed Clifford metric pairing is a separate operation. Empty specializations and invalid permutations are rejected. FHRR rotations reindex bins, not time. Recompute cached attention bundles from the original ordered operands: whole-list weighting is not a binary fold, and hard ties follow the first input. Replace `logsumexp` with the checked `log_sum_exp` or `log_mean_exp`; only the latter has a finite arithmetic-mean limit at zero. See `amari-holographic/README.md` for migration examples. No release inclusion is implied.

### Holographic additive memory (breaking behavior)

Rebuild stored attention traces from the original ordered key/value pairs in a new namespace; no rescaling of the compressed trace recovers the additive contributions. Memory operations now report failures instead of fabricating zero or advancing the record count. Tracked membership is exact key evidence; nearest-key similarity is a separate optional readout, not confidence. The discovery recall probe moves to v2. Split resonator cleanup into nearest selection and weighted updates; accept reconstruction only against the observed coefficients. See the [H3 migration and verification notes](docs/plans/holo-h3-impl-notes.md).

### Holographic Clifford correction (breaking behavior)

`Cl3`/`ProductCliffordAlgebra` binding, including WASM and GPU, now uses the Euclidean product. For example, `e13 * e2` changes from `+e123` to `−e123`. Raw coefficient slots do not move. Rebuild derived bindings, indexes and memory traces from their original inputs in a new cache namespace; old compressed traces alone cannot be converted. WASM rejects singular or nonfinite keys. See the [crate migration notes](amari-holographic/README.md#0250-clifford-migration).

### Holographic optical fields and Lee encoding (breaking)

The Lee encoder separates normalized field amplitude from pulse duty: `encode_amplitude` derives duty `D=asin(A)/π` (narrow arc), while `encode_duty` takes explicit widths. If your legacy pixels were phase-only or width-keyed, choose which one you meant. Power is one signed order over incident power: `ideal_order_power_amplitude`/`ideal_order_power_duty` report the local ideal `sin²(πD)/π²` (or `A²/π²`), not the previous 4×-inflated figure—recompute values rather than relabeling measurements. `conjugate` and `checked_inverse` are separate; unbinding uses the checked reciprocal with typed `SingularEnvelope`/`InverseResidual`, not epsilon cutoffs. Stored rotors are reprojected unit directions. Shapes validate at construction **and** restore: both axes positive, checked area, exact receiver shape, zero padding bits—malformed wire data is rejected, not repaired. All optical constructors are fallible, and writable coefficient views are gone. Migrate by rebuilding masks and power from the original operands into `lee-amplitude-v1`/`lee-duty-v1` namespaces; quarantine any artifact whose operands you no longer hold. See [H4 migration notes](docs/plans/holo-h4-impl-notes.md) and [`amari-holographic/README.md`](amari-holographic/README.md).

### Holographic phase selectors, portable seeds, supported builds (breaking)

`PhaseSelector` replaces the removed `TropicalOpticalAlgebra` (and every `tropical_*`/`attractor_*` name): it offers pixelwise hard selection, a 0/0-free `soft_min_pair`, and a query-relative `nearest_codeword` returning `{index, mean_distance}`—the input-independent attractor loop is deleted. Seed derivation is a versioned byte protocol (`fnv1a64-le-utf8-ff-v1`); saved explicit seeds are authoritative and never rehashed, and implicit registration in explicit-only mode returns a typed `SeedProtocolRequired`. Export explicit seeds before upgrading a book. The `no_std` promise is retired: the crate requires std (JS-hosted wasm32 included) and supplies the JS entropy backend on its own target graph, with the feature×target matrix tested. In JS, `WasmPhaseSelector` replaces `WasmTropicalOpticalAlgebra`; seeds are BigInt and typed errors carry Rust variant names. See [H5 migration notes](docs/plans/holo-h5-impl-notes.md).

### Added

#### `amari-rewrite` analysis and completion (0.25.0 Cohort 6)

- Metered critical-pair enumeration with typed evidence (`analysis::critical_pairs`): trivial-overlap accounting and non-left-linear rule reporting
- Bounded joinability and local-confluence certification (`analysis::{joinable, local_confluence}`) with per-pair outcomes and certification blockers
- Lexicographic path-order termination proofs (`analysis::{Precedence, lpo_greater, prove_terminating}`): validated strict-total-order precedences, `ProvedTerminating` only when every rule strictly decreases, `NotDecreasing` with the failing rule index
- Bounded Knuth–Bendix completion behind the non-default `completion` feature (`completion::complete`): `Complete` is reported only after termination, left-linearity, and local-confluence postchecks (Newman); RHS-only simplification preserves orientation; limit exhaustion is always a typed `Partial`
- Completion-assisted inverse search (`completion::inverse`): a convergent completion proposes predecessor candidates, the original system alone certifies witnesses via per-candidate bounded derivability with exact variable identity, and truncated search is `Inconclusive`, never a negative claim; cross-system `verify_equivalence` issues certificates only on two-sided bounded derivability
- `Sha256Digest::canonical_terms` joint alpha-canonical fingerprints for multi-term structures
- `amari-discovery` probes `rewrite:analysis` and `rewrite:completion` with semantic capability wiring, plus an engine-level iterative request-JSON bounds guard shared by all probes and typed domain-failure outcomes carrying resource observations

#### `amari-rewrite` examples and inverse documentation (0.25.0 Task 54)

- Runnable examples for every safe inverse capability: macros, symbolic predecessors and existential holes, residual round trips, backward/bidirectional outcomes, automata and grammar extraction, exact/bounded/approximate preimages, completion, neural ranking, Z3 equivalence/refutation/residual/unknown, Z3 completion/synthesis evidence, and four-lane hybrid guidance. Each feature-gated example declares exact `[[example]] required-features`, and every file records its run command
- Doctests for stable contracts: relational (not functional) predecessor semantics, the existential-hole distinction, residual replay authority, exact/exhaustive/partial/approximate search authority, three-valued membership, and solver outcome distinction
- New [inverse guide](docs/guide/amari-rewrite-inverse.md) covering the closure matrix, replay certificates, completion/synthesis evidence, guidance boundaries, solver initialization, and resource/security limits; expanded crate README with the feature/example matrix, MSRV, build costs, and authority vocabulary
- Discovery guide and executable shell examples for `amari discover` search/detail/graph/recommendation plus bounded rewrite probes; solver remains metadata-only with no discovery probe or runtime-Z3 claim
- Scope note: Tasks 55 and 56 completed the publication audit and full feature-branch acceptance matrix. Registry publication remains blocked by the external dependencies recorded in the Task 55 audit; no release or publication is claimed

#### Amari 0.25.0 — Thue documentation and examples

- Named the 0.25.0 rewrite/inverse cycle **Thue** for Axel Thue's foundational rewriting work, and refreshed the root README and release-facing navigation around the completed feature branch
- Added a dedicated `/rewrite` examples-suite page with eight real Rust examples, exact Cargo commands, recorded outputs, and accessible step-through backward-search and residual-replay traces
- The suite explicitly presents recorded Rust execution; it does not emulate rewriting in TypeScript or claim live WebAssembly bindings
- Feature-branch audit and acceptance evidence is complete in [the Task 55 gate audit](docs/releases/v0.25.0-rewrite-feature-gates.md) and [Task 56 acceptance record](docs/releases/v0.25.0-rewrite-feature-acceptance.md). External registry blockers and aggregate release gates remain separate

### Fixed

#### `amari-core` exact-zero arithmetic (CORE-02)

- Fundamental `Multivector` operations no longer apply an implicit `1e-14` approximate-zero prune: the geometric product, inner/outer products, left/right contractions, Hodge coefficient transport, and `grade()` now skip only coefficients that are exactly zero
- Small-but-finite coefficients (e.g. `2^-50` scaled blades) are preserved through products, contractions, and duality; scale-dependent associativity loss from dropped intermediates is removed
- `grade()` reports the highest grade with an exactly-nonzero coefficient, matching its documented contract
- Public approximate queries (`is_zero()` and the `num_traits::Zero` impl) are unchanged; their contract remains a separate numerical-policy decision (CORE-D01/W02)
- Added `amari-core/tests/basis_word_oracle.rs` (independent basis-word product oracle, 4,589 blade pairs across 35 signatures through dimension 4) and `amari-core/tests/arithmetic_regressions.rs` (exact dyadic regressions for the corrected semantics)

> Result changes relative to 0.24.1 in operations that previously dropped
> sub-threshold coefficients are corrections, not compatibility breaks.

## [0.24.1] - 2026-08-04

### Added

#### `amari-discovery` probe wire-schema authority

- New `amari-discovery-macros` crate with a bounded `WireContract` derive for stable probe DTOs, including compile-time rejection of unsupported Serde shapes and trybuild coverage
- Wire schema model, exported JSON Schema documents, semantic/provenance/compatibility metadata, and deterministic canonical SHA-256 hashes
- Registry validation for input/output schema ownership, role/version matching, duplicate IDs, and declared-only non-executable probes
- Complete input/output wire contracts for all 13 executable discovery probes across numeric, structured, rational, holographic, and rewrite domains
- `amari probe schema <probe-id> --direction input|output` for full exported schema documents, compact schema hashes in `amari probe describe`, and matching schema identities from direct and process-isolated probe execution

### Documentation

- Expanded `amari-discovery/README.md` and `docs/guide/amari-discovery.md` with the structural-versus-semantic contract split, compatibility classes, drift governance, and schema resolution examples

> Release acceptance requires synchronized catalogs, registry-resolved packages,
> successful publication, post-publication installation, and the `v0.24.1` tag.
> The comprehensive rewrite/inverse expansion remains scoped to 0.25.0.

---

## [0.24.0] - 2026-07-24

### Added

#### New crate: `amari-discovery`

- Sole workspace owner of the installed `amari` command, replacing the root-package placeholder binary
- Generated Rust API index, authoritative WASM declaration surface, curated semantic capabilities, relationships, examples, and declarative probe descriptors
- Progressive `discover search`, `detail`, `graph`, and `example` catalog commands
- Deterministic, bounded, read-only Rust/Cargo and npm TypeScript project inspection with typed partial outcomes and privacy-preserving evidence
- Frozen holographic candidate recall, bounded capability-graph expansion, Pareto ranking, and normalized replayable plans
- Registered bounded probes across geometric algebra, tropical algebra, dual numbers, networks, optimization, holographic memory, CGT, exact rational surreal/surcomplex arithmetic, and rewriting
- Restricted process-isolated public probe execution with strict framed worker protocol, fixed launch authority, bounded concurrent output drains, deadlines, kill/reap handling, and validated provenance
- Shared human, versioned JSON, and NDJSON contracts; interactive and machine shell modes; curated protocol schemas; stable structured errors and exit codes
- Optional provider-neutral `ai` validation contract without a concrete provider, subprocess transport, network client, or execution authority

### Changed

- `BindingAlgebra` now provides canonical additive `superpose` and coefficient `scale` operations; FHRR overrides preserve its complete coefficient representation
- Discovery planning uses additive holographic superposition rather than attention/cleanup bundling

### Security

- Inspection does not execute Cargo, rustc, npm, Node.js, build scripts, lifecycle scripts, project code, arbitrary shell commands, providers, or network requests
- Traversal, parsing, planning, replay, probes, worker framing, output, and evidence are bounded and hardened against path escapes, untrusted artifact reflection, source/secret leakage, and authority smuggling

### Documentation

- Added `docs/guide/amari-discovery.md` and expanded `amari-discovery/README.md` with human, agent, contributor, protocol, privacy, AI, probe, and release workflows

> Release acceptance requires synchronized catalogs, registry-resolved packages,
> successful publication, post-publication installation, and the `v0.24.0` tag.
> The comprehensive rewrite/inverse expansion is intentionally scoped to 0.25.0.

---

## [0.23.0] - 2026-05-23

### Added

#### amari-surreal — exact rational scalar layer

- `RationalSurreal` type providing exact rational arithmetic (not limited to dyadics), bridging the gap between `ShortSurreal`'s dyadic layer and full surreal generality
- `RationalSurreal` supports exact construction from integer ratios (`from_ratio`), exact comparison, addition, subtraction, multiplication, and checked division
- `from_short` / `to_short_if_dyadic` conversion between `RationalSurreal` and `ShortSurreal` (partial: `to_short_if_dyadic` returns `None` for non-dyadic rational values)
- Sign, ordering, and arithmetic utilities including `is_zero`, `is_positive`, `is_negative`, `abs`, `checked_reciprocal`, and `checked_div`

#### amari-surreal — experimental epsilon rational functions

- New `experimental-epsilon` feature gate exposing `EpsilonExponent`, `EpsilonRational`, `EpsilonPolynomial`, and supporting types
- Polynomials and rational functions in a formal positive infinitesimal `ε` ordered by asymptotic behaviour as `ε → 0⁺`
- This is **not** a nilpotent-dual-number system: `ε²` is a smaller positive infinitesimal, not zero
- The exponent type (`EpsilonExponent`) is a newtype wrapper so that future Puiseux / Hahn series extensions can replace the exponent without changing the public API shape
- Future extension path: Puiseux series (rational exponents), Hahn series (well-ordered monomials), and generalized ordered-series fields are deferred — not implemented in v0.23

#### New crate: `amari-surcomplex`

- Exact rational complex arithmetic over `RationalSurreal` coefficients
- `RationalSurcomplex` type with exact addition, subtraction, multiplication, checked division, conjugation, and norm-square
- `1 / (1 + 1/2 i) = 4/5 - 2/5i` demonstrates why dyadic `ShortSurreal` coefficients are insufficient and rational scalars are needed for surcomplex closure
- Full `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, and `Display` support

#### WASM bindings (`amari-wasm`)

- `WasmRationalSurreal` with exact rational construction, conversion, arithmetic, and comparison
- `WasmRationalSurcomplex` with exact complex arithmetic, checked division, and component accessors
- `WasmExperimentalEpsilonRational` behind an `experimental-epsilon` feature gate for epsilon-polynomial and epsilon-rational-function construction and evaluation

#### Examples suite

- Surcomplex interactive page with arithmetic, division, and identity demonstrations
- WASM version-gated coverage for rational surreal, rational surcomplex, and experimental epsilon rational bindings

### Changed

- `amari-surreal` `ShortSurreal` remains the finite short/dyadic layer — it does **not** claim to represent arbitrary rationals or the full surreal universe
- `amari-surreal` README updated to document `RationalSurreal`, the `experimental-epsilon` feature, and explicit scope boundaries

### Documentation

- Root `README.md` updated with v0.23.0 highlights, installation examples, and surcomplex umbrella feature
- New `docs/roadmap/v0.23.0-rational-surreal-surcomplex-roadmap.md`
- New `docs/roadmap/v0.23.0-rational-surreal-surcomplex-checklist.md`
- `docs/roadmap/amari-surreal_design.md` updated to reflect `RationalSurreal` and epsilon module
- `docs/roadmap/amari-surcomplex_design.md` updated to reflect v0.23.0 implementation

---

## [0.22.0] - Unreleased

### Added

#### Arbitrary-signature WASM support

- `WasmGenericMultivector` and `WasmGenericRotor` — single WASM-bindgen types for all
  Clifford algebra signatures Cl(p, q, r) with runtime signature selection
- Match-table dispatch for all 84 (p, q, r) combinations with DIM ≤ 6 (compile-time
  optimized, generated by build script)
- Cayley-table fallback for DIM > 6 with thread-local caching using
  `amari-core::generic`
- 8 fast-path aliases: Cl(3,0,0), Cl(2,1,0), Cl(3,1,0), Cl(2,0,0), Cl(0,3,0),
  Cl(4,1,0), Cl(5,0,0), Cl(1,1,0)
- Single TypeScript `Multivector` class with `(p, q, r)` constructor and 8 factory
  methods
- Convenience exports: `GA`, `ST`, `MINK`, `PL`, `QUAT`, `CGA`, `P5D`, `S2D`
- Generic `BatchOperations` and `PerformanceOperations` accept `(p, q, r)` parameters

#### `amari-core`

- `blade_product(p, q, r, dim, i, j)` — computes result blade index and sign for
  the geometric product of two basis blades at runtime
- `generic_geometric_product(p, q, r, a, b)` — computes full geometric product from
  coefficient slices for any signature
- Both functions support positive (+1), negative (-1), and null (0) metric types

### Changed

- `amari-wasm`: replaced per-signature `WasmMultivector`/`WasmSpacetimeMultivector`
  concrete types with `WasmGenericMultivector` + 8 fast-path aliases
- `amari-wasm`: `BatchOperations` and `PerformanceOperations` now accept generic
  `(p, q, r)` parameters instead of being hardcoded to Cl(3,0,0)
- TypeScript: merged per-signature `Multivector`, `SpacetimeAlgebra` classes into a
  single `Multivector` class with `(p, q, r)` constructor
- `WasmMultivector` and `WasmRotor` remain as type aliases for backward compatibility

### Added

#### New crate: `amari-cgt`

- Arena-backed short combinatorial game engine with interned `GameId` nodes
- Core short-game operations: birthdays, negation, addition, subtraction, comparison, equivalence, and normal-play outcome classes
- Canonicalization via dominated-option elimination and reversible-option reduction
- Impartial-game support with `Nimber`, `grundy`, `nim_heap`, and impartiality detection
- Small exhaustive generation by exact or bounded birthday and reachable-node layers
- Canonical corpus metadata, histograms, outcome counts, and layer-analysis reporting
- Benchmarks for comparison, canonicalization, Grundy evaluation, and canonical-corpus generation

#### New crate: `amari-surreal`

- Exact dyadic arithmetic for short surreal numbers
- `NumericGame` validation bridge over `amari-cgt`
- `ShortSurreal` conversion from numeric short games with provenance and birthday metadata
- Simplest-number construction for finite cuts
- Exact short-surreal arithmetic over the supported dyadic layer
- Benchmarks for dyadic arithmetic and short-surreal operations

#### `amari-enumerative`

- New opt-in `cgt-bridge` feature for adapting `amari-cgt` layer-analysis reports into enumerative growth summaries and cumulative sequences

### Documentation

- Roadmap and checklist updates for the `0.22.0` CGT/surreal release track
- New `amari-surcomplex` design draft documenting a later separate crate depending on mature `amari-surreal`
- Root README updates covering planned `cgt` / `surreal` umbrella features
- Crate examples for `amari-cgt` and `amari-surreal` covering small games, nimbers, dyadic arithmetic, game conversion, and simplest-number construction

## [Unreleased]

### amari-gpu

#### Added

- Restored a narrow `tropical` feature public surface via crate-root re-exports:
  - `TropicalGpuOps`
  - `TropicalExecutionPath`
  - `TropicalGpuError`
  - `TropicalGpuResult`
- Added a real shader-backed dense tropical matrix multiplication kernel with CPU baseline tests.
- Added a shader-backed winner-takes-all tropical attention score kernel.
- Added adaptive CPU/GPU dispatch for tropical matrix multiplication using a conservative crossover heuristic.
- Added a manual tropical matrix multiply CPU-vs-GPU benchmark harness.
- Added a public integration test covering the crate-root tropical API path.
- Added a public integration test covering the reduced crate-root fusion API path.
- Added public calculus API tests covering large-batch CPU-semantic fallback behavior.
- Added public measure API tests covering crate-root imports, built-in integration, Monte Carlo function IDs, Gaussian density, tropical reductions, and multidimensional volume behavior.
- Added public functional API tests covering crate-root imports, GPU matrix application, matrix multiply fallback, Hilbert batches, spectral CPU baseline, and adaptive dispatch.
- Added public topology API tests covering crate-root imports, adaptive distance/Morse paths, direct GPU distance/Morse when available, Rips filtration fallback, Betti fallback, and invalid input handling.
- Added public dual API tests covering crate-root imports, POD conversion, GPU unary forward-AD, empty inputs, and unsupported binary operation errors.
- Added public automata API tests covering crate-root imports, GPU rule application, GPU energy calculation, batch evolution, CPU neighborhood fallback, and invalid input handling.
- Added public network API tests covering crate-root imports, adaptive CPU geometric-distance fallback, direct GPU distance/centrality/clustering paths when available, and unsupported-embedding validation.
- Added public relativistic API tests covering crate-root imports, spacetime coordinate conversion, GPU Minkowski products, propagation input validation, zero-step identity behavior, and one-step simplified geodesic propagation.
- Added public holographic API tests covering crate-root imports, ProductCl3x32 dimension validation, GPU Cl3 binding parity, similarity, CPU-backed bundling, optical field binding/similarity/Lee encoding, and optical dimension validation.
- Added public default/core GA + information-geometry API tests covering `AdaptiveCompute`, direct `GpuCliffordAlgebra` GPU paths, signature-specific shader basis counts, `GpuInfoGeometry` CPU baselines, Fisher matrices, KL-style Bregman divergence validation, and device-info accessors.
- Added public infrastructure/adaptive/performance/timeline API tests covering adaptive verification CPU fallback, platform capability traits, workgroup optimizer calibration, adaptive dispatch policy learning, timeline analysis, and unified dispatcher CPU fallback.
- Added GB10 hardware validation report at `docs/roadmap/AMARI_GPU_GB10_HARDWARE_VALIDATION.md` covering focused public API tests plus serial `--all-features` validation on DGX Spark / NVIDIA GB10.
- Added RTX 5080 hardware validation report at `docs/roadmap/AMARI_GPU_RTX5080_HARDWARE_VALIDATION.md`; validation passed with `WGPU_BACKEND=vulkan` after making verification overhead diagnostic-only.
- Added benchmark/crossover report at `docs/roadmap/AMARI_GPU_BENCHMARK_CROSSOVER_REPORT.md` with GB10 and RTX 5080 snapshots for core GA, tropical, holographic, GF(2), probabilistic, topology, automata, measure, functional, and network public paths.
- Added ignored manual benchmark harness `amari-gpu/tests/core_ga_benchmark_crossover.rs` for CPU-vs-GPU Cl(3,0,0) batch geometric-product crossover work.
- Added ignored manual benchmark harnesses for tropical attention, holographic/optical, GF(2), probabilistic, topology, automata, measure, functional, and network public GPU paths.
- Clarified `amari-gpu` 0.20.0 positioning as correctness-first, hardware-validated GPU support with conservative adaptive dispatch rather than blanket GPU acceleration for every restored path.
- Added representative public enumerative API tests covering crate-root imports, WDVV counts, intersection numbers, localization Euler classes, matroid ranks, CSM Euler characteristics, operad multiplicities, and stability phases/checks.
- Added method-by-method enumerative GPU classification table at `docs/roadmap/AMARI_GPU_ENUMERATIVE_CLASSIFICATION.md`.
- Added representative public GF(2) GPU API tests covering crate-root imports, Clifford products, matrix-vector multiplication, Hamming distance, empty batches, and invalid fixed-layout inputs.
- Added GF(2) CPU parity/property tests against `amari-core::gf2` for Clifford products, degenerate-generator behavior, associativity, distributivity, matrix-vector multiplication, Hamming distance masking, and matvec linearity.
- Added public probabilistic API tests covering crate-root imports, parameter validation, CPU fallback statistics, GPU mean/variance parity, and deterministic zero-variance GPU Gaussian sampling.

#### Changed

- Kept the full `amari_gpu::tropical` module internal while exposing only the narrow v1 API surface.
- Isolated older trait-based tropical GPU scaffolding into an internal redesign-pending block.
- Documented `GpuCalculus` as GPU-ready CPU-semantic fallback while WGSL calculus kernels are pending.
- Fixed `GpuCalculus::batch_eval_vector_field` large-batch behavior to preserve CPU semantics instead of returning placeholder zero vectors.
- Documented `measure` feature behavior as mixed GPU-backed plus CPU fallback.
- Fixed `GpuMonteCarloIntegrator::integrate` to pass `function_id` through to the WGSL Monte Carlo kernel.
- Documented `GpuIntegrator::integrate_values`, `GpuTropicalMeasure::{supremum, infimum}`, and `GpuMultidimIntegrator::monte_carlo_nd` fallback/scaffolding semantics.
- Added validation for zero-sample integration and non-positive Gaussian sigma inputs.
- Documented `functional` feature behavior as mixed GPU-backed plus CPU fallback.
- Fixed `GpuMatrixOperator::to_matrix_operator` readback by creating matrix buffers with `COPY_SRC` usage.
- Changed `GpuMatrixOperator::multiply` to a documented CPU readback fallback for correctness across independently-created GPU operators.
- Changed `GpuSpectralDecomposition::compute` to use the validated `amari-functional` CPU spectral baseline after GPU matrix readback.
- Documented `GpuSpectralDecomposition::apply_function_batch` as CPU-backed until GPU spectral projection kernels are validated.
- Documented `topology` feature behavior as mixed GPU-backed distance/Morse kernels plus CPU Rips/Betti fallback.
- Fixed `GpuTopology::new` robustness by replacing invalid unused boundary-shader scaffolding with a validation-safe no-op shader until persistent-homology kernels are restored.
- Added distance-matrix shape validation for topology Rips filtration builders and adaptive critical-grid validation.
- Changed `dual` to a narrow crate-root public v1 surface while keeping broader gradient/training scaffolding private.
- Documented `DualGpuOps::batch_forward_ad` as GPU-backed for unary element-wise operation chains.
- Added empty-input handling and explicit `InvalidOperation` errors for unsupported `DualOperation::{Add, Multiply}` binary semantics.
- Documented `automata` feature behavior as mixed GPU-backed rule/energy kernels plus CPU Moore-neighborhood fallback.
- Replaced invalid/unused automata CA-evolution and neighborhood shader paths with validation-safe scaffolding until richer kernels are restored.
- Added automata input validation for missing rules, invalid evolution step counts, and invalid grid dimensions.
- Added crate-root re-exports for high-use `enumerative` GPU types while preserving the broad `amari_gpu::enumerative` module for compatibility.
- Fixed representative enumerative WGSL validation blockers: recursive `gcd`, dynamic indexing of fixed-size arrays, reserved `partition` field names, and mismatched intersection shader layout.
- Stabilized enumerative/adaptive test execution by serializing enumerative unit-test GPU contexts and adding an `AMARI_GPU_FORCE_CPU` fallback for adaptive verifier tests on headless EGL stacks.
- Documented and validated GF(2) GPU fixed-layout bounds: Clifford `num_generators <= 7`, matvec `nrows <= 16`/`ncols <= 32`, and Hamming `dim <= 128`.
- Fixed GF(2) Hamming distance to mask unused bits in the final word according to `dim`.
- Re-exported `GF2GpuContext` at the `amari_gpu` crate root.
- Documented `probabilistic` as GPU-backed sampling/statistics kernels with CPU fallback for small batches after GPU context creation.
- Documented `network` as a narrow GPU-distance path for vector-only `Cl(P,0,0)` embeddings with `P <= 3`, with CPU fallback for adaptive unsupported/small cases.
- Documented `relativistic` as GPU-backed Minkowski norm-squared and simplified geodesic propagation over `(ct, x, y, z)` coordinates.
- Documented `holographic` as a validated ProductCl3x32 v1 surface with GPU-backed binding/similarity plus CPU correctness paths for unbinding, bundling, and memory storage.
- Documented default/core GA and information-geometry crate-root APIs as GPU-backed batch geometric products plus GPU-ready CPU-baseline information-geometry operations.
- Documented broader infrastructure/adaptive/performance/timeline public APIs as orchestration/profiling infrastructure rather than domain math kernels.
- Added probabilistic validation for zero dimensions, invalid distribution dimensions, non-finite values, negative standard deviations, empty sample batches, and one-sample variance.
- Fixed the probabilistic Gaussian sampling shader to guard trailing workgroup lanes before storage-buffer access.
- Fixed network GPU distance dispatch to use 8×8 workgroup tiling correctly.
- Fixed adaptive network pairwise distance fallback to return geometric distances instead of graph shortest-path edge distances.
- Added network validation for unsupported signatures, non-vector multivector coefficients, non-finite positions, and zero clustering iterations.
- Replaced placeholder network clustering cohesion with a distance-derived cohesion score.
- Fixed `GpuSpacetimeVector` CPU conversion to preserve `[ct, x, y, z]` coordinates instead of mixing seconds and length units.
- Fixed `GpuRelativisticParticle` layout to match the WGSL storage-buffer particle stride.
- Fixed `GpuHolographic` input validation so flat coefficient arrays must be finite and exact multiples of the validated dimension.
- Fixed the holographic Cl3 binding WGSL kernel to use the same ProductCl3x32 basis/sign convention as `amari-holographic` instead of the earlier simplified XOR/sign placeholder.
- Fixed holographic similarity WGSL trailing-lane bounds handling.
- Fixed optical field pipeline creation on portable WebGPU limits by packing bind outputs into one storage buffer instead of requiring nine storage-buffer bindings.
- Fixed `GpuCliffordAlgebra` shader generation to use the signature-specific basis count instead of a hard-coded 8-basis Cl(3,0,0) shader.
- Added core GA flat-batch validation for equal lengths, complete multivector records, finite coefficients, and empty batches.
- Changed `GpuInfoGeometry::memory_usage()` to return `0` honestly because portable `wgpu` does not expose allocator usage, replacing the previous fabricated 1 MiB placeholder.
- Changed `GpuInfoGeometry::fisher_information_matrix()` from placeholder identity output to a validated probability-simplex-style diagonal Fisher baseline.
- Added information-geometry validation for batch length mismatches, malformed typed-array inputs, non-finite/negative values, and invalid KL-style divergence pairs.
- Added adaptive verifier batch length validation so mismatched verified batches fail explicitly instead of silently truncating via `zip`.
- Hardened workgroup calibration and adaptive dispatch learning against non-finite benchmark values.
- Hardened timeline GPU timestamp duration handling so inverted timestamps return `None` instead of underflowing.
- Hardened zero-window timeline utilization analysis to return an empty finite result.
- Added optical field validation for nonzero context dimensions, matching field/config dimensions, and finite field components.
- Added relativistic input validation for empty batches, non-finite spacetime vectors, invalid trajectory parameters, and invalid particle fields.
- Resolved the Cargo warning in `amari-relativistic` by switching its `amari-core` dependency to a direct dependency where `default-features = false` is honored.
- Documented `enumerative` as a broad high-use GPU-backed surface with representative tests and remaining deeper mathematical parity work.
## [0.21.0] - 2026-04-21

> Release-prepared on this branch. Actual publication is intentionally queued until the `0.20.1` fast-follow release lands after `0.20.0`.

### Changed

- Reframed `amari-tropical` as an optimization-oriented semiring crate rather than only a float max-plus utility layer.
- Reframed `amari-dual` as an optimization-oriented forward-mode AD crate with clearer branch semantics and small-loop ergonomics.
- Synchronized workspace and package versions for the `0.21.0` release plan.

### Added

- `amari-tropical::semiring::{Semiring, fold_oplus, fold_otimes}` for lightweight context-free semiring workflows.
- `amari-tropical::ordinal::{OrdinalArena, OrdinalId, CnfTerm, OrdinalWeight, OrdinalKind, OrdinalInspection, OrdinalWeightInspection}` for arena-backed ordinals below `ε₀`.
- Ordinal-weight helpers such as `OrdinalArena::{best_weight, compose_weights, inspect, inspect_weight}` plus curated ordinal examples and ordinal benchmarks.
- `amari-dual::{BranchPolicy, StaticMultiDual, StandardStaticMultiDual, ExtendedStaticMultiDual}` for explicit branch handling and fixed-size gradient loops.
- `MultiDualNumber::variables(...)` plus optimization-oriented examples and benchmark coverage for heap-backed and fixed-size AD workflows.
- `amari-wasm` bindings for the new `0.21.0` tropical/dual surface, including ordinal arena/weight helpers, semiring folds, branch-policy max/min, multi-dual seeding, and fixed-size `StaticMultiDual` wrappers for small dimensions.
- Stronger optimization-facing tests in `amari-tropical/tests/optimization.rs` and `amari-dual/tests/optimization.rs`.

### Documentation

- Updated root and crate READMEs to document the `0.21.0` scope accurately.
- Documented that the ordinal substrate is intentionally restricted to ordinals below `ε₀`.
- Documented that `amari-dual` remains a forward-mode AD crate and does not claim reverse-mode graph support.
- Clarified that `viterbi` and `polytope` remain float-specific within `amari-tropical` for this release cycle.

## [0.17.0] - 2026-01-11

### **New Crate: amari-dynamics - Dynamical Systems Analysis**

This release adds comprehensive tools for analyzing dynamical systems on geometric algebra spaces, including ODE solvers, stability analysis, bifurcation theory, chaos detection, and Lyapunov exponents.

#### **Added**

##### amari-dynamics Core Modules

- **ODE Solvers** (`solver/`)
  - `RungeKutta4`: Classic 4th order Runge-Kutta with fixed step size
  - `RKF45`: Runge-Kutta-Fehlberg with adaptive step control
  - `DormandPrince`: High-accuracy adaptive solver (RK45 variant)
  - `BackwardEuler`: Implicit solver for stiff systems
  - `Trajectory`: Time series with metadata and interpolation

- **Flow Traits** (`flow/`)
  - `DynamicalSystem<P, Q, R>`: Vector field on Cl(P,Q,R)
  - `DiscreteMap<P, Q, R>`: Iterated maps
  - Autonomous and non-autonomous system support

- **Stability Analysis** (`stability/`)
  - `find_fixed_point`: Newton's method with damping and line search
  - `compute_jacobian`: Numerical Jacobian with configurable differentiation
  - `StabilityType`: Nodes, spirals, saddles, centers classification
  - Eigenvalue-based stability determination

- **Bifurcation Theory** (`bifurcation/`)
  - `BifurcationType`: Saddle-node, transcritical, pitchfork, Hopf
  - Parameter continuation algorithms
  - Bifurcation diagram generation

- **Lyapunov Analysis** (`lyapunov/`)
  - QR-based Lyapunov spectrum computation
  - Largest Lyapunov exponent detection
  - Kaplan-Yorke dimension
  - FTLE (Finite-Time Lyapunov Exponent) fields

- **Attractors** (`attractor/`)
  - `AttractorType`: Fixed point, limit cycle, torus, strange
  - Basin of attraction computation
  - Poincare section analysis

- **Ergodic Theory** (`ergodic/`)
  - Birkhoff average computation
  - Invariant measure estimation

- **Phase Space** (`phase/`)
  - Phase portrait generation
  - Nullcline computation for 2D systems
  - Flow field visualization

##### Built-in Systems (`systems/`)

- **LorenzSystem**: Classic chaotic attractor (sigma, rho, beta)
- **VanDerPolOscillator**: Self-sustained relaxation oscillations
- **DuffingOscillator**: Double-well potential, bistability
- **RosslerSystem**: Simpler chaotic attractor
- **SimplePendulum**: Oscillations and rotations
- **DoublePendulum**: Coupled pendulum dynamics
- **HenonMap**: Discrete chaotic map

##### Stochastic Dynamics (`stochastic/`, requires `stochastic` feature)

- **Langevin Dynamics**: Thermal noise-driven evolution
- **Fokker-Planck Solver**: 1D and 2D probability density evolution
- **Noise-Induced Transitions**: Barrier crossing and transition rates

##### GPU Acceleration (`gpu/`, requires `gpu` feature)

- Batch trajectory computation via WebGPU/wgpu
- Flow field parallel evaluation
- Bifurcation diagram computation
- WGSL compute shaders for Lorenz, Van der Pol, Duffing, Rossler

##### WASM Bindings (`wasm/`, requires `wasm` feature)

- `WasmLorenz`, `WasmVanDerPol`, `WasmDuffing`, `WasmRossler`, `WasmPendulum`
- `WasmTrajectory` with TypedArray interop
- `compute_flow_field` for browser visualization

##### Examples

- `lorenz_attractor`: Chaos and butterfly effect demonstration
- `phase_portrait`: Van der Pol, Duffing, pendulum phase portraits
- `bifurcation_diagram`: Logistic map period-doubling
- `stability_analysis`: Fixed point stability classification

##### Examples Suite

- **Dynamics.tsx**: Interactive web page with:
  - Lorenz and Rossler strange attractors
  - Van der Pol limit cycle visualization
  - Duffing oscillator bistability
  - Lyapunov exponent calculation
  - Stability classification examples
  - Period-doubling bifurcation

- **19 Interactive Visualizations** (expanded from 7):
  - Core dynamics: Lorenz, Van der Pol, Duffing, Rossler attractors
  - Bifurcation diagram explorer with period-doubling route to chaos
  - Nullcline and phase portrait analysis
  - Poincaré section visualization for cross-sectional analysis
  - Lyapunov exponent heatmaps across parameter space
  - Ergodic measure evolution (histogram convergence to invariant density)
  - Grade decomposition for Clifford algebra visualization
  - Möbius transformations for conformal geometry
  - Tropical shortest path (Bellman-Ford algorithm)
  - Eigenvalue trajectory tracking as parameters vary
  - Geodesic distance heatmaps under different metrics
  - Holographic memory content-addressable retrieval

##### Documentation Updates

- **README.md files updated** for v0.17.0:
  - Root README with dynamics crate, examples, and GPU status
  - amari-gpu README with dynamics GPU operations and shaders
  - amari-wasm README with dynamics TypeScript bindings
  - amari-dynamics README with comprehensive API documentation

---

## [0.16.0] - 2025-12-31

### **New Crate: amari-topology - Algebraic Topology for Geometric Structures**

This release adds comprehensive topological tools including simplicial complexes, homology computation, persistent homology, Morse theory, and fiber bundles.

#### **Added**

##### amari-topology Core Modules

- **Simplicial Complexes** (`simplex.rs`, `complex.rs`)
  - Abstract simplicial complexes with automatic closure property
  - Simplex operations: faces, boundary faces, orientation tracking
  - Complex operations: add/remove simplices, k-skeleton extraction
  - Connectivity analysis via union-find
  - f-vector and Euler characteristic computation

- **Chain Complexes** (`chain.rs`)
  - Chain groups C_k with integer coefficients
  - Sparse boundary map representation
  - Chain arithmetic: addition, subtraction, scalar multiplication
  - Gaussian elimination for rank computation

- **Homology** (`homology.rs`)
  - Betti number computation: β_k = dim(H_k)
  - Homology group generators (placeholder for Smith normal form)
  - Verification of ∂∂ = 0 property
  - Euler-Poincaré formula validation

- **Persistent Homology** (`persistence.rs`)
  - Filtration: nested sequence of simplicial complexes
  - Persistence diagrams: birth-death pairs
  - Barcode intervals with lifetime computation
  - Rips filtration construction from point clouds
  - Essential vs finite features

- **Morse Theory** (`morse.rs`)
  - Critical point classification: minimum, saddle, maximum, degenerate
  - Morse complex with incidence structure
  - Morse inequality verification
  - Grid-based critical point detection for 2D functions
  - Hessian-based classification (Gershgorin approximation)

- **Manifold Boundaries** (`boundary.rs`)
  - Boundary component detection
  - Oriented boundary representation
  - Manifold validation (1 or 2 faces per codim-1 simplex)
  - Orientability checking via consistent orientation propagation

- **Fiber Bundles** (`bundle.rs`)
  - Generic fiber bundles with local trivializations
  - Vector bundles: tangent, cotangent, line bundles
  - Principal bundles with structure groups
  - Sections and flat connections
  - First Chern number for line bundles

##### Umbrella Crate Integration

- Added `topology` feature flag to umbrella crate
- Re-export `amari-topology` as `amari::topology`
- Added `TopologyError` to `AmariError` enum

##### Documentation

- Comprehensive README with mathematical background
- Quick start examples for all major features
- Integration notes with other Amari crates

#### **Fixed**

- Fixed infinite loop in `Simplex::faces()` combination generation
- Fixed Morse inequality test: corrected critical point index for 2-sphere

---

## [0.15.1] - 2025-12-30

### **Optical Field Operations for Holographic Memory**

This release adds GA-native optical field operations for Lee hologram encoding, enabling hardware implementation on DMD (Digital Micromirror Device) displays.

#### **Added**

##### amari-holographic Optical Module

- **Optical Field Operations** (`optical/`)
  - `OpticalFieldElement`: Complex field with GA encoding (e₁ = real, e₂ = imaginary)
  - `LeeHologramEncoder`: Lee hologram encoding for DMD binarization
  - `OpticalCodebook`: Symbol encoding for VSA optical operations
  - `RotorField2D`: 2D rotor fields for beam steering
  - `TropicalOptical`: Tropical algebra optical operations

##### GPU Acceleration

- **amari-gpu/holographic.rs**: GPU-accelerated optical field operations
  - Parallel bind operations for optical codebooks
  - Batch similarity computation
  - Lee hologram encoding on GPU
  - Memory-efficient field operations

##### WASM Bindings

- **amari-wasm/optical.rs**: JavaScript/TypeScript bindings for optical operations
  - `WasmOpticalFieldElement`: Create and manipulate optical fields
  - `WasmLeeEncoder`: Encode holograms for browser-based DMD control
  - `WasmOpticalCodebook`: Symbol binding and retrieval

##### Examples Suite

- Added optical field operations to Holographic page
- Lee hologram visualization with phase encoding
- Interactive codebook demonstration

---

## [0.15.0] - 2025-12-29

### **New Crate: amari-functional - Functional Analysis on Multivector Spaces**

This release adds comprehensive functional analysis capabilities including Hilbert spaces, linear operators, spectral theory, and Sobolev spaces for Clifford algebras.

#### **Added**

##### amari-functional Core Modules

- **Space Hierarchy** (`space/`)
  - `VectorSpace`: Basic algebraic structure with addition and scalar multiplication
  - `NormedSpace`: Vector space with norm function
  - `BanachSpace`: Complete normed space
  - `InnerProductSpace`: Vector space with inner product
  - `HilbertSpace`: Complete inner product space
  - `MultivectorHilbertSpace<P, Q, R>`: Cl(P,Q,R) as finite-dimensional Hilbert space
  - L² function spaces for square-integrable multivector fields

- **Linear Operators** (`operator/`)
  - `LinearOperator`: Trait for linear maps between Hilbert spaces
  - `BoundedOperator`: Operators with finite operator norm
  - `MatrixOperator`: Explicit matrix representation with composition
  - `CompactOperator`: Finite-rank and limit of finite-rank operators
  - Self-adjoint, positive, and projection operators
  - Phantom types for compile-time property verification

- **Spectral Theory** (`spectral/`)
  - Eigenvalue computation: power method, inverse iteration
  - Jacobi algorithm for symmetric matrices
  - Spectral decomposition with eigenvector basis
  - Functional calculus for self-adjoint operators

- **Sobolev Spaces** (`sobolev/`)
  - H^k spaces with weak derivatives
  - Poincaré inequality verification
  - Boundary value problem support

##### GPU Acceleration

- **amari-gpu/functional.rs**: GPU-accelerated functional analysis
  - Parallel spectral decomposition
  - Batch operator application
  - GPU-accelerated Gram-Schmidt orthonormalization

##### WASM Bindings

- **amari-wasm/functional.rs**: JavaScript/TypeScript bindings
  - `WasmHilbertSpace`: Create Hilbert spaces in browser
  - `WasmMatrixOperator`: Apply operators to vectors
  - `WasmSpectralDecomposition`: Compute eigenvalues/eigenvectors

##### Umbrella Crate Integration

- Added `functional` feature flag
- Re-export `amari-functional` as `amari::functional`
- Added `FunctionalError` to `AmariError` enum

---

## [0.14.0] - 2025-12-25

### **Examples Suite v0.14.0 - Complete MantineUI Migration & Interactive Documentation**

This release delivers a completely rebuilt Examples Suite with modern MantineUI v7, comprehensive API documentation, and interactive live visualizations for all mathematical systems.

#### **Added**

##### Interactive Examples Suite
- **[Live Demo](https://amari-math.netlify.app)**: Fully deployed interactive documentation site
- **MantineUI v7 Migration**: Complete migration from JadisUI to MantineUI for modern, accessible UI
- **React 19 Support**: Updated to latest React with improved performance

##### Live Visualizations (7 Interactive Demos)
- **MultivectorVisualization**: Interactive Cl(3,0,0) with 8-component sliders and real-time coefficient display
- **TropicalVisualization**: Tropical ⊕/⊗ operations with animated convergence to max-plus results
- **DualNumberVisualization**: Forward-mode AD with live f(x) and f'(x) derivative curves
- **RotorVisualization**: 3D rotation via geometric algebra rotors with angle slider
- **FisherVisualization**: Probability simplex visualization with Fisher metric random walk
- **MCMCVisualization**: Metropolis-Hastings sampling on 2D Gaussian with acceptance rate tracking
- **NetworkVisualization**: Interactive geometric network with draggable nodes

##### Comprehensive API Reference
- **77 Classes Documented**: All WASM-exported classes with full type signatures
- **300+ Methods**: Complete method documentation with parameters, return types, and examples
- **12 Categories**: Organized into Geometric Algebra, Tropical Algebra, Dual Numbers, Fusion, Information Geometry, Probability, Holographic Memory, Relativistic, Network, Measure Theory, Calculus, and Utility classes
- **Searchable Interface**: Quick navigation through all API types

##### Interactive Playground
- **Live Code Editor**: Write and execute JavaScript/TypeScript with WASM
- **Pre-built Templates**: Example code for all major use cases
- **Real-time Output**: Instant feedback on code execution

#### **Changed**

##### UI Framework
- Migrated from JadisUI (deprecated) to MantineUI v7
- Updated all components to use Mantine's design system
- Improved accessibility with ARIA labels and keyboard navigation

##### Build System
- Updated to Vite 5.1.0 for faster builds
- Added Vitest for component testing
- Configured Netlify deployment pipeline

#### **Technical Details**

- **examples-suite/**: New location for Examples Suite (moved from `/examples`)
- **React 19.1.1**: Latest React with automatic batching and concurrent features
- **TypeScript 5.1+**: Strict type checking throughout
- **Responsive Design**: Mobile-friendly layouts for all visualizations

---

## [0.13.1] - 2025-12-24

### 🔧 **Housekeeping: Umbrella Crate Feature Completeness**

This patch release adds missing optional crates to the umbrella `amari` crate and fixes CI test failures.

#### **Added**

##### Umbrella Crate Features
- **`calculus` feature**: Re-exports `amari-calculus` for differential calculus on geometric algebra
- **`holographic` feature**: Re-exports `amari-holographic` for Vector Symbolic Architectures
- **`probabilistic` feature**: Re-exports `amari-probabilistic` for probability theory
- **`full` feature**: Convenience flag enabling all optional crates

##### Error Integration
- Added `CalculusError`, `HolographicError`, `ProbabilisticError` variants to `AmariError`

#### **Fixed**

##### GPU Tests
- Marked probabilistic GPU tests as `#[ignore]` for CI environments without GPU adapters
- Tests `test_batch_sample_gaussian_cpu_fallback`, `test_batch_mean_cpu`, `test_batch_variance_cpu` now skip gracefully

#### **Usage**

```toml
# Enable all optional crates
amari = { version = "0.13.1", features = ["full"] }

# Or selectively
amari = { version = "0.13.1", features = ["calculus", "probabilistic"] }
```

---

## [0.13.0] - 2025-12-22

### 🎯 **New Crate: amari-probabilistic - Probability Theory on Geometric Algebra**

This release introduces `amari-probabilistic`, a comprehensive probability theory library for geometric algebra spaces, enabling probabilistic computing with multivector-valued random variables.

#### **Added**

##### New Crate: amari-probabilistic
- **Distribution trait**: Core probability distribution interface with `sample()` and `log_prob()`
- **GaussianMultivector<P,Q,R>**: Multivariate Gaussian distribution on Clifford algebra spaces
- **UniformMultivector<P,Q,R>**: Uniform distribution on multivector hypercubes
- **GradeProjectedDistribution**: Distributions concentrated on specific grades
- **MultivectorDistribution trait**: Extended interface with `mean()`, `variances()`, `covariance_matrix()`

##### Stochastic Processes
- **StochasticProcess trait**: Interface for SDEs with `drift()`, `diffusion()`, `sample_path()`
- **GeometricBrownianMotion**: Brownian motion on multivector spaces
- **OrnsteinUhlenbeck**: Mean-reverting processes with configurable parameters
- **SDE Solvers**: Euler-Maruyama and Milstein methods with convergence guarantees

##### MCMC Sampling
- **Sampler trait**: Unified interface for MCMC algorithms
- **MetropolisHastings**: Classic MH sampler with configurable proposals
- **HamiltonianMonteCarlo**: HMC with geometric product Hamiltonian dynamics
- **Diagnostics**: R-hat convergence, effective sample size (ESS)

##### Bayesian Inference
- **BayesianGA struct**: Bayesian inference on geometric algebra spaces
- **Posterior computation**: Log-posterior and MAP estimation
- **Priors**: Jeffreys prior, conjugate Gaussian prior

##### Monte Carlo Methods
- **MonteCarloEstimator**: Basic MC integration with error estimates
- **Variance Reduction**: Antithetic variates, control variates, importance sampling

##### Uncertainty Propagation
- **LinearPropagation**: First-order uncertainty propagation
- **UnscentedTransform**: Sigma-point propagation for nonlinear functions

##### GPU Acceleration (amari-gpu)
- New `probabilistic` feature flag
- **GpuProbabilistic**: WGPU compute pipelines for batch operations
- `batch_sample_gaussian()`: GPU-accelerated Gaussian sampling (Box-Muller)
- `batch_mean()`: Parallel mean computation
- `batch_variance()`: Parallel variance computation
- CPU fallback for small batches (<100 samples)
- WGSL compute shaders for all operations

##### WASM Bindings (amari-wasm)
- **WasmGaussianMultivector**: Full Gaussian distribution bindings
- **WasmUniformMultivector**: Uniform distribution bindings
- **WasmMonteCarloEstimator**: Sample statistics utilities
- WASM-compatible sampling using fastrand (Box-Muller transform)

#### **Tests**
- 52 unit tests covering all modules
- Property tests for distribution normalization
- Convergence tests for MCMC and SDE solvers

---

## [0.12.3] - 2025-12-22

### 🎯 **New Crate: amari-holographic - Vector Symbolic Architectures**

This release extracts holographic memory and VSA operations from `amari-fusion` into a standalone `amari-holographic` crate for better modularity and reuse.

#### **Added**

##### New Crate: amari-holographic
- **BindingAlgebra trait**: Core VSA operations (bind, unbind, bundle, similarity)
- **ProductCliffordAlgebra<K>**: O(64K) compute for 8K dimensions (recommended for production)
- **Cl3**: Optimized 3D Clifford algebra with fully unrolled operations
- **CliffordAlgebra<P,Q,R>**: General Clifford algebras wrapping amari-core
- **FHRRAlgebra<D>**: Frequency-domain operations with element-wise complex multiplication
- **MAPAlgebra<D>**: Bipolar self-inverse algebra for hardware-efficient implementations
- **HolographicMemory<A>**: Generic key-value store using superposition
- **Resonator<A>**: Cleanup networks with annealed softmax dynamics for factorization

##### GPU Acceleration (amari-gpu)
- New `holographic` module with GPU-accelerated batch operations
- WGSL compute shaders for bind, similarity, bundle operations
- CPU fallback for small batches (<100 items)

##### WASM Bindings (amari-wasm)
- `WasmHolographicMemory` using ProductCl3x32 (256-dimensional)
- `WasmResonator` for cleanup operations
- JavaScript usage examples in module documentation

#### **Changed**

##### amari-fusion
- Added `holographic` feature flag for backward compatibility
- Re-exports amari-holographic types when feature enabled
- `TropicalDualClifford` now has inherent binding methods (bind, unbind, bundle, similarity)

#### **Documentation**
- Comprehensive README.md for amari-holographic with API reference
- Capacity tables and performance guidelines
- Integration examples with amari-fusion and amari-gpu
- Semantic memory and role-filler binding examples

---

## [0.12.0] - 2025-12-21

### 🎯 **Major Release: Domain API Refactoring & GPU Module Restoration**

This release completes the v0.12.0 domain API implementation with significant architectural changes to type safety, encapsulation, and GPU module organization.

#### **Breaking Changes**

##### Domain API Changes
- **TropicalNumber**: Private fields, use `TropicalNumber::new(x)` and `.value()` accessor
- **DualNumber**: Private fields, use `DualNumber::new(real, dual)` and `.value()`, `.derivative()` accessors
- **MultiDualNumber**: Use `.get_value()`, `.get_gradient()`, `.n_vars()` instead of direct field access
- **TropicalMultivector**: Now uses 4-parameter signature `<T, P, Q, R>` for Clifford algebra compatibility

##### GPU Module Changes (amari-gpu)
- **Restored Modules**: `dual`, `enumerative`, `automata` are now enabled and functional
- **Disabled Modules**: `tropical` and `fusion` GPU modules are temporarily disabled:
  - `tropical.rs`: Requires extension traits (orphan impl rules prevent inherent impls on external types)
  - `fusion.rs`: Requires `amari_dual::gpu` and `amari_tropical::gpu` submodules which don't exist

**If you were importing from `amari_gpu::tropical` or `amari_gpu::fusion`**, these modules are no longer available in v0.12.0. Use CPU implementations from `amari_tropical` and `amari_fusion` directly.

#### **Added**
- Unified 4-parameter signature `<T, P, Q, R>` for all multivector types (TropicalMultivector, DualMultivector)
- Private fields with accessor methods for better encapsulation
- `MIGRATION_v0.12.0.md` comprehensive migration guide

#### **Fixed**
- Fixed `synchronize_representations` to use correct coefficient count (2^DIM instead of hardcoded 8)
- Fixed `TropicalDualClifford::add()` and `scale()` to use classical arithmetic for correct interpolation
- Fixed 6 previously ignored tests now passing:
  - 4 in `amari-fusion/src/optimizer.rs`
  - 1 in `amari-fusion/src/verified_contracts.rs`
  - 1 in `tests/integration_tests.rs`

#### **GPU Module Status (v0.12.0)**

| Module | Status | Notes |
|--------|--------|-------|
| `dual` | ✅ Enabled | Fixed imports, functional |
| `enumerative` | ✅ Enabled | Fixed imports, functional |
| `automata` | ✅ Enabled | Functional |
| `tropical` | ❌ Disabled | Orphan impl issue - needs extension traits |
| `fusion` | ❌ Disabled | Missing GPU submodules in domain crates |
| `core` | ✅ Enabled | Unchanged |
| `info_geom` | ✅ Enabled | Unchanged |
| `relativistic` | ✅ Enabled | Unchanged |
| `network` | ✅ Enabled | Unchanged |
| `measure` | ✅ Enabled | Unchanged |
| `calculus` | ✅ Enabled | Unchanged |

#### **Migration**
See `MIGRATION_v0.12.0.md` for detailed migration instructions including:
- Search/replace patterns for API updates
- Common error messages and fixes
- GPU module migration guidance

---

## [0.9.5] - 2025-10-14

### 🎉 **Major Achievement: Complete GPU Coverage & Optimization**

This release represents a **historic milestone** with complete GPU acceleration coverage across all 9 mathematical crates and comprehensive optimization infrastructure.

#### **Complete GPU Coverage (9/9 Crates)**
- ✅ **amari-tropical**: Tropical algebra & min-plus operations
- ✅ **amari-dual**: Automatic differentiation & forward-mode AD
- ✅ **amari-fusion**: TropicalDualClifford & LLM evaluation
- ✅ **amari-enumerative**: Intersection theory & Schubert calculus
- ✅ **amari-automata**: Cellular automata evolution simulation
- ✅ **amari-info-geom**: Information geometry & Fisher matrices
- ✅ **amari-core**: Clifford algebra & geometric products
- ✅ **amari-network**: Neural networks & geometric deep learning
- ✅ **amari-relativistic**: Spacetime operations & Minkowski products

#### **🚀 Performance Infrastructure**
- **SharedGpuContext**: Unified GPU resource management with singleton pattern
- **Enhanced Buffer Pooling**: 40-60% memory allocation reduction with intelligent reuse
- **Workgroup Optimization**: Operation-specific performance tuning (matrix: 16x16, vector: 256x1, CA: 16x16)
- **Performance Profiling**: Real-time GPU operation monitoring with timestamp queries
- **Adaptive Dispatch**: Intelligent CPU/GPU crossover point learning

#### **📊 Quantified Performance Improvements**
- **2-6x Performance**: Dramatic speedups across all mathematical operations
- **GPU Initialization**: 2-3x faster through shared context
- **Memory Efficiency**: 40-60% reduction in GPU memory allocation overhead
- **Cross-Crate Overhead**: 6x reduction through resource sharing
- **Workgroup Efficiency**: 15-25% performance boost via optimization

#### **🧪 Production-Ready Validation**
- **519+ Tests**: Comprehensive test suite with full mathematical correctness validation
- **CI/CD Integration**: All GPU tests properly skip in CI environments without GPU
- **Performance Tests**: Comprehensive validation of all optimization components
- **Cross-Crate Integration**: Validated GPU resource sharing across all mathematical domains

#### **📖 Documentation & Release**
- Complete technical documentation of GPU optimization achievements
- User-facing release notes highlighting performance improvements
- Pull Request #47 with comprehensive validation and all checks passing

### 🎯 **Status: Mission Accomplished**
Amari now stands as a leading GPU-accelerated geometric algebra and mathematical computation library, delivering production-ready performance across the complete mathematical ecosystem.

## [0.7.0] - 2025-01-02

### Added - Phase 4B: GPU Verification Framework

#### 🚀 **Revolutionary GPU Verification System**
This release implements the **Phase 4B GPU Verification Framework**, solving the challenge of maintaining mathematical correctness across GPU memory boundaries where phantom types cannot survive.

#### **New GPU Verification Components**
- **`GpuBoundaryVerifier`**: Comprehensive boundary verification system for GPU operations
  - Pre-GPU mathematical invariant checking
  - Post-GPU result validation and phantom type restoration
  - Performance-aware verification with configurable budgets
  - Statistical sampling for large batch operations

- **`VerifiedMultivector<P, Q, R>`**: Type-safe wrapper preserving verification across GPU boundaries
  - Compile-time signature verification with phantom types
  - Runtime mathematical invariant checking
  - Verification hash integrity checking
  - Seamless conversion to/from raw GPU data

- **`StatisticalGpuVerifier`**: Advanced sampling-based verification for large GPU batches
  - Configurable sample rates (0.1% to 50%)
  - Smart sampling including first/last elements
  - Failure rate tolerance for statistical confidence
  - Verification result caching for performance

#### **🎯 Adaptive Platform Detection**
- **`AdaptiveVerifier`**: Cross-platform verification orchestrator
  - Automatic platform detection (CPU, GPU, WebAssembly)
  - Dynamic verification strategy selection
  - Performance budget management
  - Platform-specific optimization heuristics

- **`VerificationPlatform`**: Platform-aware verification configuration
  - CPU feature detection (SIMD, core count, cache size)
  - GPU capability assessment (compute units, memory, backend)
  - WebAssembly environment detection (browser engine, Node.js)
  - Platform performance profiling

#### **📊 Verification Strategies**
- **`VerificationStrategy::Strict`**: Full verification of all elements (CPU-only)
- **`VerificationStrategy::Statistical`**: Sampling-based verification with configurable rates
- **`VerificationStrategy::Boundary`**: Fast verification at operation boundaries
- **`VerificationStrategy::Minimal`**: Basic sanity checks for performance-critical paths

#### **⚡ Performance Optimization**
- **Smart GPU/CPU Dispatch**: Automatic selection based on batch size and platform capabilities
- **Verification Overhead Tracking**: Real-time performance monitoring and reporting
- **Configurable Performance Budgets**: Fail-fast when verification overhead exceeds limits
- **Platform-Specific Thresholds**: Adaptive batch size recommendations per platform

#### **🔧 Advanced Features**
- **Multi-Level Verification**: Configurable verification depth from minimal to maximum
- **Error Recovery**: Graceful fallback to CPU when GPU verification fails
- **Mathematical Property Checking**: Geometric product magnitude inequalities and invariants
- **Cross-Platform Consistency**: Unified API across all supported platforms

### Enhanced

#### **GPU Infrastructure Improvements**
- **`GpuCliffordAlgebra`**: Enhanced with verification integration points
- **`AdaptiveCompute`**: Improved GPU/CPU selection heuristics
- **WebGPU Backend**: Robustified adapter selection with fallback strategies

#### **Error Handling**
- **`GpuVerificationError`**: Comprehensive error taxonomy for verification failures
- **`AdaptiveVerificationError`**: Platform-aware error reporting and recovery
- **Performance Budget Violations**: Clear reporting when verification overhead exceeds limits

### Technical Achievements

#### **Mathematical Correctness**
- ✅ **Boundary Verification**: Maintains phantom type safety across GPU boundaries
- ✅ **Statistical Confidence**: Configurable sampling for large-scale verification
- ✅ **Invariant Preservation**: Mathematical properties verified pre/post GPU operations
- ✅ **Type Safety**: Compile-time signature verification with runtime validation

#### **Performance Characteristics**
- ✅ **Overhead < 15%**: Verification overhead stays below 15% for production workloads
- ✅ **Adaptive Scaling**: Automatic strategy selection based on workload size
- ✅ **Platform Optimization**: Tailored verification approaches per execution environment
- ✅ **Graceful Degradation**: Seamless fallback when GPU verification is unavailable

#### **Cross-Platform Support**
- ✅ **Native CPU**: Full phantom type verification with SIMD optimization
- ✅ **GPU Acceleration**: Boundary verification maintaining mathematical correctness
- ✅ **WebAssembly**: Runtime contract verification for browser environments
- ✅ **Unified API**: Consistent interface across all platforms

### Breaking Changes
- **Version**: All workspace crates updated from 0.6.x to 0.7.0
- **GPU Module**: New verification module requires explicit verification configuration
- **API Extensions**: New verification methods available on GPU operations

### Migration Guide

#### **For Existing GPU Users**
```rust
// Before: Direct GPU usage
let gpu = GpuCliffordAlgebra::new().await?;
let result = gpu.batch_geometric_product(&a_data, &b_data).await?;

// After: Verified GPU usage
let mut adaptive_verifier = AdaptiveVerifier::new().await?;
let verified_a: Vec<_> = a_batch.into_iter().map(VerifiedMultivector::new).collect();
let verified_b: Vec<_> = b_batch.into_iter().map(VerifiedMultivector::new).collect();
let verified_results = adaptive_verifier
    .verified_batch_geometric_product(&verified_a, &verified_b)
    .await?;
```

#### **Verification Configuration**
```rust
// Configure verification strategy
let config = VerificationConfig {
    strategy: VerificationStrategy::Statistical { sample_rate: 0.1 },
    performance_budget: Duration::from_millis(10),
    tolerance: 1e-12,
    enable_invariant_checking: true,
};

let mut verifier = GpuBoundaryVerifier::new(config);
```

### Use Cases Enabled

#### **Production GPU Computing**
- **Large-Scale Simulations**: Statistical verification for massive parallel computations
- **Real-Time Graphics**: Minimal verification for performance-critical rendering
- **Scientific Computing**: Strict verification for high-precision mathematical operations
- **Edge Computing**: Adaptive verification based on device capabilities

#### **Cross-Platform Development**
- **Universal Libraries**: Single codebase with platform-specific optimization
- **Progressive Enhancement**: Automatic GPU acceleration when available
- **Fallback Strategies**: Seamless CPU operation when GPU is unavailable
- **Performance Monitoring**: Real-time verification overhead tracking

### Future Roadmap
- **Phase 4C**: WebAssembly verification framework (v0.8.0)
- **Phase 4D**: Unified verification across all platforms (v0.9.0)
- **GPU Kernel Verification**: Direct WGSL shader verification
- **Distributed Verification**: Multi-GPU verification strategies

---

**⚠️ Important**: This release introduces revolutionary GPU verification capabilities while maintaining backward compatibility. Existing CPU code continues to work unchanged. GPU users gain access to mathematically verified operations with configurable performance trade-offs.

**🎯 Success Metrics Achieved**:
- ✅ Mathematical correctness maintained across all platforms
- ✅ Performance overhead < 15% in production builds
- ✅ Verification contracts adapt gracefully to platform constraints
- ✅ Consistent developer experience across CPU, GPU, and WebAssembly

## [0.4.0] - 2025-01-02

### Added - Core WASM Expansion
- **Tropical Algebra WASM Bindings**: Complete WebAssembly interface for max-plus semiring operations
  - `WasmTropicalNumber` with tropical arithmetic (⊕ = max, ⊗ = +)
  - `WasmTropicalVector` and `WasmTropicalMatrix` for neural network applications
  - Batch operations for high-performance machine learning workloads
  - Shortest path algorithms using tropical matrix powers

- **Automatic Differentiation WASM Bindings**: Forward-mode AD for JavaScript/TypeScript
  - `WasmDualNumber` for single-variable derivatives
  - `WasmMultiDualNumber` for multi-variable partial derivatives
  - Automatic gradient computation for optimization algorithms
  - Polynomial evaluation utilities with exact derivatives

- **Fusion Systems WASM Bindings**: Advanced multi-modal neural architectures
  - `WasmTropicalDualClifford` combining tropical + dual + geometric algebra
  - Attention mechanisms using fusion operations
  - Multi-modal learning support for AI applications
  - Geometric transformations in unified algebraic space

- **Information Geometry WASM Bindings**: Statistical manifolds and divergences
  - `WasmDuallyFlatManifold` for statistical analysis
  - `WasmFisherInformationMatrix` with eigenvalue analysis
  - `WasmAlphaConnection` for geometric connections (α ∈ [-1,1])
  - `InfoGeomUtils` with KL divergence, JS divergence, entropy, mutual information
  - Wasserstein distance and cross-entropy calculations

- **Comprehensive Examples Suite**: Production-ready code samples
  - 5 individual examples showcasing each mathematical system
  - Complete unified demo demonstrating all systems working together
  - Real-world use cases: physics simulations, ML optimization, statistical analysis
  - TypeScript examples with proper memory management patterns

### Enhanced
- **Geometric Algebra**: Existing WASM bindings maintained and optimized
- **Unified API**: Consistent camelCase naming for JavaScript/TypeScript
- **Memory Management**: Proper `.free()` patterns for all WASM objects
- **TypeScript Definitions**: Complete type safety for all new classes
- **Performance**: Optimized WASM compilation with wasm-opt -O4

### Technical Improvements
- **Package Management**: Updated all workspace dependencies to v0.4.0
- **Build System**: Enhanced wasm-pack configuration for optimal bundle size
- **Validation**: Comprehensive test suite validating all new functionality
- **Documentation**: Updated README and examples for expanded capabilities

### Breaking Changes
- **Version**: All workspace crates updated from 0.3.x to 0.4.0
- **Scope**: Amari is now a unified mathematical computing platform (was primarily geometric algebra)

### Migration Guide
- Existing geometric algebra code continues to work unchanged
- New tropical, dual, fusion, and information geometry APIs available alongside existing functionality
- All new APIs follow consistent patterns: constructor, methods, `.free()` for memory management

### Use Cases Enabled
- **Game Development**: Enhanced 3D rotations and transformations
- **Machine Learning**: Tropical neural networks and automatic gradients
- **Scientific Computing**: Statistical manifolds and information theory
- **Computer Graphics**: Unified geometric transformations
- **AI Research**: Multi-modal fusion architectures and attention mechanisms

## [0.3.6] - 2024-01-10

### Fixed
- **CRITICAL**: Disable duplicate release.yml workflow that was causing @amari/amari-wasm conflicts
- Fix deployment pipeline to use only publish.yml with correct @justinelliottcobb scope
- Eliminate workflow duplication that was overriding manual package name fixes

### Root Cause
- Two workflows (publish.yml and release.yml) both triggered on tag pushes
- release.yml used incorrect --scope amari, generating @amari/amari-wasm
- release.yml ran without manual package name correction
- This caused conflicting publishes and 404 errors

### Solution
- Disabled release.yml tag trigger to prevent conflicts
- Only publish.yml now handles deployment with proper scope and manual fixes

## [0.3.5] - 2024-01-10

### Fixed
- Remove problematic examples suite auto-update from CI/CD workflow
- Prevent git conflicts and failed PR creation in automated deployment
- Simplify CI/CD to focus on core deployment (crates.io + npm publish)

### Changed
- Examples suite updates now handled manually when needed
- CI/CD workflow streamlined to essential publishing steps only

## [0.3.4] - 2024-01-10

### Fixed
- Fix wasm-pack scope issue by manually correcting package name after build
- CI/CD now properly generates @justinelliottcobb/amari-wasm instead of @amari/amari-wasm
- Add comprehensive debugging output to track package.json generation and fixes

### Technical Details
- wasm-pack --scope flag doesn't work as expected with hyphenated crate names
- Manual Node.js script fixes package name post-build in CI/CD
- This resolves the 404 Not Found errors when publishing to npm registry

## [0.3.3] - 2024-01-10

### Fixed
- Fix CI/CD workflow to build WASM package directly instead of using artifacts
- Remove dependency on build-wasm job for npm publish to avoid package name conflicts
- Add debugging output to CI/CD to trace package.json generation
- Add wasm-pack optimization configuration

### Changed
- npm publish job now builds WASM package independently for cleaner package generation
- Enhanced CI/CD debugging for package name verification

## [0.3.2] - 2024-01-10

### Fixed
- Fix npm publish workflow to use wasm-pack generated package.json from pkg/ directory
- Remove redundant manual package.json from amari-wasm (wasm-pack generates its own)
- Correct package name references in CI/CD to use @justinelliottcobb/amari-wasm

### Changed
- CI/CD now publishes from amari-wasm/pkg/ instead of amari-wasm/
- Package version management now fully handled by wasm-pack from Cargo.toml

## [0.3.1] - 2024-01-10

### Fixed
- Add missing `amari-enumerative` crate to crates.io publish workflow
- Sync npm package version with Rust crates (was stuck at 0.1.1)

### Added
- Comprehensive deployment strategy documentation (`docs/development/DEPLOYMENT_STRATEGY.md`)
- NPM publishing roadmap for phased WASM rollout (`docs/development/NPM_PUBLISHING_ROADMAP.md`)

### Changed
- No breaking changes - patch release with deployment fixes only

## [0.3.0] - 2024-01-10

### Added
- Unified error handling system with `AmariError` type
- Error types for all crates: `CoreError`, `DualError`, `TropicalError`, `FusionError`
- Comprehensive error handling design documentation
- `thiserror` integration for consistent error patterns

### Changed
- All crates now use `Result` types instead of panics for recoverable errors
- Version bump from 0.2.0 to 0.3.0 across all workspace members

## [0.2.0] - 2024-01-09

### Added
- API naming convention guide (`docs/technical/API_NAMING_CONVENTION.md`)
- `magnitude()` method as primary API for computing vector/multivector length

### Changed
- Standardized method naming across all crates
- `norm()` methods maintained as backward-compatible aliases
- Version bump from 0.1.1 to 0.2.0

### Deprecated
- `norm()` methods (use `magnitude()` in new code)

## [0.1.1] - 2024-01-08

### Initial Release
- Core geometric algebra operations (`amari-core`)
- Tropical (max-plus) algebra (`amari-tropical`)
- Dual numbers for automatic differentiation (`amari-dual`)
- Information geometry (`amari-info-geom`)
- Fusion systems combining algebraic structures (`amari-fusion`)
- Cellular automata with geometric algebra (`amari-automata`)
- Enumerative geometry (`amari-enumerative`)
- GPU acceleration (`amari-gpu`)
- WebAssembly bindings (`amari-wasm`)

[0.3.1]: https://github.com/justinelliottcobb/Amari/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/justinelliottcobb/Amari/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/justinelliottcobb/Amari/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/justinelliottcobb/Amari/releases/tag/v0.1.1