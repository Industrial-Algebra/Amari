//! Runnable example: bounded backward and bidirectional search outcomes.
//!
//! A search returns a typed outcome, never a bare boolean. A witness is a
//! derivation that replays through the original system; a closed finite
//! closure is `Exhausted`; a budget cut is `Partial` and can never claim
//! unreachability.
//!
//! Run with:
//! `cargo run -p amari-rewrite --no-default-features --example backward_bidirectional_search`

use amari_rewrite::inverse::{
    BackwardExplorer, BackwardSearchOutcome, BidirectionalExplorer, BidirectionalSearchOutcome,
    InverseSearchConfig, SearchMode,
};
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::RewriteResult;

fn config(max_depth: u64, max_states: u64) -> InverseSearchConfig {
    InverseSearchConfig::new(
        max_depth,
        max_states,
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

fn add_zero() -> TermSystem {
    TermSystem::new(vec![Rule::new(
        Term::sym("add", [Term::var("X"), Term::constant("zero")]),
        Term::var("X"),
    )
    .expect("checked rule")])
}

fn main() -> RewriteResult<()> {
    let system = add_zero();

    // Backward witness: `add(a, zero)` is a predecessor of `a`.
    let target = Term::constant("a");
    let goal = Term::sym("add", [Term::constant("a"), Term::constant("zero")]);
    let outcome = BackwardExplorer::new(&system, config(8, 1_024)).search(
        &target,
        &goal,
        SearchMode::BreadthFirst,
    )?;
    let BackwardSearchOutcome::Witness(derivation) = &outcome else {
        panic!("expected a backward witness, got {outcome:?}");
    };
    assert_eq!(derivation.steps.len(), 1);
    println!(
        "backward witness: {:?} via rule {:?}",
        derivation.steps[0].term, derivation.steps[0].provenance.rule_id
    );

    // Two-sided witness: the forward h(X)->X step meets the backward
    // expansion of `a` through add(X,zero)->X. Both halves must replay.
    let two_sided = TermSystem::new(vec![
        Rule::new(Term::sym("h", [Term::var("X")]), Term::var("X"))?,
        Rule::new(
            Term::sym("add", [Term::var("X"), Term::constant("zero")]),
            Term::var("X"),
        )?,
    ]);
    let source = Term::sym(
        "h",
        [Term::sym(
            "add",
            [Term::constant("a"), Term::constant("zero")],
        )],
    );
    let outcome = BidirectionalExplorer::new(&two_sided, config(8, 1_024))
        .search(&source, &Term::constant("a"))?;
    let BidirectionalSearchOutcome::Witness(derivation) = &outcome else {
        panic!("expected a bidirectional witness, got {outcome:?}");
    };
    assert!(!derivation.forward_steps.is_empty());
    assert!(!derivation.backward_steps.is_empty());
    println!(
        "two-sided witness: {} forward + {} backward steps",
        derivation.forward_steps.len(),
        derivation.backward_steps.len()
    );

    // A finite backward closure certifies exhaustion.
    let cycle = TermSystem::new(vec![
        Rule::new(Term::constant("a"), Term::constant("b"))?,
        Rule::new(Term::constant("b"), Term::constant("c"))?,
        Rule::new(Term::constant("c"), Term::constant("a"))?,
    ]);
    let outcome = BackwardExplorer::new(&cycle, config(8, 1_024)).search(
        &Term::constant("a"),
        &Term::constant("z"),
        SearchMode::BreadthFirst,
    )?;
    let BackwardSearchOutcome::Exhausted(certified) = &outcome else {
        panic!("the cycle must close, got {outcome:?}");
    };
    println!(
        "exhausted with authority {:?}",
        certified.authority().wire_tag()
    );

    // A depth-one budget cuts the ascending chain and stays Partial.
    let chain = add_zero();
    let outcome = BackwardExplorer::new(&chain, config(1, 1_024)).search(
        &Term::constant("a"),
        &Term::constant("z"),
        SearchMode::BreadthFirst,
    )?;
    let BackwardSearchOutcome::Partial(frontier) = &outcome else {
        panic!("a budget cut is Partial, got {outcome:?}");
    };
    println!(
        "partial at depth {} with {} retained states",
        frontier.depth_reached,
        frontier.states.len()
    );
    Ok(())
}
