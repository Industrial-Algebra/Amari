// SPDX-License-Identifier: MIT OR Apache-2.0
//! Allocation evidence for hybrid recall-lane admission (PR #386 round 1).

#![cfg(all(feature = "std", feature = "holographic-guidance"))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use amari_rewrite::holographic::{
    HolographicEncoder, HolographicError, RecallConfig, RecallTrace, MAX_TRACE_TERMS,
};
use amari_rewrite::inverse::hybrid::{
    HybridConfig, HybridConfigError, HybridStrategy, RecallBackend, RecallLane,
};
use amari_rewrite::inverse::{
    score_candidate, symbolic_predecessors, BackwardExplorer, BackwardSearchOutcome,
    GuidanceCandidate, GuidanceFailureKind, GuidanceMode, GuidanceRequest, InverseSearchConfig,
    ReplayCertificate, ReplayDerivation, ReplayQuery, ResourceObservation, SearchMode,
    SymbolicState,
};
use amari_rewrite::relation::{ConstraintSet, RelationLimits};
use amari_rewrite::trs::{Rule, Term, TermSystem};

struct Counting;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() && ACTIVE.with(Cell::get) {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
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

fn measure<T>(body: impl FnOnce() -> T) -> (usize, T) {
    ALLOCATIONS.with(|count| count.set(0));
    ACTIVE.with(|active| active.set(true));
    let value = body();
    ACTIVE.with(|active| active.set(false));
    (ALLOCATIONS.with(Cell::get), value)
}

fn measure_with_bytes<T>(body: impl FnOnce() -> T) -> (usize, usize, T) {
    ALLOCATIONS.with(|count| count.set(0));
    BYTES.with(|bytes| bytes.set(0));
    ACTIVE.with(|active| active.set(true));
    let value = body();
    ACTIVE.with(|active| active.set(false));
    (ALLOCATIONS.with(Cell::get), BYTES.with(Cell::get), value)
}

fn parse(text: &str) -> Term {
    if text == "f(c)" {
        Term::sym("f", [Term::constant("c")])
    } else {
        Term::constant(text)
    }
}

fn system() -> TermSystem {
    TermSystem::new(vec![
        Rule::new(parse("b"), parse("x")).unwrap(),
        Rule::new(parse("f(c)"), parse("x")).unwrap(),
        Rule::new(parse("d"), parse("b")).unwrap(),
        Rule::new(parse("d"), parse("f(c)")).unwrap(),
    ])
}

fn trace(system: &TermSystem, goal: &Term) -> RecallTrace {
    let outcome = BackwardExplorer::new(system, InverseSearchConfig::default())
        .search(&parse("x"), goal, SearchMode::BreadthFirst)
        .expect("fixture search runs");
    let BackwardSearchOutcome::Witness(derivation) = outcome else {
        panic!("fixture must witness");
    };
    let certificate = ReplayCertificate::issue(
        system,
        ReplayQuery::Backward {
            target: parse("x"),
            goal: goal.clone(),
        },
        ReplayDerivation::Backward(derivation),
        InverseSearchConfig::default(),
        GuidanceMode::CompleteWithinLimits,
        ResourceObservation {
            states: 3,
            transitions: 2,
            retained_bytes: 256,
            operations: 32,
        },
    );
    RecallTrace::validate(system, &certificate).expect("replay-valid trace")
}

#[test]
fn recall_trace_count_is_rejected_before_projection_or_encoding() {
    let system = system();
    let query = trace(&system, &parse("f(c)"));
    let traces = vec![trace(&system, &parse("b")), trace(&system, &parse("f(c)"))];
    let config = RecallConfig::new(1, MAX_TRACE_TERMS, 1).expect("bounded config");
    let encoder = HolographicEncoder::<64>::new(7, RelationLimits::default()).expect("encoder");
    let (allocations, outcome) =
        measure(|| RecallLane::new(&system, encoder, config, query, traces));
    let error = outcome.expect_err("two traces exceed the one-trace ceiling");
    assert!(
        matches!(
            error,
            HybridConfigError::RecallAdmission(HolographicError::LimitExceeded {
                resource: "recall traces",
                value: 2,
                limit: 1,
            })
        ),
        "the typed count rejection is preserved: {error}"
    );
    assert!(
        allocations < 20,
        "count admission precedes projection and encoding: {allocations} allocations"
    );
}

#[test]
fn provenance_path_is_rejected_before_content_key_allocation() {
    let system = TermSystem::new(vec![Rule::new(parse("a"), parse("b")).unwrap()]);
    let parent = SymbolicState::new(parse("b"), ConstraintSet::new());
    let mut predecessor =
        symbolic_predecessors(&system, parent.term(), &RelationLimits::default(), 0)
            .expect("fixture round")
            .remove(0);
    predecessor.provenance.position = vec![0; 1_000_000].into();
    let state = SymbolicState::new(predecessor.term.clone(), predecessor.constraints.clone());
    let score = score_candidate(&parent, &state, &predecessor, 1, 1, false, 0);
    let candidate = GuidanceCandidate {
        state: &state,
        predecessor: &predecessor,
        score: &score,
    };
    let mode = GuidanceMode::CompleteWithinLimits;
    let request = GuidanceRequest {
        system_hash: amari_rewrite::inverse::system_hash(&system),
        parent: &parent,
        depth: 0,
        mode: &mode,
        candidates: std::slice::from_ref(&candidate),
    };
    let strategy = HybridStrategy::new(HybridConfig::default());
    let (_, bytes, outcome) = measure_with_bytes(|| strategy.evaluate(&request));
    let error = outcome.expect_err("the unchecked path must be admitted before key construction");
    assert_eq!(
        error.kind,
        GuidanceFailureKind::LimitExceeded {
            resource: "hybrid provenance path",
            value: 1_000_000,
            limit: 64,
        }
    );
    assert!(
        bytes < 4_096,
        "path rejection precedes the eight-million-byte key allocation: {bytes} bytes"
    );
}

#[test]
fn recall_projection_term_is_admitted_before_hashing_or_recall() {
    let system = system();
    let lane = RecallLane::new(
        &system,
        HolographicEncoder::<64>::new(7, RelationLimits::default()).expect("encoder"),
        RecallConfig::new(8, MAX_TRACE_TERMS, 8).expect("recall config"),
        trace(&system, &parse("f(c)")),
        vec![trace(&system, &parse("b"))],
    )
    .expect("recall lane");
    let parent = SymbolicState::new(parse("x"), ConstraintSet::new());
    let predecessor = symbolic_predecessors(&system, parent.term(), &RelationLimits::default(), 0)
        .expect("fixture round")
        .remove(0);
    let oversized = Term::sym("wide", vec![Term::constant("a"); 5_000]);
    let state = SymbolicState::new(oversized, ConstraintSet::new());
    let score = score_candidate(&parent, &state, &predecessor, 1, 1, false, 0);
    let candidate = GuidanceCandidate {
        state: &state,
        predecessor: &predecessor,
        score: &score,
    };
    let (_, bytes, outcome) =
        measure_with_bytes(|| lane.projection_evidence(std::slice::from_ref(&candidate)));
    let error = outcome.expect_err("an over-ceiling projection term must be rejected");
    assert_eq!(
        error.kind,
        GuidanceFailureKind::LimitExceeded {
            resource: "term nodes",
            value: 5_001,
            limit: 4_096,
        }
    );
    assert!(
        bytes < 4_096,
        "shape admission precedes the projection hash and corpus recall: {bytes} bytes"
    );
}

#[test]
fn shallow_oversized_identifier_is_rejected_before_projection_hashing() {
    const IDENTIFIER_BYTES: usize = 16 * 1024 * 1024;
    let system = system();
    let lane = RecallLane::new(
        &system,
        HolographicEncoder::<64>::new(7, RelationLimits::default()).expect("encoder"),
        RecallConfig::new(8, MAX_TRACE_TERMS, 8).expect("recall config"),
        trace(&system, &parse("f(c)")),
        vec![trace(&system, &parse("b"))],
    )
    .expect("recall lane");
    let parent = SymbolicState::new(parse("x"), ConstraintSet::new());
    let predecessor = symbolic_predecessors(&system, parent.term(), &RelationLimits::default(), 0)
        .expect("fixture round")
        .remove(0);
    let oversized = Term::constant("x".repeat(IDENTIFIER_BYTES));
    let state = SymbolicState::new(oversized, ConstraintSet::new());
    let score = score_candidate(&parent, &state, &predecessor, 1, 1, false, 0);
    let candidate = GuidanceCandidate {
        state: &state,
        predecessor: &predecessor,
        score: &score,
    };
    let (_, bytes, outcome) =
        measure_with_bytes(|| lane.projection_evidence(std::slice::from_ref(&candidate)));
    let error = outcome.expect_err("identifier bytes must be admitted before canonicalization");
    assert_eq!(
        error.kind,
        GuidanceFailureKind::LimitExceeded {
            resource: "identifier bytes",
            value: IDENTIFIER_BYTES,
            limit: 256,
        }
    );
    assert!(
        bytes < 4_096,
        "identifier rejection precedes hashing and corpus recall: {bytes} bytes"
    );
}
