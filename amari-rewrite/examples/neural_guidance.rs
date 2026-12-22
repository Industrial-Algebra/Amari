//! Runnable example: neural candidate ranking as guidance only.
//!
//! The symbolic engine is the only transition generator. The neural ranker
//! consumes engine-built candidates and returns an ordering; it never creates,
//! prunes, or certifies a transition. Complete guidance therefore preserves an
//! exhausted closure's explored set and evidence hash.
//!
//! Run with:
//! `cargo run -p amari-rewrite --features neural --example neural_guidance`

use amari_rewrite::inverse::{
    score_candidate, symbolic_predecessors, system_hash, BackwardExplorer, BackwardSearchOutcome,
    GuidanceCandidate, GuidanceMode, GuidanceRequest, GuidanceStrategy, GuidedSearchOutcome,
    InverseSearchConfig, SearchMode, SymbolicPredecessor, SymbolicScore, SymbolicState,
};
use amari_rewrite::neural::{
    FeatureEncoder, MlpRanker, NeuralStrategy, RankerConfig, RankerWeights,
};
use amari_rewrite::relation::{ConstraintSet, RelationLimits};
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::RewriteResult;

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

fn two_candidate_system() -> TermSystem {
    TermSystem::new(vec![
        Rule::new(Term::constant("b"), Term::constant("x")).expect("checked rule"),
        Rule::new(Term::sym("f", [Term::constant("c")]), Term::constant("x"))
            .expect("checked rule"),
    ])
}

fn cycle_system() -> TermSystem {
    TermSystem::new(vec![
        Rule::new(Term::constant("a"), Term::constant("b")).expect("checked rule"),
        Rule::new(Term::constant("b"), Term::constant("c")).expect("checked rule"),
        Rule::new(Term::constant("c"), Term::constant("a")).expect("checked rule"),
    ])
}

/// `relu(1 - lane0)`: lane 0 is the bit-bucketed node count, so the larger
/// term scores lower (preferred is lower).
fn prefers_larger_terms() -> MlpRanker {
    let json = "{\"model_type\":\"ia-mlp\",\"schema_version\":1,\"input_width\":64,\
                \"hidden\":[{\"width\":1}],\"head\":{\"width\":1},\
                \"hidden_activation\":\"relu\"}";
    let config = RankerConfig::from_spec_json(json).expect("valid spec");
    let mut hidden = vec![0.0f32; 64];
    hidden[0] = -1.0;
    let weights = RankerWeights::from_tensors(
        &config,
        &[
            ("hidden.0.weight", hidden.as_slice()),
            ("hidden.0.bias", [1.0].as_slice()),
            ("head.weight", [1.0].as_slice()),
            ("head.bias", [0.0].as_slice()),
        ],
    )
    .expect("admissible weights");
    MlpRanker::new(config, weights).expect("matching weights")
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
    let system = two_candidate_system();
    let round = Round::of(&system, &Term::constant("x"));
    // The symbolic engine's own order: `b` (one node) before `f(c)`.
    assert_eq!(round.states[0].term(), &Term::constant("b"));
    assert_eq!(
        round.states[1].term(),
        &Term::sym("f", [Term::constant("c")])
    );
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
    let mode = GuidanceMode::CompleteWithinLimits;
    let request = round.request(&candidates, &mode);

    let strategy = NeuralStrategy::from_ranker(
        prefers_larger_terms(),
        FeatureEncoder::new(RelationLimits::default()),
    );
    let order = strategy.rank(&request).expect("the round is admissible");
    // A permutation of the engine's candidates: nothing added, nothing lost.
    assert_eq!(order.len(), candidates.len());
    assert_eq!(order, vec![1, 0]);
    assert_eq!(
        round.states[order[0]].term(),
        &Term::sym("f", [Term::constant("c")])
    );
    println!(
        "neural order {order:?}; schema {} replay {}",
        strategy.schema_digest(),
        strategy.replay_hash()
    );
    let equivalent = NeuralStrategy::from_ranker(
        prefers_larger_terms(),
        FeatureEncoder::new(RelationLimits::default()),
    );
    assert_eq!(strategy.replay_hash(), equivalent.replay_hash());

    // Ordering authority only: on a fully exhausted closure, complete
    // guidance explores the same state set and certifies the same evidence.
    let cycle = cycle_system();
    let baseline = BackwardExplorer::new(&cycle, config()).search(
        &Term::constant("a"),
        &Term::constant("z"),
        SearchMode::BreadthFirst,
    )?;
    let guided = BackwardExplorer::new(&cycle, config()).search_with_strategy(
        &Term::constant("a"),
        &Term::constant("z"),
        SearchMode::BreadthFirst,
        &GuidanceMode::CompleteWithinLimits,
        Some(&strategy),
    )?;
    let GuidedSearchOutcome::Completed(guided_outcome) = guided else {
        panic!("a valid strategy does not fail");
    };
    let (BackwardSearchOutcome::Exhausted(plain), BackwardSearchOutcome::Exhausted(neural)) =
        (&baseline, &guided_outcome)
    else {
        panic!("both runs must exhaust the finite cycle");
    };
    assert_eq!(plain.evidence_hash(), neural.evidence_hash());
    assert_eq!(plain.authority(), neural.authority());
    println!("complete guidance preserved the exhaustion evidence and authority");
    Ok(())
}
