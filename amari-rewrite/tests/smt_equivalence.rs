// SPDX-License-Identifier: MIT OR Apache-2.0

//! Contract tests for the experimental `smt` surface (0.25, Task 50).
//!
//! The tests are grouped by implementation unit: configuration and the
//! frozen profile, signature admission, the pure encoding IR, certificate
//! identity, and the solver outcome mapping. Only `unsat` proves, `sat`
//! refutes, and `unknown` never proves.

#![cfg(feature = "smt")]

use amari_rewrite::smt::{
    bound_variable_name, classify_unknown_reason, encode_query, encode_rule, free_variable_name,
    function_name, function_name_checked, query_hash, system_hash, term_sort_name,
    EquivalenceEvidence, RankedSymbol, RewriteSolver, Signature, SmtConfig, SmtError, SmtResources,
    SolverProfile, UnknownReason, Z3RewriteSolver, MAX_TERM_DEPTH,
};
use amari_rewrite::trs::{Rule, Term, TermSystem, Variable};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() && ACTIVE.with(Cell::get) {
            BYTES.with(|bytes| bytes.set(bytes.get() + layout.size()));
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn measure_bytes<T>(body: impl FnOnce() -> T) -> (usize, T) {
    BYTES.with(|bytes| bytes.set(0));
    ACTIVE.with(|active| active.set(true));
    let value = body();
    ACTIVE.with(|active| active.set(false));
    (BYTES.with(Cell::get), value)
}

fn invalid_limit<T: core::fmt::Debug>(result: Result<T, SmtError>, resource: &str, ceiling: usize) {
    match result {
        Err(SmtError::InvalidLimit {
            resource: got,
            value,
            ceiling: got_ceiling,
        }) => {
            assert_eq!(got, resource);
            assert_eq!(got_ceiling, ceiling);
            assert!(
                value == 0 || value > ceiling,
                "value {value} is inside the ceiling {ceiling}"
            );
        }
        other => panic!("expected an invalid-limit error for {resource}, got {other:?}"),
    }
}

fn limit_exceeded<T: core::fmt::Debug>(result: Result<T, SmtError>, resource: &str, limit: usize) {
    match result {
        Err(SmtError::LimitExceeded {
            resource: got,
            limit: got_limit,
        }) => {
            assert_eq!(got, resource);
            assert_eq!(got_limit, limit);
        }
        other => panic!("expected a limit error for {resource}, got {other:?}"),
    }
}

#[test]
fn config_default_is_the_full_ceiling_profile() {
    let config = SmtConfig::default();
    assert_eq!(config.timeout_ms(), SmtConfig::MAX_TIMEOUT_MS);
    assert_eq!(config.max_rules(), SmtConfig::MAX_RULES);
    assert_eq!(config.max_symbols(), SmtConfig::MAX_SYMBOLS);
    assert_eq!(config.max_variables(), SmtConfig::MAX_VARIABLES);
    assert_eq!(config.max_term_nodes(), SmtConfig::MAX_TERM_NODES);
    assert_eq!(config.max_assertions(), SmtConfig::MAX_ASSERTIONS);

    let explicit = SmtConfig::new(SmtConfig::MAX_TIMEOUT_MS).expect("ceiling timeout is valid");
    assert_eq!(config, explicit);
}

#[test]
fn config_rejects_zero_and_above_ceiling_values() {
    invalid_limit(
        SmtConfig::new(0),
        "smt timeout ms",
        SmtConfig::MAX_TIMEOUT_MS as usize,
    );
    invalid_limit(
        SmtConfig::new(SmtConfig::MAX_TIMEOUT_MS + 1),
        "smt timeout ms",
        SmtConfig::MAX_TIMEOUT_MS as usize,
    );

    let base = SmtConfig::default();
    invalid_limit(base.with_rules(0), "smt rules", SmtConfig::MAX_RULES);
    invalid_limit(
        base.with_rules(SmtConfig::MAX_RULES + 1),
        "smt rules",
        SmtConfig::MAX_RULES,
    );
    invalid_limit(base.with_symbols(0), "smt symbols", SmtConfig::MAX_SYMBOLS);
    invalid_limit(
        base.with_symbols(SmtConfig::MAX_SYMBOLS + 1),
        "smt symbols",
        SmtConfig::MAX_SYMBOLS,
    );
    invalid_limit(
        base.with_variables(0),
        "smt variables",
        SmtConfig::MAX_VARIABLES,
    );
    invalid_limit(
        base.with_variables(SmtConfig::MAX_VARIABLES + 1),
        "smt variables",
        SmtConfig::MAX_VARIABLES,
    );
    invalid_limit(
        base.with_term_nodes(0),
        "smt term nodes",
        SmtConfig::MAX_TERM_NODES,
    );
    invalid_limit(
        base.with_term_nodes(SmtConfig::MAX_TERM_NODES + 1),
        "smt term nodes",
        SmtConfig::MAX_TERM_NODES,
    );
    invalid_limit(
        base.with_assertions(0),
        "smt assertions",
        SmtConfig::MAX_ASSERTIONS,
    );
    invalid_limit(
        base.with_assertions(SmtConfig::MAX_ASSERTIONS + 1),
        "smt assertions",
        SmtConfig::MAX_ASSERTIONS,
    );
}

#[test]
fn config_builders_tighten_but_never_raise() {
    let config = SmtConfig::new(1_000)
        .expect("positive timeout")
        .with_rules(2)
        .expect("tightened rules")
        .with_symbols(3)
        .expect("tightened symbols")
        .with_variables(4)
        .expect("tightened variables")
        .with_term_nodes(5)
        .expect("tightened term nodes")
        .with_assertions(6)
        .expect("tightened assertions");

    assert_eq!(config.timeout_ms(), 1_000);
    assert_eq!(config.max_rules(), 2);
    assert_eq!(config.max_symbols(), 3);
    assert_eq!(config.max_variables(), 4);
    assert_eq!(config.max_term_nodes(), 5);
    assert_eq!(config.max_assertions(), 6);

    // Tightening is monotone: a later builder cannot raise an earlier one.
    let rules_first = SmtConfig::default()
        .with_rules(1)
        .expect("tightened rules")
        .with_symbols(1)
        .expect("tightened symbols");
    assert_eq!(rules_first.max_rules(), 1);
    assert_eq!(rules_first.max_symbols(), 1);
}

#[test]
fn repeated_builders_cannot_raise_the_same_field() {
    invalid_limit(
        SmtConfig::default()
            .with_rules(1)
            .and_then(|config| config.with_rules(2)),
        "smt rules",
        1,
    );
    invalid_limit(
        SmtConfig::default()
            .with_term_nodes(4)
            .and_then(|config| config.with_term_nodes(8)),
        "smt term nodes",
        4,
    );
}

#[test]
fn resource_meter_charges_work_and_reports_typed_exhaustion() {
    let config = SmtConfig::default()
        .with_rules(1)
        .expect("one rule")
        .with_symbols(1)
        .expect("one symbol")
        .with_variables(1)
        .expect("one variable")
        .with_term_nodes(2)
        .expect("two nodes")
        .with_assertions(1)
        .expect("one assertion");
    let mut resources = SmtResources::new(&config);

    resources.record_rule().expect("first rule");
    limit_exceeded(resources.record_rule(), "smt rules", 1);
    resources.record_symbol().expect("first symbol");
    limit_exceeded(resources.record_symbol(), "smt symbols", 1);
    resources.record_variable().expect("first variable");
    limit_exceeded(resources.record_variable(), "smt variables", 1);
    resources.record_assertion().expect("first assertion");
    limit_exceeded(resources.record_assertion(), "smt assertions", 1);
    resources.record_term_node().expect("first node");
    resources.record_term_node().expect("second node");
    limit_exceeded(resources.record_term_node(), "smt term nodes", 2);

    assert_eq!(resources.rules(), 1);
    assert_eq!(resources.symbols(), 1);
    assert_eq!(resources.variables(), 1);
    assert_eq!(resources.assertions(), 1);
    assert_eq!(resources.term_nodes(), 2);

    // A rejected charge leaves the counter untouched.
    assert_eq!(resources.term_nodes(), 2);
}

#[test]
fn solver_profile_is_fixed_and_versioned() {
    assert_eq!(SolverProfile::ID, "amari.smt.profile/v11");
    assert_eq!(SolverProfile::TACTIC, "smt");
    assert_eq!(SolverProfile::RANDOM_SEED, 0);
    assert_eq!(
        [
            SolverProfile::AUTO_CONFIG,
            SolverProfile::MBQI,
            SolverProfile::EMATCHING,
        ],
        [false, true, true]
    );
    assert_eq!(
        SolverProfile::PARAMETERS,
        [
            "auto_config",
            "timeout",
            "random_seed",
            "smt.mbqi",
            "smt.ematching"
        ]
    );
    assert_eq!(SolverProfile::z3_version(), z3::full_version());
    assert!(SolverProfile::z3_version().starts_with("4."));
}

#[test]
fn profile_digest_binds_the_effective_timeout() {
    let one = SolverProfile::digest(1_000);
    let same = SolverProfile::digest(1_000);
    let other = SolverProfile::digest(2_000);

    assert_eq!(one, same);
    assert_ne!(one, other);
    assert_ne!(one.as_bytes(), other.as_bytes());

    // The profile frame cannot collide with the configuration frame for
    // the same effective timeout.
    let config = SmtConfig::new(1_000).expect("positive timeout");
    assert_ne!(one, config.digest());
}

// ---- U2: signature admission and digest ----

fn ranked(name: &str, arity: usize) -> RankedSymbol {
    RankedSymbol::new(name, arity)
}

fn signature(entries: &[(&str, usize)]) -> Signature {
    let symbols = entries
        .iter()
        .map(|(name, arity)| ranked(name, *arity))
        .collect();
    Signature::new(symbols).expect("valid signature")
}

#[test]
fn empty_signature_is_rejected() {
    assert_eq!(Signature::new(Vec::new()), Err(SmtError::EmptySignature));
}

#[test]
fn duplicate_symbols_are_rejected() {
    let error = Signature::new(vec![ranked("f", 1), ranked("f", 1), ranked("g", 1)]);
    assert_eq!(error, Err(SmtError::DuplicateSymbol { ordinal: 1 }));
}

#[test]
fn rank_conflict_reports_a_bounded_ordinal() {
    // Canonical order puts `f/1` before `f/2`, so the rank conflict is
    // reported at the later canonical ordinal regardless of input order.
    let error = Signature::new(vec![ranked("f", 2), ranked("f", 1)]);
    assert_eq!(
        error,
        Err(SmtError::RankConflict {
            ordinal: 1,
            arity: 2,
            declared: 1,
        })
    );
}

#[test]
fn rank_above_the_hard_ceiling_is_rejected() {
    let error = Signature::new(vec![ranked("a", 0), ranked("f", Signature::MAX_RANK + 1)]);
    assert_eq!(
        error,
        Err(SmtError::RankTooLarge {
            ordinal: 1,
            arity: Signature::MAX_RANK + 1,
        })
    );
}

#[test]
fn symbol_ceiling_is_enforced() {
    let oversized: Vec<RankedSymbol> = (0..=Signature::MAX_SYMBOLS)
        .map(|index| ranked(&format!("s{index}"), 0))
        .collect();
    assert_eq!(
        Signature::new(oversized),
        Err(SmtError::InvalidLimit {
            resource: "smt symbols",
            value: Signature::MAX_SYMBOLS + 1,
            ceiling: Signature::MAX_SYMBOLS,
        })
    );
}

#[test]
fn signature_digest_is_declaration_order_independent() {
    let forward = signature(&[("a", 0), ("f", 1), ("g", 2)]);
    let reversed = signature(&[("g", 2), ("f", 1), ("a", 0)]);
    assert_eq!(forward, reversed);
    assert_eq!(forward.digest(), reversed.digest());
    assert_eq!(forward.symbols(), reversed.symbols());
    assert_eq!(
        forward
            .symbols()
            .iter()
            .map(|symbol| (symbol.name(), symbol.arity()))
            .collect::<Vec<_>>(),
        [("a", 0), ("f", 1), ("g", 2)]
    );
    assert_eq!(forward.symbol_count(), 3);
    assert_eq!(forward.arity_of("g"), Some(2));
    assert_eq!(forward.arity_of("h"), None);
    assert_eq!(forward.ordinal_of("f", 1), Some(1));
    assert_eq!(forward.ordinal_of("f", 2), None);
}

#[test]
fn signature_digest_separates_distinct_ranked_symbols() {
    let one = signature(&[("f", 1)]);
    let same = signature(&[("f", 1)]);
    let other_rank = signature(&[("f", 2)]);
    let other_name = signature(&[("g", 1)]);
    assert_eq!(one.digest(), same.digest());
    assert_ne!(one.digest(), other_rank.digest());
    assert_ne!(one.digest(), other_name.digest());
}

// ---- U3: content-addressed names and the pure encoding IR ----

fn sym(name: &str, args: &[Term]) -> Term {
    Term::sym(name, args.iter().cloned())
}

fn var(name: &str) -> Term {
    Term::var(name)
}

fn checked_rule(lhs: Term, rhs: Term) -> Rule {
    Rule::new(lhs, rhs).expect("checked rule")
}

fn meter() -> SmtResources {
    SmtResources::new(&SmtConfig::default())
}

#[test]
fn function_names_are_content_addressed_and_injective() {
    assert_eq!(
        function_name(&ranked("f", 1)),
        function_name(&ranked("f", 1))
    );
    assert_ne!(
        function_name(&ranked("f", 1)),
        function_name(&ranked("f", 2))
    );
    assert_ne!(
        function_name(&ranked("f", 0)),
        function_name(&ranked("f", 1))
    );
    assert_ne!(
        function_name(&ranked("f", 1)),
        function_name(&ranked("g", 1))
    );

    // The name of a ranked symbol is independent of the signature it is
    // declared in, and of that signature's declaration order.
    let forward = signature(&[("f", 1), ("g", 1)]);
    let reversed = signature(&[("g", 1), ("f", 1)]);
    for declared in [&forward, &reversed] {
        let symbol = declared
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == "f")
            .expect("f is declared");
        assert_eq!(function_name(symbol), function_name(&ranked("f", 1)));
    }

    let name = function_name(&ranked("f", 1));
    assert!(name.as_str().starts_with("f_"));
    assert_eq!(name.as_str().len(), 2 + 64);
    assert!(name.as_str().split_at(2).1.bytes().all(|byte| {
        byte.is_ascii_digit() || (byte.is_ascii_lowercase() && byte.is_ascii_hexdigit())
    }));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn function_names_encode_the_full_rank_without_truncation() {
    let upper = u32::MAX as usize;
    assert_ne!(
        function_name(&ranked("f", upper)),
        function_name(&ranked("f", upper + 1)),
        "arities above u32::MAX must not alias on 64-bit"
    );
}

#[test]
fn signature_rejects_oversized_identifiers_before_sorting_or_hashing() {
    let error = Signature::new(vec![ranked(&"N".repeat(257), 0)])
        .expect_err("a 257-byte identifier exceeds the 256-byte ceiling");
    assert!(
        format!("{error:?}").contains("Identifier"),
        "unexpected rejection: {error:?}"
    );
}

#[test]
fn checked_function_name_admits_identifier_and_rank() {
    assert_eq!(
        function_name_checked(&ranked("f", 1)).expect("admitted"),
        function_name(&ranked("f", 1))
    );
    assert!(matches!(
        function_name_checked(&ranked(&"N".repeat(257), 0)),
        Err(SmtError::IdentifierTooLong {
            value: 257,
            limit: 256,
            ..
        })
    ));
    assert!(matches!(
        function_name_checked(&ranked("f", Signature::MAX_RANK + 1)),
        Err(SmtError::RankTooLarge { ordinal: 0, .. })
    ));
}

#[test]
fn query_rejects_oversized_identifier_before_lookup_or_hashing() {
    let solver = solver(&[("f", 1), ("a", 0)], Vec::new(), SmtConfig::default());
    let oversized = Term::constant("N".repeat(257));
    let error = solver
        .check_equivalence(&oversized, &sym("a", &[]))
        .expect_err("identifier admission precedes declaration lookup and naming");
    assert!(
        format!("{error:?}").contains("Identifier"),
        "unexpected rejection: {error:?}"
    );
}

#[test]
fn names_never_carry_caller_text() {
    let hostile = ranked("f(\"evil\") \u{03bb}", 0);
    let name = function_name(&hostile);
    assert!(!name.as_str().contains("evil"));
    assert!(is_canonical_name(name.as_str()));

    let hostile_signature = signature(&[("f(\"evil\")", 0)]);
    let sort = term_sort_name(&hostile_signature);
    assert!(!sort.as_str().contains("evil"));
    assert!(is_canonical_identifier(sort.as_str()));

    for index in [0, 7, 511] {
        let free = free_variable_name(index);
        let bound = bound_variable_name(index);
        assert_eq!(free.as_str(), format!("v{index}"));
        assert_eq!(bound.as_str(), format!("b{index}"));
        assert!(is_canonical_name(free.as_str()));
        assert!(is_canonical_name(bound.as_str()));
        assert!(!free.as_str().contains("evil"));
        assert!(!bound.as_str().contains("evil"));
    }
}

fn is_canonical_name(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Sort names carry a single uppercase `T` tag in front of the digest.
fn is_canonical_identifier(text: &str) -> bool {
    match text.as_bytes().split_first() {
        Some((first, rest)) => {
            first.is_ascii_alphabetic()
                && rest
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
        }
        None => false,
    }
}

#[test]
fn term_sort_name_depends_only_on_signature_content() {
    let forward = signature(&[("f", 1), ("g", 2)]);
    let reversed = signature(&[("g", 2), ("f", 1)]);
    let different = signature(&[("f", 1)]);

    let name = term_sort_name(&forward);
    assert_eq!(name, term_sort_name(&reversed));
    assert_ne!(name, term_sort_name(&different));
    assert!(name.as_str().starts_with("T_"));
    assert_eq!(name.as_str().len(), 2 + 64);
    assert!(is_canonical_identifier(name.as_str()));
}

#[test]
fn free_variables_are_alpha_canonical_and_positional() {
    let sig = signature(&[("f", 2)]);
    let mut first_resources = meter();
    let first = encode_query(
        &sig,
        &sym("f", &[var("x"), var("y")]),
        &sym("f", &[var("u"), var("v")]),
        &mut first_resources,
    )
    .expect("first query");

    let mut renamed_resources = meter();
    let renamed = encode_query(
        &sig,
        &sym("f", &[var("a"), var("b")]),
        &sym("f", &[var("c"), var("d")]),
        &mut renamed_resources,
    )
    .expect("renamed query");

    assert_eq!(first.free_variables().len(), 4);
    assert_eq!(first.free_variables().len(), renamed.free_variables().len());
    assert_eq!(
        first.lhs().variable_indices(),
        renamed.lhs().variable_indices()
    );
    assert_eq!(
        first.rhs().variable_indices(),
        renamed.rhs().variable_indices()
    );
    assert_eq!(first.lhs().variable_indices(), vec![0, 1]);
    assert_eq!(first.rhs().variable_indices(), vec![2, 3]);

    // The namespace records the caller's names, in first structural
    // occurrence order, only so `index_of` can answer for callers.
    let names: Vec<&str> = first
        .free_variables()
        .names()
        .iter()
        .map(Variable::as_str)
        .collect();
    assert_eq!(names, ["x", "y", "u", "v"]);
    assert_eq!(
        first.free_variables().index_of(&Variable::new("x")),
        Some(0)
    );
    assert_eq!(
        first.free_variables().index_of(&Variable::new("y")),
        Some(1)
    );
    assert_eq!(
        first.free_variables().index_of(&Variable::new("u")),
        Some(2)
    );
    assert_eq!(
        first.free_variables().index_of(&Variable::new("v")),
        Some(3)
    );
    assert_eq!(first.free_variables().index_of(&Variable::new("z")), None);
    assert!(!first.free_variables().is_empty());
}

#[test]
fn repeated_variables_share_one_declaration() {
    let sig = signature(&[("f", 2)]);
    let repeated = sym("f", &[var("x"), var("x")]);
    let mut resources = meter();
    let encoded = encode_query(&sig, &repeated, &repeated, &mut resources).expect("query");

    assert_eq!(encoded.free_variables().len(), 1);
    assert_eq!(encoded.lhs().variable_indices(), vec![0, 0]);
    assert_eq!(encoded.rhs().variable_indices(), vec![0, 0]);
    assert_eq!(resources.variables(), 1);
}

#[test]
fn nested_terms_keep_full_depth_and_preorder_ordinals() {
    let sig = signature(&[("a", 0), ("f", 1), ("g", 1), ("h", 1)]);
    let nested = sym("h", &[sym("g", &[sym("f", &[sym("a", &[])])])]);
    let mut resources = meter();
    let encoded = encode_query(&sig, &nested, &sym("a", &[]), &mut resources).expect("query");

    assert_eq!(encoded.lhs().node_count(), 4);
    assert_eq!(encoded.lhs().depth(), 4);
    assert_eq!(encoded.rhs().node_count(), 1);
    assert_eq!(encoded.rhs().depth(), 1);
    assert_eq!(encoded.node_count(), 5);
    assert_eq!(resources.term_nodes(), 5);

    let expected: Vec<usize> = [("h", 1), ("g", 1), ("f", 1), ("a", 0)]
        .iter()
        .map(|(name, arity)| sig.ordinal_of(name, *arity).expect("declared symbol"))
        .collect();
    assert_eq!(encoded.lhs().symbol_ordinals(), expected);
    assert!(encoded.lhs().variable_indices().is_empty());
}

#[test]
fn rule_variables_are_bound_and_never_free() {
    let sig = signature(&[("f", 1), ("g", 1)]);
    let rule = checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]));
    let mut resources = meter();
    let encoded = encode_rule(&sig, &rule, &mut resources).expect("rule");

    assert_eq!(encoded.bound_variables().len(), 1);
    assert_eq!(encoded.bound_variables().names(), [Variable::new("x")]);
    assert_eq!(encoded.lhs().variable_indices(), vec![0]);
    assert_eq!(encoded.rhs().variable_indices(), vec![0]);

    assert_ne!(
        free_variable_name(0).as_str(),
        bound_variable_name(0).as_str()
    );
    assert_eq!(free_variable_name(0).as_str(), "v0");
    assert_eq!(bound_variable_name(0).as_str(), "b0");

    // Every rule gets a fresh bound namespace: identities never leak
    // between axioms.
    let second = checked_rule(sym("f", &[var("z")]), sym("g", &[var("z")]));
    let encoded_second = encode_rule(&sig, &second, &mut resources).expect("second rule");
    assert_eq!(
        encoded_second.bound_variables().names(),
        [Variable::new("z")]
    );
    assert_eq!(encoded_second.lhs().variable_indices(), vec![0]);
}

#[test]
fn undeclared_symbol_is_rejected_before_encoding_completes() {
    let sig = signature(&[("f", 1)]);
    let mut resources = meter();
    let error = encode_query(
        &sig,
        &sym("f", &[sym("h", &[var("x")])]),
        &var("x"),
        &mut resources,
    );
    assert_eq!(error, Err(SmtError::UndeclaredSymbol { node: 1, arity: 1 }));
}

#[test]
fn arity_mismatch_is_rejected() {
    let sig = signature(&[("f", 1)]);
    let mut resources = meter();
    let error = encode_query(
        &sig,
        &sym("f", &[var("x"), var("y")]),
        &var("x"),
        &mut resources,
    );
    assert_eq!(
        error,
        Err(SmtError::ArityMismatch {
            node: 0,
            declared: 1,
            found: 2,
        })
    );
}

#[test]
fn term_depth_ceiling_is_enforced() {
    let sig = signature(&[("f", 1)]);
    let mut deep = var("x");
    for _ in 0..MAX_TERM_DEPTH {
        deep = sym("f", &[deep]);
    }
    let mut resources = meter();
    let error = encode_query(&sig, &deep, &var("x"), &mut resources);
    assert_eq!(
        error,
        Err(SmtError::LimitExceeded {
            resource: "smt term depth",
            limit: MAX_TERM_DEPTH,
        })
    );

    // Depth exactly at the ceiling still encodes.
    let mut at_ceiling = var("x");
    for _ in 0..(MAX_TERM_DEPTH - 1) {
        at_ceiling = sym("f", &[at_ceiling]);
    }
    let mut resources = meter();
    let encoded = encode_query(&sig, &at_ceiling, &var("x"), &mut resources)
        .expect("depth at the ceiling encodes");
    assert_eq!(encoded.lhs().depth(), MAX_TERM_DEPTH);
}

#[test]
fn node_budget_is_enforced() {
    let sig = signature(&[("f", 1)]);
    let config = SmtConfig::default()
        .with_term_nodes(8)
        .expect("tightened term nodes");
    let mut resources = SmtResources::new(&config);
    let mut nine_nodes = var("x");
    for _ in 0..8 {
        nine_nodes = sym("f", &[nine_nodes]);
    }
    let error = encode_query(&sig, &nine_nodes, &var("x"), &mut resources);
    assert_eq!(
        error,
        Err(SmtError::LimitExceeded {
            resource: "smt term nodes",
            limit: 8,
        })
    );
    // Nine LHS nodes plus the mandatory RHS root exceed eight. Reserving
    // that RHS root rejects before the eighth LHS node is inspected.
    assert_eq!(resources.term_nodes(), 7);
}

#[test]
fn pending_children_are_rejected_before_naming_or_queue_allocation() {
    let signature = signature(&[("f", 1), ("g", 0)]);
    let config = SmtConfig::default()
        .with_term_nodes(1)
        .expect("one-node budget");
    let mut resources = SmtResources::new(&config);
    let lhs = sym("f", &[sym("g", &[])]);
    let rhs = var("x");
    // Warm up any one-time test-runtime initialization outside the measured
    // region; the second call performs the same admission under a fresh meter.
    let mut warmup = SmtResources::new(&config);
    let _ = encode_query(&signature, &lhs, &rhs, &mut warmup);
    let (bytes, outcome) = measure_bytes(|| encode_query(&signature, &lhs, &rhs, &mut resources));
    limit_exceeded(outcome, "smt term nodes", 1);
    assert_eq!(
        bytes, 0,
        "the pending child must be rejected before symbol hashing or queue allocation"
    );
}

#[test]
fn internal_branch_accounts_for_already_pending_siblings() {
    let signature = signature(&[("f", 2), ("g", 1), ("a", 0), ("b", 0), ("x", 0)]);
    let config = SmtConfig::default()
        .with_term_nodes(4)
        .expect("four-node budget");
    // The pending sibling b and mandatory RHS root make the missing child
    // unaffordable. If pending siblings were ignored, inspection would instead
    // report the undeclared child.
    let lhs = sym("f", &[sym("g", &[sym("missing", &[])]), sym("b", &[])]);
    let rhs = var("x");
    let mut resources = SmtResources::new(&config);
    let (bytes, outcome) = measure_bytes(|| encode_query(&signature, &lhs, &rhs, &mut resources));
    limit_exceeded(outcome, "smt term nodes", 4);
    assert!(
        bytes < 192,
        "the pending sibling consumes the last slot before g is named or queued: {bytes} bytes"
    );
}

#[test]
fn invalid_rhs_does_not_materialize_left_side_names() {
    let signature = signature(&[("f", 1), ("a", 0)]);
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[]);
    let mut resources = SmtResources::new(&SmtConfig::default());
    let (bytes, outcome) = measure_bytes(|| encode_query(&signature, &lhs, &rhs, &mut resources));
    assert!(matches!(
        outcome,
        Err(SmtError::UndeclaredSymbol { node: 0, arity: 0 })
    ));
    assert!(
        bytes < 192,
        "only bounded validation scratch is allowed before the RHS is admitted: {bytes} bytes"
    );
}

#[test]
fn count_rejection_cleanup_does_not_duplicate_breadth() {
    let rules = (0..100_000)
        .map(|_| checked_rule(sym("a", &[]), sym("a", &[])))
        .collect();
    let (bytes, outcome) = measure_bytes(|| {
        Z3RewriteSolver::new(signature(&[("a", 0)]), system(rules), SmtConfig::default())
    });
    limit_exceeded(outcome, "smt assertions", SmtConfig::MAX_ASSERTIONS);
    assert!(
        bytes < 4_096,
        "count rejection must consume rules one at a time: {bytes} bytes"
    );
}

#[test]
fn mandatory_rhs_root_is_reserved_before_lhs_scheduling() {
    let signature = signature(&[("f", 1), ("a", 0)]);
    let config = SmtConfig::default()
        .with_term_nodes(2)
        .expect("two-node budget");
    let lhs = sym("f", &[sym("g", &[])]);
    let rhs = sym("a", &[]);
    let mut resources = SmtResources::new(&config);
    let (bytes, outcome) = measure_bytes(|| encode_query(&signature, &lhs, &rhs, &mut resources));
    limit_exceeded(outcome, "smt term nodes", 2);
    assert!(
        bytes < 192,
        "the mandatory RHS root makes g unaffordable before inspection: {bytes} bytes"
    );
}

#[test]
fn variable_ceiling_is_enforced() {
    let sig = signature(&[("f", 3)]);
    let config = SmtConfig::default()
        .with_variables(2)
        .expect("tightened variables");
    let mut resources = SmtResources::new(&config);
    let error = encode_query(
        &sig,
        &sym("f", &[var("a"), var("b"), var("c")]),
        &var("a"),
        &mut resources,
    );
    assert_eq!(
        error,
        Err(SmtError::LimitExceeded {
            resource: "smt variables",
            limit: 2,
        })
    );
}

// ---- U4: certificate identity and hashes ----

fn system(rules: Vec<Rule>) -> TermSystem {
    TermSystem::new(rules)
}

#[test]
fn system_hash_is_alpha_invariant_and_order_sensitive() {
    let sig = signature(&[("f", 1), ("g", 1)]);
    let forward = system(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
    ]);
    let renamed = system(vec![
        checked_rule(sym("f", &[var("y")]), sym("g", &[var("y")])),
        checked_rule(sym("g", &[var("z")]), sym("f", &[var("z")])),
    ]);
    let swapped = system(vec![
        checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
    ]);

    // Rule-variable renaming is invisible: only the axiom's structure is
    // hashed.
    assert_eq!(system_hash(&sig, &forward), system_hash(&sig, &renamed));
    // Rule order is not: the system hash binds the axiom sequence.
    assert_ne!(system_hash(&sig, &forward), system_hash(&sig, &swapped));

    // The signature is part of the system identity.
    let wider = system(vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
    ]);
    let other_signature = signature(&[("f", 1), ("g", 1), ("h", 0)]);
    assert_ne!(
        system_hash(&sig, &wider),
        system_hash(&other_signature, &wider)
    );
}

#[test]
fn query_hash_is_alpha_invariant_and_order_sensitive() {
    let lhs = sym("f", &[var("x")]);
    let rhs = sym("g", &[var("x")]);
    let renamed_lhs = sym("f", &[var("y")]);
    let renamed_rhs = sym("g", &[var("y")]);

    assert_ne!(query_hash(&lhs, &rhs), query_hash(&rhs, &lhs));
    assert_eq!(
        query_hash(&lhs, &rhs),
        query_hash(&renamed_lhs, &renamed_rhs)
    );
    assert_ne!(query_hash(&lhs, &rhs), query_hash(&lhs, &renamed_rhs));
}

// ---- U5: solver, outcome mapping, sanitization, certificate identity ----

fn solver(entries: &[(&str, usize)], rules: Vec<Rule>, config: SmtConfig) -> Z3RewriteSolver {
    Z3RewriteSolver::initialize().expect("initialize Amari-owned Z3 globals");
    Z3RewriteSolver::new(signature(entries), system(rules), config).expect("valid solver")
}

#[test]
fn reflexive_equality_is_proved_with_no_axioms() {
    let solver = solver(&[("f", 1), ("a", 0)], Vec::new(), SmtConfig::default());
    let term = sym("f", &[sym("a", &[])]);
    let certificate = solver.check_equivalence(&term, &term).expect("certificate");

    assert_eq!(certificate.evidence(), &EquivalenceEvidence::Proved);
    assert!(certificate.proves_equivalence());
    assert_eq!(certificate.resources().rules, 0);
    assert_eq!(certificate.resources().assertions, 1);
    assert_eq!(certificate.resources().free_variables, 0);
    assert_eq!(certificate.resources().term_nodes, 4);
}

#[test]
fn universal_rule_axiom_proves_a_rewrite_instance() {
    let rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let solver = solver(&[("f", 1), ("g", 1), ("a", 0)], rules, SmtConfig::default());
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[sym("a", &[])]);
    let certificate = solver.check_equivalence(&lhs, &rhs).expect("certificate");

    assert_eq!(certificate.evidence(), &EquivalenceEvidence::Proved);
    assert!(certificate.proves_equivalence());
    assert_eq!(certificate.resources().rules, 1);
    assert_eq!(certificate.resources().assertions, 2);
}

#[test]
fn axioms_do_not_prove_unrelated_instances() {
    let rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let solver = solver(
        &[("f", 1), ("g", 1), ("a", 0), ("b", 0)],
        rules,
        SmtConfig::default(),
    );
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[sym("b", &[])]);
    let certificate = solver.check_equivalence(&lhs, &rhs).expect("certificate");

    assert!(matches!(
        certificate.evidence(),
        EquivalenceEvidence::Refuted(_)
    ));
    assert!(!certificate.proves_equivalence());
}

#[test]
fn bound_rule_variables_never_capture_free_variables() {
    // If axiom-bound `b0` and free `v0` shared a name, this instance would
    // be wrongly proved: the axiom instantiates to `f(a) = a`.
    let rules = vec![checked_rule(sym("f", &[var("x")]), var("x"))];
    let solver = solver(&[("f", 1), ("a", 0), ("b", 0)], rules, SmtConfig::default());
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("b", &[]);
    let certificate = solver.check_equivalence(&lhs, &rhs).expect("certificate");

    assert!(matches!(
        certificate.evidence(),
        EquivalenceEvidence::Refuted(_)
    ));
    assert!(!certificate.proves_equivalence());
}

#[test]
fn live_free_variables_are_capture_free_and_checked() {
    assert_ne!(free_variable_name(0), bound_variable_name(0));
    let rules = vec![checked_rule(sym("f", &[var("x")]), var("x"))];
    let solver = solver(&[("f", 1)], rules, SmtConfig::default());
    let proved = solver
        .check_equivalence(&sym("f", &[var("y")]), &var("y"))
        .expect("the universal axiom proves its free-variable instance");
    assert_eq!(proved.evidence(), &EquivalenceEvidence::Proved);
    let refuted = solver
        .check_equivalence(&sym("f", &[var("y")]), &var("z"))
        .expect("distinct free variables remain distinct obligations");
    assert!(matches!(
        refuted.evidence(),
        EquivalenceEvidence::Refuted(_)
    ));
}

#[test]
fn disequality_is_refuted_with_a_sanitized_summary() {
    let solver = solver(&[("f", 1)], Vec::new(), SmtConfig::default());
    let lhs = var("a");
    let rhs = var("b");
    let certificate = solver.check_equivalence(&lhs, &rhs).expect("certificate");

    match certificate.evidence() {
        EquivalenceEvidence::Refuted(summary) => {
            assert_eq!(summary.free_variables(), 2);
            assert_eq!(summary.distinct_classes(), 2);
        }
        other => panic!("expected a refutation, got {other:?}"),
    }
    assert!(!certificate.proves_equivalence());
    assert_eq!(certificate.resources().free_variables, 2);
    assert_eq!(certificate.resources().assertions, 1);
}

#[test]
fn refutation_evidence_carries_no_raw_solver_text() {
    let solver = solver(
        &[("f", 1), ("a", 0), ("b", 0)],
        Vec::new(),
        SmtConfig::default(),
    );
    let certificate = solver
        .check_equivalence(&sym("f", &[sym("a", &[])]), &sym("f", &[sym("b", &[])]))
        .expect("certificate");
    assert!(!certificate.proves_equivalence());

    let rendered = format!("{certificate:?}");
    for forbidden in ["define-fun", "declare-fun", "check-sat", "\n"] {
        assert!(
            !rendered.contains(forbidden),
            "certificate debug output leaked {forbidden}: {rendered}"
        );
    }
}

#[test]
fn unknown_timeout_is_never_a_proof() {
    // Distinct constants keep the axioms native-distinct rather than
    // alpha-normalizing to one equation.
    let mut rules = Vec::new();
    for index in 0..250u32 {
        let variable = var(&format!("x{index}"));
        let mut body = vec![sym(&format!("c{index}"), &[])];
        body.extend(core::iter::repeat_n(variable, 7));
        let lhs = sym("g", &[sym("f", &body)]);
        let rhs = sym("f", &body);
        rules.push(Rule::new(lhs, rhs).expect("checked rule"));
    }

    // A full 8-ary depth-5 tree with 32_768 leaves drawn from 250
    // constants. The varied leaf tuples avoid hash-consing the native
    // obligation into one leaf or a handful of shared subterms.
    let mut level: Vec<Term> = (0..32_768u32)
        .map(|index| sym(&format!("c{}", index % 250), &[]))
        .collect();
    while level.len() > 1 {
        let mut nodes = level.into_iter();
        let mut parents = Vec::new();
        while let Some(first) = nodes.next() {
            let mut children = vec![first];
            children.extend(nodes.by_ref().take(7));
            parents.push(Term::sym("f", children));
        }
        level = parents;
    }
    let oversized = level.pop().expect("one complete tree");

    let config = SmtConfig::new(1)
        .expect("1 ms")
        .with_rules(256)
        .expect("tightened rules");
    let mut declarations = vec![
        ("f".to_string(), 8),
        ("g".to_string(), 1),
        ("b".to_string(), 0),
    ];
    declarations.extend((0..250u32).map(|index| (format!("c{index}"), 0)));
    let declarations: Vec<(&str, usize)> = declarations
        .iter()
        .map(|(name, arity)| (name.as_str(), *arity))
        .collect();
    let solver = solver(&declarations, rules, config);
    let certificate = solver
        .check_equivalence(&oversized, &var("b"))
        .expect("certificate");

    match *certificate.evidence() {
        EquivalenceEvidence::Unknown(reason) => {
            assert_eq!(reason, UnknownReason::Timeout);
            assert!(!certificate.proves_equivalence());
        }
        other => panic!("the frozen 1 ms profile decided the obligation: {other:?}"),
    }
}

#[test]
fn unknown_reason_mapping_is_exhaustive_and_sanitized() {
    assert_eq!(classify_unknown_reason(None), UnknownReason::Incomplete);
    for reason in [
        "timeout",
        "Timeout",
        "canceled",
        "cancelled",
        "max. resource limit exceeded",
        "resource limit",
    ] {
        assert_eq!(
            classify_unknown_reason(Some(reason)),
            UnknownReason::Timeout,
            "expected {reason} to map to a timeout"
        );
    }
    for reason in ["incomplete quantifiers", "", "smt tactic failed"] {
        assert_eq!(
            classify_unknown_reason(Some(reason)),
            UnknownReason::Incomplete,
            "expected {reason} to map to incompleteness"
        );
    }
}

#[test]
fn certificate_binds_tactic_profile_and_z3_version() {
    let config = SmtConfig::default();
    let solver = solver(&[("f", 1), ("a", 0)], Vec::new(), config);
    let term = sym("f", &[sym("a", &[])]);
    let certificate = solver.check_equivalence(&term, &term).expect("certificate");

    assert_eq!(certificate.solver().tactic, SolverProfile::TACTIC);
    assert_eq!(certificate.solver().profile, SolverProfile::ID);
    assert_eq!(certificate.solver().z3_version, SolverProfile::z3_version());
    assert_eq!(
        certificate.profile_hash(),
        SolverProfile::digest(config.timeout_ms())
    );
    assert_eq!(certificate.config_hash(), config.digest());
}

#[test]
fn certificate_digest_binds_every_identity() {
    let rules = || vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let base_signature = [("f", 1), ("g", 1), ("a", 0), ("b", 0)];
    let base = solver(&base_signature, rules(), SmtConfig::default());
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[sym("a", &[])]);
    let first = base.check_equivalence(&lhs, &rhs).expect("certificate");
    assert_eq!(first.evidence(), &EquivalenceEvidence::Proved);

    // A wider signature changes the signature identity, and therefore the
    // system identity too: the system digest binds the signature digest.
    let wider = solver(
        &[("f", 1), ("g", 1), ("a", 0), ("b", 0), ("c", 0)],
        rules(),
        SmtConfig::default(),
    );
    let wider_certificate = wider.check_equivalence(&lhs, &rhs).expect("certificate");
    assert_ne!(first.signature_hash(), wider_certificate.signature_hash());
    assert_ne!(first.system_hash(), wider_certificate.system_hash());
    assert_eq!(first.query_hash(), wider_certificate.query_hash());
    assert_eq!(first.config_hash(), wider_certificate.config_hash());
    assert_ne!(first.digest(), wider_certificate.digest());

    // An extra rule changes the system identity, and nothing else.
    let extra_rule = solver(
        &base_signature,
        vec![
            checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
            checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
        ],
        SmtConfig::default(),
    );
    let extra_certificate = extra_rule
        .check_equivalence(&lhs, &rhs)
        .expect("certificate");
    assert_ne!(first.system_hash(), extra_certificate.system_hash());
    assert_eq!(first.signature_hash(), extra_certificate.signature_hash());
    assert_eq!(first.query_hash(), extra_certificate.query_hash());

    // A different query changes only the query identity.
    let other_query = base
        .check_equivalence(&lhs, &sym("f", &[sym("b", &[])]))
        .expect("certificate");
    assert_ne!(first.query_hash(), other_query.query_hash());
    assert_eq!(first.system_hash(), other_query.system_hash());
    assert!(!other_query.proves_equivalence());

    // A different timeout changes the configuration and profile identities.
    let slower_config = SmtConfig::new(5_000).expect("positive timeout");
    let slower = solver(&base_signature, rules(), slower_config);
    let slower_certificate = slower.check_equivalence(&lhs, &rhs).expect("certificate");
    assert_ne!(first.config_hash(), slower_certificate.config_hash());
    assert_ne!(first.profile_hash(), slower_certificate.profile_hash());
    assert_eq!(first.signature_hash(), slower_certificate.signature_hash());
    assert_ne!(first.digest(), slower_certificate.digest());
}

#[test]
fn certificate_digest_is_deterministic() {
    let rules = vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))];
    let base = solver(&[("f", 1), ("g", 1), ("a", 0)], rules, SmtConfig::default());
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[sym("a", &[])]);

    let first = base.check_equivalence(&lhs, &rhs).expect("certificate");
    let second = base.check_equivalence(&lhs, &rhs).expect("certificate");
    assert_eq!(first, second);
    assert_eq!(first.digest(), second.digest());
}

#[test]
fn unchecked_rule_rhs_variables_are_rejected() {
    let rule = Rule::new_unchecked(sym("a", &[]), var("x"));
    let error = Z3RewriteSolver::new(
        signature(&[("a", 0)]),
        system(vec![rule]),
        SmtConfig::default(),
    )
    .expect_err("forall x. a = x is not a checked rewrite axiom");
    assert!(
        format!("{error:?}").contains("Unbound"),
        "unexpected rejection: {error:?}"
    );
}

#[test]
fn deep_owned_rejection_cleanup_is_stack_safe() {
    let mut deep = sym("a", &[]);
    for _ in 0..1_000_000 {
        deep = Term::sym("f", [deep]);
    }
    let rule = Rule::new(deep, sym("a", &[])).expect("no RHS variables");
    let outcome = Z3RewriteSolver::new(
        signature(&[("f", 1), ("a", 0)]),
        system(vec![rule]),
        SmtConfig::default(),
    );
    limit_exceeded(outcome, "smt term depth", MAX_TERM_DEPTH);
}

#[test]
fn rule_traversal_uses_only_the_remaining_aggregate_node_allowance() {
    let rules = vec![
        checked_rule(sym("a", &[]), sym("a", &[])),
        checked_rule(sym("f", &[sym("g", &[])]), sym("a", &[])),
    ];
    let config = SmtConfig::default()
        .with_term_nodes(3)
        .expect("three-node aggregate budget");
    let outcome = Z3RewriteSolver::new(signature(&[("f", 1), ("a", 0)]), system(rules), config);
    limit_exceeded(outcome, "smt term nodes", 3);
}

#[test]
fn ambient_model_configuration_cannot_weaken_refutation_evidence() {
    let solver = solver(&[("f", 1)], Vec::new(), SmtConfig::default());
    let mut ambient = z3::Config::new();
    ambient.set_model_generation(false);
    let certificate =
        z3::with_z3_config(&ambient, || solver.check_equivalence(&var("x"), &var("y")))
            .expect("the solver isolates a model-enabled context");
    match certificate.evidence() {
        EquivalenceEvidence::Refuted(summary) => {
            assert_eq!(summary.free_variables(), 2);
            assert_eq!(
                summary.distinct_classes(),
                2,
                "a separating model cannot collapse x and y into one class"
            );
        }
        other => panic!("expected a refutation, got {other:?}"),
    }
}

#[test]
fn solver_construction_enforces_assertion_and_rule_ceilings() {
    let symbols = signature(&[("f", 1), ("g", 1)]);
    let rules = vec![
        checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")])),
        checked_rule(sym("g", &[var("x")]), sym("f", &[var("x")])),
    ];

    let assertion_ceiling = SmtConfig::default()
        .with_assertions(2)
        .expect("tightened assertions");
    assert_eq!(
        Z3RewriteSolver::new(symbols.clone(), system(rules.clone()), assertion_ceiling).err(),
        Some(SmtError::LimitExceeded {
            resource: "smt assertions",
            limit: 2,
        })
    );

    let rule_ceiling = SmtConfig::default().with_rules(1).expect("tightened rules");
    assert_eq!(
        Z3RewriteSolver::new(symbols, system(rules), rule_ceiling).err(),
        Some(SmtError::LimitExceeded {
            resource: "smt rules",
            limit: 1,
        })
    );
}

#[test]
fn solver_construction_rejects_rule_symbols_outside_the_signature() {
    let symbols = signature(&[("f", 1)]);
    let rules = vec![checked_rule(sym("f", &[var("x")]), sym("h", &[var("x")]))];
    assert_eq!(
        Z3RewriteSolver::new(symbols, system(rules), SmtConfig::default()).err(),
        Some(SmtError::UndeclaredSymbol { node: 0, arity: 1 })
    );
}

#[test]
fn smt_sources_never_spawn_a_process_or_fetch_a_solver() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("smt");
    let mut inspected = 0usize;
    for entry in std::fs::read_dir(&directory).expect("smt source directory") {
        let path = entry.expect("directory entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("readable smt source");
        for forbidden in [
            "std::process",
            "Command::new",
            "reqwest",
            "curl",
            "wget",
            "gh-release",
            "download",
            "LIBZ3_PATH",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} contains {forbidden}",
                path.display()
            );
        }
        inspected += 1;
    }
    assert!(
        inspected >= 6,
        "expected the six smt sources, inspected {inspected}"
    );
}

#[test]
fn rewrite_solver_trait_delegates_to_the_inherent_query() {
    let base = solver(
        &[("f", 1), ("g", 1), ("a", 0)],
        vec![checked_rule(sym("f", &[var("x")]), sym("g", &[var("x")]))],
        SmtConfig::default(),
    );
    let lhs = sym("f", &[sym("a", &[])]);
    let rhs = sym("g", &[sym("a", &[])]);

    let via_trait = RewriteSolver::prove_equivalent(&base, &lhs, &rhs).expect("trait certificate");
    let inherent = base
        .check_equivalence(&lhs, &rhs)
        .expect("inherent certificate");
    assert_eq!(via_trait, inherent);
    assert_eq!(via_trait.digest(), inherent.digest());
}
