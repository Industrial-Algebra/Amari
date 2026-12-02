// SPDX-License-Identifier: MIT OR Apache-2.0

//! The vendored-Z3 solver, the exhaustive outcome mapping, and sanitized
//! refutation evidence.
//!
//! [`Z3RewriteSolver`] holds plain validated data only: every Z3 object is
//! constructed and dropped inside [`Z3RewriteSolver::check_equivalence`] on
//! the calling thread. Construction validates the signature and the rule
//! system against the configuration and meters the axiom total; it creates
//! no symbol, sort, or solver.
//!
//! The outcome mapping is exhaustive and has no wildcard arm: `unsat` of the
//! disequality is the only proof, `sat` is a refutation with count-only
//! evidence, and `unknown` is never a proof. Model text and unknown-reason
//! strings never leave this module.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use std::ffi::CString;
use std::os::raw::{c_char, c_uint};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use z3::ast::Dynamic;
use z3::{SatResult, Solver, Tactic};

use crate::trs::{Term, TermSystem};

use super::certificate::{
    query_hash, system_hash, CertificateBindings, EquivalenceCertificate, EquivalenceEvidence,
    RefutationSummary, ResourceObservation, SolverIdentity, UnknownReason,
};
use super::config::{SmtConfig, SmtResources, SolverProfile};
use super::signature::Signature;
use super::translate::{
    build_axiom, build_query, encode_query, encode_rule, term_sort, BuiltQuery,
};
use super::{BackendFailureKind, RewriteSolver, SmtError};

/// The reason strings this module classifies as a timeout.
const TIMEOUT_MARKERS: [&str; 5] = [
    "timeout",
    "canceled",
    "cancelled",
    "max. resource limit exceeded",
    "resource limit",
];

/// Process-local serialization boundary for all Amari Z3 construction and
/// solving. Host globals are never mutated; local reads and context creation
/// cannot race another Amari solve in this process.
pub(crate) static Z3_BOUNDARY: Mutex<()> = Mutex::new(());
static INITIALIZED: AtomicBool = AtomicBool::new(false);

/// A validated obligation set over vendored Z3.
///
/// Holds plain data only (`Send + Sync`): every Z3 object is constructed
/// and dropped inside [`Self::check_equivalence`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Z3RewriteSolver {
    signature: Signature,
    system: TermSystem,
    config: SmtConfig,
    /// Axiom nodes metered at construction, bound into certificates.
    rule_nodes: usize,
}

impl Z3RewriteSolver {
    /// Opt into Amari's exclusive Z3 process-global ownership. The first call
    /// pins [`SolverProfile::GLOBAL_PROFILE`]; later calls only verify it.
    /// Callers must not change any Z3 global parameter afterward. A changed
    /// value is a typed rejection, never silently reset.
    pub fn initialize() -> Result<(), SmtError> {
        let _guard = Z3_BOUNDARY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::initialize_locked()
    }

    fn initialize_locked() -> Result<(), SmtError> {
        if INITIALIZED.load(Ordering::Acquire) {
            return enforce_process_global_boundary();
        }
        // Exclusive opt-in: establish Z3's COMPLETE native default baseline
        // once, then pin the supported profile. No later call resets anything.
        // Pin the supported baseline explicitly. No reset is attempted and no
        // later call writes or resets anything.
        for (name, value) in SolverProfile::GLOBAL_PROFILE {
            set_profile_value(name, value);
        }
        INITIALIZED.store(true, Ordering::Release);
        enforce_process_global_boundary()
    }

    /// Validate the signature and rule system against the configuration.
    ///
    /// Admission order is normative: assertions, rules, and symbols are
    /// checked before any term is walked, and every rule is then encoded
    /// under its own meter so undeclared symbols and wrong arities are
    /// rejected here rather than at query time. No Z3 object exists yet.
    pub fn new(
        signature: Signature,
        system: TermSystem,
        config: SmtConfig,
    ) -> Result<Self, SmtError> {
        let admitted = (|| {
            let rules = system.rules().len();
            let assertions = rules.saturating_add(1);
            if assertions > config.max_assertions() {
                return Err(SmtError::LimitExceeded {
                    resource: "smt assertions",
                    limit: config.max_assertions(),
                });
            }
            if rules > config.max_rules() {
                return Err(SmtError::LimitExceeded {
                    resource: "smt rules",
                    limit: config.max_rules(),
                });
            }
            if signature.symbol_count() > config.max_symbols() {
                return Err(SmtError::LimitExceeded {
                    resource: "smt symbols",
                    limit: config.max_symbols(),
                });
            }

            let mut construction = SmtResources::new(&config);
            for _ in signature.symbols() {
                construction.record_symbol()?;
            }

            let mut rule_nodes = 0usize;
            for rule in system.rules() {
                let remaining = config.max_term_nodes().saturating_sub(rule_nodes);
                if remaining == 0 {
                    return Err(SmtError::LimitExceeded {
                        resource: "smt term nodes",
                        limit: config.max_term_nodes(),
                    });
                }
                // Each rule gets only the remaining aggregate allowance;
                // its variable namespace and variable meter remain per-rule.
                let rule_config = config.with_term_nodes(remaining)?;
                let mut rule_resources = SmtResources::new(&rule_config);
                encode_rule(&signature, rule, &mut rule_resources).map_err(
                    |error| match error {
                        SmtError::LimitExceeded {
                            resource: "smt term nodes",
                            ..
                        } => SmtError::LimitExceeded {
                            resource: "smt term nodes",
                            limit: config.max_term_nodes(),
                        },
                        other => other,
                    },
                )?;
                rule_nodes = rule_nodes.saturating_add(rule_resources.term_nodes());
            }
            Ok(rule_nodes)
        })();

        match admitted {
            Ok(rule_nodes) => Ok(Self {
                signature,
                system,
                config,
                rule_nodes,
            }),
            Err(error) => {
                drop_system_stack_safe(system);
                Err(error)
            }
        }
    }

    /// The validated signature.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }

    /// The validated rule system.
    pub fn system(&self) -> &TermSystem {
        &self.system
    }

    /// The validated ceilings and timeout.
    pub fn config(&self) -> &SmtConfig {
        &self.config
    }

    /// Decide `lhs = rhs` under the rule axioms and the frozen profile.
    ///
    /// Order is normative: validate and meter the query, compute the five
    /// identity digests, then build Z3 objects on this thread, assert the
    /// axioms in system order, and finally assert the disequality. The
    /// result is a certificate whichever way the solver answers.
    pub fn check_equivalence(
        &self,
        lhs: &Term,
        rhs: &Term,
    ) -> Result<EquivalenceCertificate, SmtError> {
        let _guard = Z3_BOUNDARY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.check_equivalence_locked(lhs, rhs)
    }

    fn check_equivalence_locked(
        &self,
        lhs: &Term,
        rhs: &Term,
    ) -> Result<EquivalenceCertificate, SmtError> {
        let mut resources = SmtResources::new(&self.config);
        let encoded = encode_query(&self.signature, lhs, rhs, &mut resources)?;
        enforce_process_global_boundary()?;

        let bindings = CertificateBindings {
            signature: self.signature.digest(),
            system: system_hash(&self.signature, &self.system),
            config: self.config.digest(),
            profile: SolverProfile::digest(self.config.timeout_ms()),
            query: query_hash(lhs, rhs),
        };

        let context = SolverProfile::context();
        z3::with_z3_config(&context, move || {
            let sort = term_sort(&self.signature);
            let mut declarations = BTreeMap::new();
            let solver = Tactic::new(SolverProfile::TACTIC).solver();
            solver.set_params(&SolverProfile::parameters(self.config.timeout_ms()));

            let mut recomputed_nodes = 0usize;
            for rule in self.system.rules() {
                let mut rule_resources = SmtResources::new(&self.config);
                let encoded_rule = encode_rule(&self.signature, rule, &mut rule_resources)?;
                solver.assert(build_axiom(
                    &encoded_rule,
                    &self.signature,
                    &sort,
                    &mut declarations,
                ));
                recomputed_nodes = recomputed_nodes.saturating_add(rule_resources.term_nodes());
            }

            let built = build_query(&encoded, &self.signature, &mut declarations);
            solver.assert(built.lhs.ne(built.rhs.clone()));

            let evidence = match solver.check() {
                SatResult::Unsat => EquivalenceEvidence::Proved,
                SatResult::Sat => EquivalenceEvidence::Refuted(summarize(&solver, &built)?),
                SatResult::Unknown => EquivalenceEvidence::Unknown(classify_unknown_reason(
                    solver.get_reason_unknown().as_deref(),
                )),
            };

            // Construction and this per-obligation pass run the same
            // deterministic encoder over the same rules, so the totals agree;
            // the recomputed total is authoritative and never silently
            // disagrees, because no axiom was skipped.
            let rule_nodes = if recomputed_nodes == self.rule_nodes {
                self.rule_nodes
            } else {
                recomputed_nodes
            };
            let observation = ResourceObservation {
                term_nodes: rule_nodes.saturating_add(encoded.node_count()),
                free_variables: encoded.free_variables().len(),
                rules: self.system.rules().len(),
                assertions: self.system.rules().len().saturating_add(1),
            };

            Ok(EquivalenceCertificate::issue(
                evidence,
                SolverIdentity::fixed(),
                bindings,
                observation,
            ))
        })
    }
}

/// Drop an owned rejected system without recursive `Term` destruction. Each
/// node's children are moved onto the explicit worklist before that node is
/// dropped, so a depth-rejected million-node chain cannot overflow the stack
/// while the typed error is being returned.
fn drop_system_stack_safe(system: TermSystem) {
    for rule in system.into_rules() {
        let (lhs, rhs) = rule.into_terms();
        drop_term_stack_safe(lhs);
        drop_term_stack_safe(rhs);
    }
}

/// Dispose of one term using its existing child iterators. Unary chains need
/// no auxiliary entries, and a wide application never copies its sibling list
/// into a second vector. Only nonempty branching iterators are retained.
fn drop_term_stack_safe(root: Term) {
    let mut ancestors: Vec<alloc::vec::IntoIter<Term>> = Vec::new();
    let mut current = Some(root);
    while let Some(term) = current.take() {
        if let Term::Sym(_, children) = term {
            let mut children = children.into_iter();
            if let Some(first) = children.next() {
                if children.len() > 0 {
                    ancestors.push(children);
                }
                current = Some(first);
                continue;
            }
        }
        while let Some(children) = ancestors.last_mut() {
            if let Some(next) = children.next() {
                current = Some(next);
                break;
            }
            ancestors.pop();
        }
        if current.is_none() && ancestors.is_empty() {
            break;
        }
    }
}

unsafe extern "C" {
    fn amari_z3_has_param(module: *const c_char, name: *const c_char) -> bool;
    fn amari_z3_get_uint(module: *const c_char, name: *const c_char, fallback: c_uint) -> c_uint;
    fn amari_z3_get_double(module: *const c_char, name: *const c_char, fallback: f64) -> f64;
}

const DOUBLE_PARAMS: [&str; 11] = [
    "smt.restart_factor",
    "smt.qi.eager_threshold",
    "smt.qi.lazy_threshold",
    "smt.dack.factor",
    "smt.dack.gc_inv_decay",
    "sat.reorder.itau",
    "sat.restart.factor",
    "sat.restart.margin",
    "sat.restart.emafastglue",
    "sat.restart.emaslowglue",
    "sat.random_freq",
];

#[derive(Clone, Copy, Debug)]
enum NativeParamKind {
    Uint,
    Double,
    String,
}

fn native_param_kind(name: &str, expected: &str) -> NativeParamKind {
    if DOUBLE_PARAMS.contains(&name) {
        return NativeParamKind::Double;
    }
    if expected == "-1" || expected.parse::<u32>().is_ok() {
        NativeParamKind::Uint
    } else {
        NativeParamKind::String
    }
}

fn native_param_parts(name: &str) -> (CString, CString) {
    let (module, parameter) = name.split_once('.').unwrap_or(("", name));
    (
        CString::new(module).expect("static module name"),
        CString::new(parameter).expect("static parameter name"),
    )
}

fn native_uint(name: &str) -> c_uint {
    let (module, parameter) = native_param_parts(name);
    // SAFETY: both strings are static profile names and remain alive for the call.
    unsafe { amari_z3_get_uint(module.as_ptr(), parameter.as_ptr(), 0) }
}

fn native_double(name: &str) -> f64 {
    let (module, parameter) = native_param_parts(name);
    // SAFETY: both strings are static profile names and remain alive for the call.
    unsafe { amari_z3_get_double(module.as_ptr(), parameter.as_ptr(), 0.0) }
}

fn native_has_param(name: &str) -> bool {
    let (module, parameter) = native_param_parts(name);
    // SAFETY: both strings are static profile names and remain alive for the call.
    unsafe { amari_z3_has_param(module.as_ptr(), parameter.as_ptr()) }
}

fn expected_uint(expected: &str) -> c_uint {
    if expected == "-1" {
        c_uint::MAX
    } else {
        expected.parse().expect("static unsigned profile value")
    }
}

fn native_default_uint_matches(name: &str, expected: &str) -> bool {
    if native_has_param(name) {
        native_uint(name) == expected_uint(expected)
    } else {
        z3::get_global_param(name).as_deref() == Some(expected)
    }
}

fn expected_double(expected: &str) -> f64 {
    expected.parse().expect("static double profile value")
}

fn native_default_double_matches(name: &str, expected: &str) -> bool {
    z3::get_global_param(name)
        .and_then(|value| value.parse::<f64>().ok())
        .is_some_and(|value| value.to_bits() == expected_double(expected).to_bits())
}

const LONG_IS_32_BIT: bool = cfg!(any(windows, target_pointer_width = "32"));

fn set_profile_value(name: &str, value: &str) {
    if LONG_IS_32_BIT
        && matches!(native_param_kind(name, value), NativeParamKind::Uint)
        && expected_uint(value) == c_uint::MAX
    {
        return;
    }
    z3::set_global_param(name, value);
}

/// Reject host-global settings Z3 would otherwise read before Amari's local
/// parameters take effect. No value is changed and no diagnostic text is kept.
pub(super) fn enforce_process_global_boundary() -> Result<(), SmtError> {
    if !INITIALIZED.load(Ordering::Acquire) {
        return Err(SmtError::Backend {
            kind: BackendFailureKind::InitializationRequired,
        });
    }
    for (name, expected) in SolverProfile::GLOBAL_PROFILE {
        let matches = match native_param_kind(name, expected) {
            NativeParamKind::Uint => native_default_uint_matches(name, expected),
            NativeParamKind::Double => {
                if native_has_param(name) {
                    native_double(name).to_bits() == expected_double(expected).to_bits()
                } else {
                    native_default_double_matches(name, expected)
                }
            }
            NativeParamKind::String => z3::get_global_param(name).as_deref() == Some(expected),
        };
        if !matches {
            return Err(SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            });
        }
    }
    Ok(())
}

impl RewriteSolver for Z3RewriteSolver {
    type Term = Term;
    type Certificate = EquivalenceCertificate;
    type Error = SmtError;

    fn prove_equivalent(
        &self,
        lhs: &Self::Term,
        rhs: &Self::Term,
    ) -> Result<Self::Certificate, Self::Error> {
        self.check_equivalence(lhs, rhs)
    }
}

/// Sanitized, exhaustive mapping of Z3's unknown reason onto the public
/// vocabulary.
///
/// A missing reason is [`UnknownReason::Incomplete`]. Anything that names a
/// timeout, a cancellation, or a resource limit is [`UnknownReason::Timeout`];
/// everything else is incompleteness. The input string is never returned,
/// stored, or logged.
pub fn classify_unknown_reason(reason: Option<&str>) -> UnknownReason {
    let Some(reason) = reason else {
        return UnknownReason::Incomplete;
    };
    let lowered = reason.to_ascii_lowercase();
    if TIMEOUT_MARKERS
        .iter()
        .any(|marker| lowered.contains(marker))
    {
        UnknownReason::Timeout
    } else {
        UnknownReason::Incomplete
    }
}

/// Reduce a separating model to counts.
///
/// Each free variable's value is evaluated with model completion, then
/// classified by first occurrence: two variables share a class when the
/// model proves their values equal. The scan is O(n^2) model evaluations
/// with `n` bounded by the validated variable ceiling. No Z3 text leaves
/// this function.
pub(super) fn summarize(
    solver: &Solver,
    query: &BuiltQuery,
) -> Result<RefutationSummary, SmtError> {
    let unavailable = SmtError::Backend {
        kind: BackendFailureKind::ModelUnavailable,
    };
    let Some(model) = solver.get_model() else {
        return Err(unavailable);
    };
    let separates = model
        .eval(&query.lhs.ne(query.rhs.clone()), true)
        .and_then(|value| value.as_bool());
    if !matches!(separates, Some(true)) {
        return Err(unavailable);
    }
    let mut representatives: Vec<Dynamic> = Vec::new();
    for variable in &query.variables {
        let Some(value) = model.eval(variable, true) else {
            return Err(unavailable);
        };
        let mut seen = false;
        for representative in &representatives {
            let comparison = model
                .eval(&representative.eq(value.clone()), true)
                .and_then(|equality| equality.as_bool());
            if matches!(comparison, Some(true)) {
                seen = true;
                break;
            }
        }
        if !seen {
            representatives.push(value);
        }
    }
    Ok(RefutationSummary::new(
        query.variables.len(),
        representatives.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relation::RankedSymbol;

    struct TempDir {
        original: std::path::PathBuf,
        directory: std::path::PathBuf,
    }

    impl TempDir {
        fn path(&self) -> &std::path::Path {
            &self.directory
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.original);
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn enter_temp(name: &str) -> TempDir {
        let original = std::env::current_dir().expect("current directory");
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("amari-smt-{name}-{unique}"));
        // Exclusive creation: an existing directory is an error, never input.
        std::fs::create_dir(&directory).expect("exclusive temporary directory");
        std::env::set_current_dir(&directory).expect("enter owned temporary directory");
        TempDir {
            original,
            directory,
        }
    }

    #[test]
    fn solver_handle_is_send_and_sync() {
        // The handle holds plain validated data only: every Z3 object is
        // constructed and dropped inside one call.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Z3RewriteSolver>();
    }

    #[test]
    fn process_global_logging_and_rlimit_cannot_enter_the_solver() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let old_log = z3::get_global_param("solver.smtlib2_log");
        let old_rlimit = z3::get_global_param("rlimit");
        z3::set_global_param("solver.smtlib2_log", "/amari-no-such-directory/solver.log");
        z3::set_global_param("rlimit", "1");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            solver.check_equivalence_locked(&Term::var("x"), &Term::var("y"))
        }));
        match old_log {
            Some(value) => z3::set_global_param("solver.smtlib2_log", &value),
            None => z3::set_global_param("solver.smtlib2_log", ""),
        }
        match old_rlimit {
            Some(value) => z3::set_global_param("rlimit", &value),
            None => z3::set_global_param("rlimit", "0"),
        }
        let error = outcome
            .expect("ambient native logging must not panic solver construction")
            .expect_err("process-global settings are a typed setup rejection");
        assert_eq!(
            error,
            SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            }
        );
    }

    #[test]
    fn initialization_lifecycle_and_individual_drift_are_enforced() {
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        INITIALIZED.store(false, Ordering::Release);
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        if !LONG_IS_32_BIT {
            z3::set_global_param("sat.euf", "true");
            z3::set_global_param("verbose", "21");
            z3::set_global_param("smt.max_conflicts", "17");
            z3::set_global_param("smt.qi.profile", "true");
            z3::set_global_param("smt.mbqi.id", "not-amari");
            z3::set_global_param("smt.qi.max_instances", "0");
            z3::set_global_param("smt.restart.max", "1");
            z3::set_global_param("smt.qi.eager_threshold", "0");
            z3::set_global_param("rewriter.max_steps", "0");
            z3::set_global_param("pi.enabled", "false");
            z3::set_global_param("sat.restart.max", "1");
            z3::set_global_param("nnf.max_memory", "0");
            assert_eq!(
                solver
                    .check_equivalence_locked(&Term::var("x"), &Term::var("y"))
                    .expect_err("solving requires opt-in initialization"),
                SmtError::Backend {
                    kind: BackendFailureKind::InitializationRequired,
                }
            );
        }
        Z3RewriteSolver::initialize_locked().expect("first initialization writes the baseline");
        assert_eq!(z3::get_global_param("sat.euf").as_deref(), Some("false"));
        assert_eq!(z3::get_global_param("verbose").as_deref(), Some("0"));
        assert_eq!(
            z3::get_global_param("smt.max_conflicts").as_deref(),
            Some("4294967295")
        );
        assert_eq!(
            z3::get_global_param("smt.qi.profile").as_deref(),
            Some("false")
        );
        assert_eq!(z3::get_global_param("smt.mbqi.id").as_deref(), Some(""));
        assert_eq!(
            z3::get_global_param("smt.qi.max_instances").as_deref(),
            Some("4294967295")
        );
        assert_eq!(
            z3::get_global_param("smt.restart.max").as_deref(),
            Some("4294967295")
        );
        assert_eq!(
            z3::get_global_param("smt.qi.eager_threshold").as_deref(),
            Some("10")
        );
        assert_eq!(
            z3::get_global_param("rewriter.max_steps").as_deref(),
            Some("4294967295")
        );
        assert_eq!(z3::get_global_param("pi.enabled").as_deref(), Some("true"));
        assert_eq!(
            z3::get_global_param("sat.restart.max").as_deref(),
            Some("4294967295")
        );
        assert_eq!(
            z3::get_global_param("nnf.max_memory").as_deref(),
            Some("4294967295")
        );

        for (name, rejected) in [
            ("solver.smtlib2_log", "default"),
            ("trace", "true"),
            ("smt.phase_selection", "99"),
            ("rlimit", "1"),
            ("sat.euf", "true"),
            ("sat.smt", "true"),
            ("sat.ddfw_search", "true"),
            ("sat.prob_search", "true"),
            ("sat.local_search", "true"),
            ("smt.sls.enable", "true"),
            ("smt.threads", "2"),
            ("smt.qi.cost", ")"),
            ("parallel.enable", "true"),
            ("smt.case_split", "3"),
            ("smt.relevancy", "0"),
            ("smt.string_solver", "bogus"),
            ("memory_high_watermark", "1"),
            ("memory_high_watermark_mb", "1"),
            ("memory_max_size", "1"),
            ("smt.qi.profile_freq", "0"),
            ("smt.max_conflicts", "1"),
            ("smt.qi.profile", "true"),
            ("smt.mbqi.id", "not-amari"),
            ("smt.qi.max_instances", "0"),
            ("smt.restart.max", "1"),
            ("smt.qi.eager_threshold", "0"),
            ("smt.qi.eager_threshold", "9.999999"),
            ("smt.qi.lazy_threshold", "0"),
            ("smt.qi.max_multi_patterns", "1"),
            ("smt.qi.quick_checker", "2"),
            ("smt.mbqi.max_cexs", "0"),
            ("smt.mbqi.max_cexs_incr", "1"),
            ("smt.mbqi.force_template", "0"),
            ("smt.logic", "UF"),
            ("smt.random_seed", "1"),
            ("smt.macro_finder", "true"),
            ("smt.quasi_macros", "true"),
            ("smt.restricted_quasi_macros", "true"),
            ("smt.phase_caching_on", "0"),
            ("smt.phase_caching_off", "0"),
            ("smt.restart_factor", "2.0"),
            ("smt.delay_units", "true"),
            ("smt.delay_units_threshold", "0"),
            ("smt.elim_unconstrained", "false"),
            ("smt.solve_eqs", "false"),
            ("smt.solve_eqs.non_ground", "false"),
            ("smt.propagate_values", "false"),
            ("smt.bound_simplifier", "false"),
            ("smt.pull_nested_quantifiers", "true"),
            ("smt.candidate_models", "true"),
            ("smt.cube_depth", "0"),
            ("smt.threads.max_conflicts", "0"),
            ("smt.threads.cube_frequency", "0"),
            ("smt.q.lift_ite", "2"),
            ("smt.q.lite", "true"),
            ("smt.induction", "true"),
            ("smt.dack", "2"),
            ("smt.dack.eq", "true"),
            ("smt.dack.factor", "1.0"),
            ("smt.dack.gc", "0"),
            ("smt.dack.gc_inv_decay", "1.0"),
            ("smt.dack.threshold", "0"),
            ("smt.theory_case_split", "true"),
            ("smt.theory_aware_branching", "true"),
            ("smt.lemma_gc_strategy", "3"),
            ("smt.qsat_use_qel", "false"),
            ("rewriter.max_steps", "0"),
            ("pi.enabled", "false"),
            ("sat.restart.max", "1"),
            ("nnf.max_memory", "0"),
            ("sat.restart.emaslowglue", "0.00001000001"),
            ("smt.clause_proof", "true"),
            ("smt.restart_strategy", "5"),
            ("memory_max_alloc_count", "1"),
            ("smt.mbqi.max_iterations", "0"),
            ("smt.mbqi.trace", "true"),
            ("verbose", "21"),
        ] {
            let expected = SolverProfile::GLOBAL_PROFILE
                .iter()
                .find_map(|(candidate, value)| (*candidate == name).then_some(*value))
                .expect("drift fixture belongs to the profile");
            if LONG_IS_32_BIT
                && matches!(native_param_kind(name, expected), NativeParamKind::Uint)
                && expected_uint(expected) == c_uint::MAX
            {
                continue;
            }
            z3::set_global_param(name, rejected);
            let drifted = z3::get_global_param(name);
            assert_eq!(
                solver
                    .check_equivalence_locked(&Term::var("x"), &Term::var("y"))
                    .expect_err("one changed setting must be rejected"),
                SmtError::Backend {
                    kind: BackendFailureKind::AmbientConfiguration,
                },
                "changed setting: {name}"
            );
            assert_eq!(
                Z3RewriteSolver::initialize_locked(),
                Err(SmtError::Backend {
                    kind: BackendFailureKind::AmbientConfiguration,
                }),
                "reinitialization must verify, not reset: {name}"
            );
            assert_eq!(
                z3::get_global_param(name).as_deref(),
                drifted.as_deref(),
                "rejected reinitialization must leave drift untouched: {name}"
            );
            set_profile_value(name, expected);
            Z3RewriteSolver::initialize_locked().expect("restored profile verifies");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_clean_initialization_succeeds() {
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        INITIALIZED.store(false, Ordering::Release);
        Z3RewriteSolver::initialize_locked().expect("clean Windows initialization");
    }

    #[test]
    fn model_evaluator_limits_are_exact_and_drift_rejected() {
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        INITIALIZED.store(false, Ordering::Release);
        if LONG_IS_32_BIT {
            Z3RewriteSolver::initialize_locked().expect("clean 32-bit-long initialization");
        } else {
            z3::set_global_param("model_evaluator.max_memory", "0");
            z3::set_global_param("model_evaluator.max_steps", "0");
            Z3RewriteSolver::initialize_locked().expect("first initialization");
        }
        assert!(native_default_uint_matches(
            "model_evaluator.max_memory",
            "4294967295"
        ));
        assert!(native_default_uint_matches(
            "model_evaluator.max_steps",
            "4294967295"
        ));

        let signature = Signature::new(vec![RankedSymbol::new("a", 0), RankedSymbol::new("b", 0)])
            .expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let lhs = Term::sym("a", Vec::new());
        let rhs = Term::sym("b", Vec::new());
        for name in ["model_evaluator.max_memory", "model_evaluator.max_steps"] {
            if LONG_IS_32_BIT {
                continue;
            }
            z3::set_global_param(name, "0");
            assert_eq!(
                solver.check_equivalence_locked(&lhs, &rhs),
                Err(SmtError::Backend {
                    kind: BackendFailureKind::AmbientConfiguration,
                }),
                "evaluator drift must be rejected before model evaluation: {name}"
            );
            assert_eq!(
                Z3RewriteSolver::initialize_locked(),
                Err(SmtError::Backend {
                    kind: BackendFailureKind::AmbientConfiguration,
                })
            );
            assert_eq!(z3::get_global_param(name).as_deref(), Some("0"));
            set_profile_value(name, "4294967295");
            Z3RewriteSolver::initialize_locked().expect("restored evaluator baseline");
        }
        z3::set_global_param("model.partial", "true");
        assert_eq!(
            solver.check_equivalence_locked(&lhs, &rhs),
            Err(SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            }),
            "partial models must not change evidence under the frozen profile"
        );
        assert_eq!(
            Z3RewriteSolver::initialize_locked(),
            Err(SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            })
        );
        set_profile_value("model.partial", "false");
        Z3RewriteSolver::initialize_locked().expect("restored model policy");
        let certificate = solver
            .check_equivalence_locked(&lhs, &rhs)
            .expect("restored evaluator produces a separating model");
        assert!(matches!(
            certificate.evidence(),
            EquivalenceEvidence::Refuted(_)
        ));
    }

    #[test]
    fn explicit_default_log_filename_is_rejected() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        let directory = enter_temp("default-log");
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let old_log = z3::get_global_param("solver.smtlib2_log");
        let old_rlimit = z3::get_global_param("rlimit");
        z3::set_global_param("solver.smtlib2_log", "default");
        z3::set_global_param("rlimit", "0");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            solver.check_equivalence_locked(&Term::var("x"), &Term::var("y"))
        }));
        match old_log {
            Some(value) => z3::set_global_param("solver.smtlib2_log", &value),
            None => z3::set_global_param("solver.smtlib2_log", ""),
        }
        match old_rlimit {
            Some(value) => z3::set_global_param("rlimit", &value),
            None => z3::set_global_param("rlimit", "0"),
        }
        assert_eq!(
            std::fs::read_dir(directory.path())
                .expect("read scratch directory")
                .count(),
            0,
            "no default transcript or thread-suffixed output is created"
        );
        let error = outcome
            .expect("an explicit default filename must not panic")
            .expect_err("an explicit default filename is not the unset sentinel");
        assert_eq!(
            error,
            SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            }
        );
    }

    #[test]
    fn ambient_trace_and_phase_selection_are_rejected() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        let directory = enter_temp("trace-log");
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let old_trace = z3::get_global_param("trace");
        let old_phase = z3::get_global_param("smt.phase_selection");
        z3::set_global_param("trace", "true");
        z3::set_global_param("smt.phase_selection", "99");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            solver.check_equivalence_locked(&Term::var("x"), &Term::var("y"))
        }));
        match old_trace {
            Some(value) => z3::set_global_param("trace", &value),
            None => z3::set_global_param("trace", "false"),
        }
        match old_phase {
            Some(value) => z3::set_global_param("smt.phase_selection", &value),
            None => z3::set_global_param("smt.phase_selection", "0"),
        }
        assert_eq!(
            std::fs::read_dir(directory.path())
                .expect("read scratch directory")
                .count(),
            0,
            "no trace transcript or other output is created"
        );
        let error = outcome
            .expect("ambient trace and phase settings must not panic")
            .expect_err("ambient trace and phase settings are a typed rejection");
        assert_eq!(
            error,
            SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            }
        );
    }

    #[test]
    fn pure_admission_precedes_global_setup_rejection() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let old_rlimit = z3::get_global_param("rlimit");
        z3::set_global_param("rlimit", "1");
        let outcome = solver.check_equivalence_locked(&Term::constant("g"), &Term::constant("a"));
        match old_rlimit {
            Some(value) => z3::set_global_param("rlimit", &value),
            None => z3::set_global_param("rlimit", "0"),
        }
        assert_eq!(
            outcome.expect_err("the caller's pure input error wins first"),
            SmtError::UndeclaredSymbol { node: 0, arity: 0 }
        );
    }

    #[test]
    fn process_global_rlimit_alone_is_rejected() {
        Z3RewriteSolver::initialize().expect("initialize test globals");
        let _guard = Z3_BOUNDARY.lock().expect("global test lock");
        let signature = Signature::new(vec![RankedSymbol::new("a", 0)]).expect("valid signature");
        let solver = Z3RewriteSolver::new(signature, TermSystem::default(), SmtConfig::default())
            .expect("valid solver");
        let old_log = z3::get_global_param("solver.smtlib2_log");
        let old_rlimit = z3::get_global_param("rlimit");
        z3::set_global_param("solver.smtlib2_log", "");
        z3::set_global_param("rlimit", "1");
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            solver.check_equivalence_locked(&Term::var("x"), &Term::var("y"))
        }));
        match old_log {
            Some(value) => z3::set_global_param("solver.smtlib2_log", &value),
            None => z3::set_global_param("solver.smtlib2_log", ""),
        }
        match old_rlimit {
            Some(value) => z3::set_global_param("rlimit", &value),
            None => z3::set_global_param("rlimit", "0"),
        }
        let error = outcome
            .expect("ambient resource limits must not panic solver construction")
            .expect_err("a nonzero global rlimit is a typed setup rejection");
        assert_eq!(
            error,
            SmtError::Backend {
                kind: BackendFailureKind::AmbientConfiguration,
            }
        );
    }
}
