// SPDX-License-Identifier: MIT OR Apache-2.0

//! SMT obligation ceilings, the runtime meter, and the frozen solver
//! profile.
//!
//! Ceilings are associated constants on [`SmtConfig`]; the validating
//! constructors accept tightened values only, and the builders validate
//! exactly the field they set. [`SmtResources`] copies the validated
//! ceilings for one obligation and charges every unit BEFORE the work it
//! meters. [`SolverProfile`] freezes the tactic, the parameter vector, the
//! version identity, and the linked Z3 version; the timeout is the only
//! caller-tunable solver parameter and is bound into the profile digest.

use alloc::vec::Vec;

use crate::relation::Sha256Digest;

use super::SmtError;

/// Frame label for the configuration digest.
const CONFIG_FRAME: &str = "amari.smt.config/v1";
/// Frame label for the solver-profile digest.
const PROFILE_FRAME: &str = "amari.smt.profile/v1";

/// Parameter-kind tag for a boolean profile parameter.
const PARAMETER_TAG_BOOL: u8 = 0;
/// Parameter-kind tag for an unsigned profile parameter.
const PARAMETER_TAG_UINT: u8 = 1;

/// Validated obligation ceilings and the wall-clock timeout.
///
/// Every field starts at its hard maximum (except the timeout, which the
/// caller supplies) and can only be tightened, so an `SmtConfig` in hand
/// bounds more work than any value a caller could have asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmtConfig {
    timeout_ms: u32,
    max_rules: usize,
    max_symbols: usize,
    max_variables: usize,
    max_term_nodes: usize,
    max_assertions: usize,
}

impl SmtConfig {
    /// Hard ceiling on rules per obligation.
    pub const MAX_RULES: usize = 256;
    /// Hard ceiling on ranked symbols per signature.
    pub const MAX_SYMBOLS: usize = 512;
    /// Hard ceiling on distinct variables per obligation or per rule.
    pub const MAX_VARIABLES: usize = 512;
    /// Hard ceiling on term nodes per budget.
    pub const MAX_TERM_NODES: usize = 65_536;
    /// Hard ceiling on assertions per obligation (rules plus the query).
    pub const MAX_ASSERTIONS: usize = 4_096;
    /// Hard ceiling on the solver timeout in milliseconds.
    pub const MAX_TIMEOUT_MS: u32 = 30_000;

    /// Validate the wall-clock timeout; every other ceiling starts at its
    /// hard maximum and is tightened with the builders below.
    pub fn new(timeout_ms: u32) -> Result<Self, SmtError> {
        check_timeout(timeout_ms)?;
        Ok(Self {
            timeout_ms,
            max_rules: Self::MAX_RULES,
            max_symbols: Self::MAX_SYMBOLS,
            max_variables: Self::MAX_VARIABLES,
            max_term_nodes: Self::MAX_TERM_NODES,
            max_assertions: Self::MAX_ASSERTIONS,
        })
    }

    /// Tighten the rule ceiling.
    pub fn with_rules(self, max_rules: usize) -> Result<Self, SmtError> {
        check_limit("smt rules", max_rules, self.max_rules)?;
        Ok(Self { max_rules, ..self })
    }

    /// Tighten the symbol ceiling.
    pub fn with_symbols(self, max_symbols: usize) -> Result<Self, SmtError> {
        check_limit("smt symbols", max_symbols, self.max_symbols)?;
        Ok(Self {
            max_symbols,
            ..self
        })
    }

    /// Tighten the variable ceiling.
    pub fn with_variables(self, max_variables: usize) -> Result<Self, SmtError> {
        check_limit("smt variables", max_variables, self.max_variables)?;
        Ok(Self {
            max_variables,
            ..self
        })
    }

    /// Tighten the term-node ceiling.
    pub fn with_term_nodes(self, max_term_nodes: usize) -> Result<Self, SmtError> {
        check_limit("smt term nodes", max_term_nodes, self.max_term_nodes)?;
        Ok(Self {
            max_term_nodes,
            ..self
        })
    }

    /// Tighten the assertion ceiling.
    pub fn with_assertions(self, max_assertions: usize) -> Result<Self, SmtError> {
        check_limit("smt assertions", max_assertions, self.max_assertions)?;
        Ok(Self {
            max_assertions,
            ..self
        })
    }

    /// The validated wall-clock timeout in milliseconds.
    pub fn timeout_ms(&self) -> u32 {
        self.timeout_ms
    }

    /// The rule ceiling.
    pub fn max_rules(&self) -> usize {
        self.max_rules
    }

    /// The symbol ceiling.
    pub fn max_symbols(&self) -> usize {
        self.max_symbols
    }

    /// The variable ceiling.
    pub fn max_variables(&self) -> usize {
        self.max_variables
    }

    /// The term-node ceiling.
    pub fn max_term_nodes(&self) -> usize {
        self.max_term_nodes
    }

    /// The assertion ceiling.
    pub fn max_assertions(&self) -> usize {
        self.max_assertions
    }

    /// Framed configuration digest: the timeout and every ceiling.
    pub fn digest(&self) -> Sha256Digest {
        let mut payload = Vec::with_capacity(4 + 5 * 8);
        payload.extend_from_slice(&self.timeout_ms.to_le_bytes());
        for field in [
            self.max_rules,
            self.max_symbols,
            self.max_variables,
            self.max_term_nodes,
            self.max_assertions,
        ] {
            payload.extend_from_slice(&count_u64(field).to_le_bytes());
        }
        Sha256Digest::framed(CONFIG_FRAME, &payload)
    }
}

impl Default for SmtConfig {
    /// The full-ceiling profile with the maximum timeout.
    fn default() -> Self {
        Self {
            timeout_ms: Self::MAX_TIMEOUT_MS,
            max_rules: Self::MAX_RULES,
            max_symbols: Self::MAX_SYMBOLS,
            max_variables: Self::MAX_VARIABLES,
            max_term_nodes: Self::MAX_TERM_NODES,
            max_assertions: Self::MAX_ASSERTIONS,
        }
    }
}

/// One obligation's running budget.
///
/// Every ceiling is copied from a validated [`SmtConfig`], and every
/// charge is checked BEFORE the counter moves: a rejected charge leaves
/// the budget exactly as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmtResources {
    max_rules: usize,
    max_symbols: usize,
    max_variables: usize,
    max_term_nodes: usize,
    max_assertions: usize,
    term_nodes: usize,
    variables: usize,
    rules: usize,
    symbols: usize,
    assertions: usize,
}

impl SmtResources {
    /// Open an obligation budget under the given configuration.
    pub fn new(config: &SmtConfig) -> Self {
        Self {
            max_rules: config.max_rules(),
            max_symbols: config.max_symbols(),
            max_variables: config.max_variables(),
            max_term_nodes: config.max_term_nodes(),
            max_assertions: config.max_assertions(),
            term_nodes: 0,
            variables: 0,
            rules: 0,
            symbols: 0,
            assertions: 0,
        }
    }

    /// Check that pending children fit BEFORE they are named or scheduled.
    pub fn ensure_term_nodes(&self, additional: usize) -> Result<(), SmtError> {
        if self.term_nodes.saturating_add(additional) > self.max_term_nodes {
            return Err(SmtError::LimitExceeded {
                resource: "smt term nodes",
                limit: self.max_term_nodes,
            });
        }
        Ok(())
    }

    /// Charge one term node.
    pub fn record_term_node(&mut self) -> Result<(), SmtError> {
        charge(&mut self.term_nodes, self.max_term_nodes, "smt term nodes")
    }

    /// Charge one distinct variable.
    pub fn record_variable(&mut self) -> Result<(), SmtError> {
        charge(&mut self.variables, self.max_variables, "smt variables")
    }

    /// Charge one rule.
    pub fn record_rule(&mut self) -> Result<(), SmtError> {
        charge(&mut self.rules, self.max_rules, "smt rules")
    }

    /// Charge one signature symbol.
    pub fn record_symbol(&mut self) -> Result<(), SmtError> {
        charge(&mut self.symbols, self.max_symbols, "smt symbols")
    }

    /// Charge one assertion.
    pub fn record_assertion(&mut self) -> Result<(), SmtError> {
        charge(&mut self.assertions, self.max_assertions, "smt assertions")
    }

    /// Term nodes accounted so far.
    pub fn term_nodes(&self) -> usize {
        self.term_nodes
    }

    /// Distinct variables accounted so far.
    pub fn variables(&self) -> usize {
        self.variables
    }

    /// Rules accounted so far.
    pub fn rules(&self) -> usize {
        self.rules
    }

    /// Signature symbols accounted so far.
    pub fn symbols(&self) -> usize {
        self.symbols
    }

    /// Assertions accounted so far.
    pub fn assertions(&self) -> usize {
        self.assertions
    }
}

/// The frozen, versioned solver selection.
///
/// No instance is ever constructed: the profile is pure associated data,
/// so the selection cannot vary per problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolverProfile;

impl SolverProfile {
    /// Profile version tag, bound into every certificate.
    pub const ID: &'static str = "amari.smt.profile/v16";
    /// The one tactic this module ever instantiates.
    pub const TACTIC: &'static str = "smt";
    /// Automatic parameter derivation is disabled: the vector is fixed.
    pub const AUTO_CONFIG: bool = false;
    /// The frozen random seed.
    pub const RANDOM_SEED: u32 = 0;
    /// Model-based quantifier instantiation, at Z3's default.
    pub const MBQI: bool = true;
    /// E-matching quantifier instantiation, at Z3's default.
    pub const EMATCHING: bool = true;
    /// Process-global values pinned by the caller's explicit initialization.
    /// Amari takes exclusive ownership of these settings until the process
    /// exits; later differences are typed setup rejections, not new profiles.
    /// On LLP64 targets, UINT_MAX is left at Z3's native default rather than
    /// written through strtol (which would clamp it). Clean initialization
    /// verifies the exact native value; drift is rejected instead of clamped.
    pub const GLOBAL_PROFILE: [(&'static str, &'static str); 167] = [
        ("solver.smtlib2_log", ""),
        ("solver.cancel_backup_file", ""),
        ("solver.proof.log", ""),
        ("solver.lemmas2console", "false"),
        ("solver.instantiations2console", "false"),
        ("solver.axioms2files", "false"),
        ("rlimit", "0"),
        ("trace", "false"),
        ("smt.phase_selection", "0"),
        ("sat.euf", "false"),
        ("sat.smt", "false"),
        ("sat.ddfw_search", "false"),
        ("sat.prob_search", "false"),
        ("sat.local_search", "false"),
        ("smt.sls.enable", "false"),
        ("smt.threads", "1"),
        ("smt.qi.cost", "(+ weight generation)"),
        ("parallel.enable", "false"),
        ("smt.case_split", "0"),
        ("smt.relevancy", "1"),
        ("smt.string_solver", "seq"),
        ("memory_high_watermark", "0"),
        ("memory_high_watermark_mb", "0"),
        ("memory_max_size", "0"),
        ("smt.qi.profile_freq", "4294967295"),
        ("smt.max_conflicts", "4294967295"),
        ("smt.qi.profile", "false"),
        ("smt.mbqi.id", ""),
        ("smt.qi.max_instances", "4294967295"),
        ("smt.restart.max", "4294967295"),
        ("smt.qi.eager_threshold", "10"),
        ("smt.qi.lazy_threshold", "20"),
        ("smt.qi.max_multi_patterns", "0"),
        ("smt.qi.quick_checker", "0"),
        ("smt.mbqi.max_cexs", "1"),
        ("smt.mbqi.max_cexs_incr", "0"),
        ("smt.mbqi.force_template", "10"),
        ("smt.logic", ""),
        ("smt.random_seed", "0"),
        ("smt.macro_finder", "false"),
        ("smt.quasi_macros", "false"),
        ("smt.restricted_quasi_macros", "false"),
        ("smt.phase_caching_on", "400"),
        ("smt.phase_caching_off", "100"),
        ("smt.restart_factor", "1.1"),
        ("smt.delay_units", "false"),
        ("smt.delay_units_threshold", "32"),
        ("smt.elim_unconstrained", "true"),
        ("smt.solve_eqs", "true"),
        ("smt.solve_eqs.non_ground", "true"),
        ("smt.propagate_values", "true"),
        ("smt.bound_simplifier", "true"),
        ("smt.pull_nested_quantifiers", "false"),
        ("smt.candidate_models", "false"),
        ("smt.cube_depth", "1"),
        ("smt.threads.max_conflicts", "400"),
        ("smt.threads.cube_frequency", "2"),
        ("smt.q.lift_ite", "0"),
        ("smt.q.lite", "false"),
        ("smt.induction", "false"),
        ("smt.dack", "1"),
        ("smt.dack.eq", "false"),
        ("smt.dack.factor", "0.1"),
        ("smt.dack.gc", "2000"),
        ("smt.dack.gc_inv_decay", "0.8"),
        ("smt.dack.threshold", "10"),
        ("smt.theory_case_split", "false"),
        ("smt.theory_aware_branching", "false"),
        ("smt.lemma_gc_strategy", "0"),
        ("smt.qsat_use_qel", "true"),
        ("rewriter.max_memory", "4294967295"),
        ("rewriter.max_steps", "4294967295"),
        ("rewriter.push_ite_arith", "false"),
        ("rewriter.push_ite_bv", "false"),
        ("rewriter.pull_cheap_ite", "false"),
        ("rewriter.bv_ineq_consistency_test_max", "0"),
        ("rewriter.unfold_recursive_functions", "false"),
        ("rewriter.cache_all", "false"),
        ("rewriter.enable_der", "true"),
        ("rewriter.rewrite_patterns", "false"),
        ("rewriter.ignore_patterns_on_ground_qbody", "true"),
        ("pi.max_multi_patterns", "0"),
        ("pi.block_loop_patterns", "true"),
        ("pi.decompose_patterns", "true"),
        ("pi.arith", "1"),
        ("pi.use_database", "false"),
        ("pi.enabled", "true"),
        ("pi.arith_weight", "5"),
        ("pi.non_nested_arith_weight", "10"),
        ("pi.pull_quantifiers", "true"),
        ("pi.warnings", "false"),
        ("nnf.max_memory", "4294967295"),
        ("nnf.sk_hack", "false"),
        ("nnf.mode", "skolem"),
        ("nnf.ignore_labels", "false"),
        ("sat.max_memory", "4294967295"),
        ("sat.phase", "caching"),
        ("sat.phase.sticky", "true"),
        ("sat.search.unsat.conflicts", "400"),
        ("sat.search.sat.conflicts", "400"),
        ("sat.rephase.base", "1000"),
        ("sat.reorder.base", "4294967295"),
        ("sat.reorder.itau", "4"),
        ("sat.reorder.activity_scale", "100"),
        ("sat.propagate.prefetch", "true"),
        ("sat.restart", "ema"),
        ("sat.restart.initial", "2"),
        ("sat.restart.max", "4294967295"),
        ("sat.restart.fast", "true"),
        ("sat.restart.factor", "1.5"),
        ("sat.restart.margin", "1.1"),
        ("sat.restart.emafastglue", "0.03"),
        ("sat.restart.emaslowglue", "0.00001"),
        ("sat.variable_decay", "110"),
        ("sat.inprocess.max", "4294967295"),
        ("sat.inprocess.out", ""),
        ("sat.branching.heuristic", "vsids"),
        ("sat.branching.anti_exploration", "false"),
        ("sat.random_freq", "0.01"),
        ("sat.random_seed", "0"),
        ("sat.burst_search", "100"),
        ("sat.enable_pre_simplify", "false"),
        ("sat.max_conflicts", "4294967295"),
        ("sat.gc", "glue_psm"),
        ("sat.gc.initial", "20000"),
        ("sat.gc.increment", "500"),
        ("sat.gc.small_lbd", "3"),
        ("sat.gc.k", "7"),
        ("sat.gc.burst", "false"),
        ("sat.gc.defrag", "true"),
        ("sat.simplify.delay", "0"),
        ("sat.force_cleanup", "false"),
        ("sat.minimize_lemmas", "true"),
        ("sat.dyn_sub_res", "true"),
        ("sat.core.minimize", "false"),
        ("sat.core.minimize_partial", "false"),
        ("sat.backtrack.scopes", "100"),
        ("sat.backtrack.conflicts", "4000"),
        ("sat.threads", "1"),
        ("sat.dimacs.core", "false"),
        ("sat.drat.disable", "false"),
        ("sat.smt.proof.check", "false"),
        ("sat.drat.file", ""),
        ("sat.drat.binary", "false"),
        ("sat.drat.check_unsat", "false"),
        ("sat.drat.check_sat", "false"),
        ("sat.drat.activity", "false"),
        ("sat.cardinality.solver", "true"),
        ("sat.pb.solver", "solver"),
        ("sat.pb.min_arity", "9"),
        ("sat.cardinality.encoding", "grouped"),
        ("sat.pb.resolve", "cardinality"),
        ("sat.pb.lemma_format", "cardinality"),
        ("model_evaluator.max_memory", "4294967295"),
        ("model_evaluator.max_steps", "4294967295"),
        ("smt.clause_proof", "false"),
        ("model.partial", "false"),
        ("smt.restart_strategy", "1"),
        ("memory_max_alloc_count", "0"),
        ("smt.mbqi.max_iterations", "1000"),
        ("smt.mbqi.trace", "false"),
        ("verbose", "0"),
        ("auto_config", "false"),
        ("smt.mbqi", "true"),
        ("smt.ematching", "true"),
        ("model", "true"),
        ("proof", "false"),
    ];
    /// Local context policy, applied before any native solver exists. It
    /// overrides ambient logging and resource defaults without mutating them.
    /// Global logging is rejected rather than redirected; the local resource
    /// limit is zero only after the global guard has accepted the environment.
    pub const CONTEXT_POLICY: &'static str = "reject-global-log-and-rlimit;model=true;rlimit=0";
    /// Every parameter name this module sets, in the order it sets them.
    pub const PARAMETERS: [&'static str; 5] = [
        "auto_config",
        "timeout",
        "random_seed",
        "smt.mbqi",
        "smt.ematching",
    ];

    /// The linked Z3's version string (identity, not diagnostics).
    pub fn z3_version() -> &'static str {
        z3::full_version()
    }

    /// Framed profile digest: identity, tactic, the parameter vector with
    /// the effective timeout, and the linked Z3 version.
    pub fn digest(timeout_ms: u32) -> Sha256Digest {
        let mut payload = Vec::new();
        push_text(&mut payload, Self::ID);
        push_text(&mut payload, Self::TACTIC);
        push_text(&mut payload, Self::z3_version());
        push_text(&mut payload, Self::CONTEXT_POLICY);
        for (name, value) in Self::GLOBAL_PROFILE {
            push_text(&mut payload, name);
            push_text(&mut payload, value);
        }

        let values: [(u8, u64); Self::PARAMETERS.len()] = [
            (PARAMETER_TAG_BOOL, u64::from(u8::from(Self::AUTO_CONFIG))),
            (PARAMETER_TAG_UINT, u64::from(timeout_ms)),
            (PARAMETER_TAG_UINT, u64::from(Self::RANDOM_SEED)),
            (PARAMETER_TAG_BOOL, u64::from(u8::from(Self::MBQI))),
            (PARAMETER_TAG_BOOL, u64::from(u8::from(Self::EMATCHING))),
        ];
        for (name, (tag, value)) in Self::PARAMETERS.iter().zip(values) {
            push_text(&mut payload, name);
            payload.push(tag);
            payload.extend_from_slice(&value.to_le_bytes());
        }
        Sha256Digest::framed(PROFILE_FRAME, &payload)
    }

    /// Build a fresh context with local diagnostics/resource authority. No
    /// process-global parameter is read or changed by this module.
    pub(crate) fn context() -> z3::Config {
        let mut context = z3::Config::new();
        context.set_model_generation(true);
        context.set_proof_generation(false);
        context.set_param_value("rlimit", "0");
        context
    }

    /// Build the exact parameter vector.
    ///
    /// Crate-private: it exposes a Z3 type, and the parameters must be set
    /// from inside the solver, never by a caller. `auto_config = false`
    /// freezes the selection; every other value is Z3's documented default
    /// for this fragment, so the frozen vector is behaviour-preserving.
    /// `smt.mbqi` and `smt.ematching` use Z3's module-scoped spelling of the
    /// same two defaults.
    pub(crate) fn parameters(timeout_ms: u32) -> z3::Params {
        let mut params = z3::Params::new();
        params.set_bool("auto_config", Self::AUTO_CONFIG);
        params.set_u32("timeout", timeout_ms);
        params.set_u32("random_seed", Self::RANDOM_SEED);
        params.set_bool("smt.mbqi", Self::MBQI);
        params.set_bool("smt.ematching", Self::EMATCHING);
        params
    }
}

/// Reject a zero or above-ceiling limit.
fn check_limit(resource: &'static str, value: usize, ceiling: usize) -> Result<(), SmtError> {
    if value == 0 || value > ceiling {
        return Err(SmtError::InvalidLimit {
            resource,
            value,
            ceiling,
        });
    }
    Ok(())
}

/// Reject a zero or above-ceiling timeout.
fn check_timeout(timeout_ms: u32) -> Result<(), SmtError> {
    if timeout_ms == 0 || timeout_ms > SmtConfig::MAX_TIMEOUT_MS {
        return Err(SmtError::InvalidLimit {
            resource: "smt timeout ms",
            value: timeout_ms as usize,
            ceiling: SmtConfig::MAX_TIMEOUT_MS as usize,
        });
    }
    Ok(())
}

/// Charge one unit before the work it meters.
fn charge(counter: &mut usize, ceiling: usize, resource: &'static str) -> Result<(), SmtError> {
    let next = counter.saturating_add(1);
    if next > ceiling {
        return Err(SmtError::LimitExceeded {
            resource,
            limit: ceiling,
        });
    }
    *counter = next;
    Ok(())
}

/// `usize` to `u64` without a lossy cast on any supported target.
pub(crate) fn count_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Append a length-prefixed string, so every encoding is prefix-free.
pub(crate) fn push_text(payload: &mut Vec<u8>, text: &str) {
    let len = u32::try_from(text.len()).unwrap_or(u32::MAX);
    payload.extend_from_slice(&len.to_le_bytes());
    payload.extend_from_slice(text.as_bytes());
}
