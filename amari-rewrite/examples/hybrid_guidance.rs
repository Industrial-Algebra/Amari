//! Runnable example: four-lane hybrid inverse guidance.
//!
//! `HybridStrategy::new` starts symbolic-only. This example attaches the
//! neural, geometric, and replay-validated holographic recall lanes and
//! asserts that all four actually scored the round. Guidance only orders
//! engine-built candidates; it never creates or certifies a transition.
//!
//! Run with:
//! `cargo run -p amari-rewrite --features network,holographic-guidance --example hybrid_guidance`

use amari_rewrite::holographic::{HolographicEncoder, RecallConfig, RecallTrace, MAX_TRACE_TERMS};
use amari_rewrite::inverse::hybrid::{
    HybridAvailability, HybridBackend, HybridStrategy, HybridWeights, RecallLane,
    MAX_HYBRID_CANDIDATES,
};
use amari_rewrite::inverse::{
    score_candidate, symbolic_predecessors, system_hash, BackwardExplorer, BackwardSearchOutcome,
    GuidanceCandidate, GuidanceMode, GuidanceRequest, GuidedSearchOutcome, InverseSearchConfig,
    ReplayCertificate, ReplayDerivation, ReplayQuery, ResourceObservation, SearchMode,
    SymbolicPredecessor, SymbolicScore, SymbolicState,
};
use amari_rewrite::network::{
    GeometricStrategy, GeometricStrategyConfig, GraphNodeInput, InverseGraphConfig,
    InverseSearchGraph,
};
use amari_rewrite::neural::{
    FeatureEncoder, MlpRanker, NeuralStrategy, RankerConfig, RankerWeights,
};
use amari_rewrite::relation::{ConstraintSet, RelationLimits};
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::RewriteResult;

const SEED: u64 = 0x5441_534B_3438_0001;
const DIMENSION: usize = 64;

fn config() -> InverseSearchConfig {
    InverseSearchConfig::new(
        8,
        1_024,
        4_096,
        4_096,
        64,
        4_096,
        65_536,
        100_000,
        1 << 20,
        1 << 20,
    )
    .expect("bounded configuration")
}

fn two_witness_system() -> TermSystem {
    TermSystem::new(vec![
        Rule::new(Term::constant("b"), Term::constant("x")).expect("checked rule"),
        Rule::new(Term::sym("f", [Term::constant("c")]), Term::constant("x"))
            .expect("checked rule"),
        Rule::new(Term::constant("d"), Term::constant("b")).expect("checked rule"),
        Rule::new(Term::constant("d"), Term::sym("f", [Term::constant("c")]))
            .expect("checked rule"),
    ])
}

fn neural_strategy() -> NeuralStrategy {
    let json = "{\"model_type\":\"ia-mlp\",\"schema_version\":1,\"input_width\":64,\
                \"hidden\":[{\"width\":1}],\"head\":{\"width\":1},\
                \"hidden_activation\":\"relu\"}";
    let ranker_config = RankerConfig::from_spec_json(json).expect("valid spec");
    let mut hidden = vec![0.0f32; 64];
    hidden[0] = -1.0;
    let weights = RankerWeights::from_tensors(
        &ranker_config,
        &[
            ("hidden.0.weight", hidden.as_slice()),
            ("hidden.0.bias", [1.0].as_slice()),
            ("head.weight", [1.0].as_slice()),
            ("head.bias", [0.0].as_slice()),
        ],
    )
    .expect("admissible weights");
    let ranker = MlpRanker::new(ranker_config, weights).expect("matching weights");
    NeuralStrategy::from_ranker(ranker, FeatureEncoder::new(RelationLimits::default()))
}

fn certificate(system: &TermSystem, target: &Term, goal: &Term) -> ReplayCertificate {
    let outcome = BackwardExplorer::new(system, config())
        .search(target, goal, SearchMode::BreadthFirst)
        .expect("the fixture search runs");
    let BackwardSearchOutcome::Witness(derivation) = outcome else {
        panic!("the fixture must yield a witness");
    };
    ReplayCertificate::issue(
        system,
        ReplayQuery::Backward {
            target: target.clone(),
            goal: goal.clone(),
        },
        ReplayDerivation::Backward(derivation),
        config(),
        GuidanceMode::CompleteWithinLimits,
        // Fixture values for the certificate schema, not measured runtime
        // telemetry. Replay verification checks shape and ceilings, not these
        // counters against an independent search profile.
        ResourceObservation {
            states: 3,
            transitions: 2,
            retained_bytes: 256,
            operations: 32,
        },
    )
}

struct Round {
    system: TermSystem,
    parent: SymbolicState,
    states: Vec<SymbolicState>,
    predecessors: Vec<SymbolicPredecessor>,
    scores: Vec<SymbolicScore>,
}

impl Round {
    fn of(system: &TermSystem, target: &Term) -> Self {
        let limits = RelationLimits::default();
        let predecessors = symbolic_predecessors(system, target, &limits, 0).expect("engine round");
        let parent = SymbolicState::new(target.clone(), ConstraintSet::new());
        let states: Vec<SymbolicState> = predecessors
            .iter()
            .map(|p| SymbolicState::new(p.term.clone(), p.constraints.clone()))
            .collect();
        let branch_factor = predecessors.len() as u64;
        let scores: Vec<SymbolicScore> = predecessors
            .iter()
            .zip(&states)
            .map(|(p, state)| score_candidate(&parent, state, p, 1, branch_factor, false, 0))
            .collect();
        Self {
            system: system.clone(),
            parent,
            states,
            predecessors,
            scores,
        }
    }

    fn request<'a>(
        &'a self,
        candidates: &'a [GuidanceCandidate<'a>],
        mode: &'a GuidanceMode,
    ) -> GuidanceRequest<'a> {
        GuidanceRequest {
            system_hash: system_hash(&self.system),
            parent: &self.parent,
            depth: 0,
            mode,
            candidates,
        }
    }
}

fn main() -> RewriteResult<()> {
    let system = two_witness_system();
    let round = Round::of(&system, &Term::constant("x"));
    let candidates: Vec<GuidanceCandidate<'_>> = round
        .states
        .iter()
        .zip(&round.predecessors)
        .zip(&round.scores)
        .map(|((state, predecessor), score)| GuidanceCandidate {
            state,
            predecessor,
            score,
        })
        .collect();

    let neural = neural_strategy();

    // Geometric lane: a graph holding one engine-built node. Candidate
    // identity is the canonical state digest, never an embedding value.
    let mut graph = InverseSearchGraph::new(InverseGraphConfig::default());
    for candidate in &candidates {
        if candidate.state.term() == &Term::constant("b") {
            graph
                .insert(GraphNodeInput::of_candidate(candidate))
                .expect("admissible node");
        }
    }
    let geometric = GeometricStrategy::new(graph, GeometricStrategyConfig::default());

    // Recall lane: traces are minted only by replaying a certificate against
    // the original system.
    let trace_b = RecallTrace::validate(
        &system,
        &certificate(&system, &Term::constant("x"), &Term::constant("b")),
    )
    .expect("replayed certificate mints a trace");
    let trace_fc = RecallTrace::validate(
        &system,
        &certificate(
            &system,
            &Term::constant("x"),
            &Term::sym("f", [Term::constant("c")]),
        ),
    )
    .expect("replayed certificate mints a trace");
    let recall = RecallLane::<DIMENSION>::new(
        &system,
        HolographicEncoder::new(SEED, RelationLimits::default()).expect("bounded encoder"),
        RecallConfig::new(8, MAX_TRACE_TERMS, 8).expect("bounded recall config"),
        trace_fc.clone(),
        vec![trace_b, trace_fc],
    )
    .expect("the lane accepts replay-validated traces of the original system");

    // Start symbolic-only, then attach all three optional lanes.
    let weights = HybridWeights::new(0.25, 0.25, 0.25, 0.25).expect("finite weights");
    let hybrid_config =
        amari_rewrite::inverse::hybrid::HybridConfig::new(weights, MAX_HYBRID_CANDIDATES)
            .expect("bounded hybrid config");
    let strategy = HybridStrategy::new(hybrid_config)
        .with_neural(&neural)
        .with_geometric(&geometric)
        .with_recall(&recall);

    let mode = GuidanceMode::CompleteWithinLimits;
    let request = round.request(&candidates, &mode);
    let evaluation = strategy.evaluate(&request).expect("admissible round");
    assert_eq!(evaluation.order.len(), candidates.len());
    for backend in HybridBackend::ALL {
        assert_eq!(
            evaluation.availability(backend),
            Some(HybridAvailability::Available),
            "{backend:?} must actually score the round"
        );
        for candidate in &evaluation.candidates {
            let component = candidate.component(backend).expect("component evidence");
            assert!(component.availability.is_available());
            assert!(component.normalized.is_some());
            assert!(component.raw.is_some());
        }
    }
    println!(
        "four lanes available; combined order {:?}",
        evaluation.order
    );

    // The strategy is still guidance: complete mode preserves the explored
    // set of a finite backward closure.
    let guided = BackwardExplorer::new(&system, config()).search_with_strategy(
        &Term::constant("x"),
        &Term::constant("z"),
        SearchMode::BreadthFirst,
        &GuidanceMode::CompleteWithinLimits,
        Some(&strategy),
    )?;
    let GuidedSearchOutcome::Completed(BackwardSearchOutcome::Exhausted(certified)) = guided else {
        panic!("complete guided search must still exhaust the finite closure");
    };
    println!(
        "guided search still certifies {:?}",
        certified.authority().wire_tag()
    );
    Ok(())
}
