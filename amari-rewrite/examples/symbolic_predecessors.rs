//! Runnable example: symbolic predecessors are a relation, not a function.
//!
//! Backward application enumerates one predecessor per (rule, target
//! position). Two rules with the same right-hand side therefore yield two
//! distinct predecessors, and an erased left-hand-side variable becomes a
//! scoped existential hole rather than an invented ground term.
//!
//! Run with:
//! `cargo run -p amari-rewrite --no-default-features --example symbolic_predecessors`

use amari_rewrite::inverse::symbolic_predecessors;
use amari_rewrite::relation::RelationLimits;
use amari_rewrite::trs::{Rule, Substitution, Term, TermSystem, Variable};
use amari_rewrite::RewriteResult;

fn main() -> RewriteResult<()> {
    let limits = RelationLimits::default();

    // Relational non-functionality: `a -> b` and `c -> b` give `b` two
    // predecessors. There is no "the" inverse image.
    let system = TermSystem::new(vec![
        Rule::new(Term::constant("a"), Term::constant("b"))?,
        Rule::new(Term::constant("c"), Term::constant("b"))?,
    ]);
    let predecessors = symbolic_predecessors(&system, &Term::constant("b"), &limits, 0)?;
    let terms: Vec<Term> = predecessors.iter().map(|p| p.term.clone()).collect();
    println!("predecessors of b: {terms:?}");
    assert_eq!(
        terms,
        [Term::constant("a"), Term::constant("c")],
        "two rules, two predecessors, enumerated in rule order"
    );

    // Existential hole: `f(X, Y) -> g(X)` erases `Y`. Backward
    // application yields ONE symbolic predecessor with a scoped hole,
    // not two guessed ground terms.
    let erasing = TermSystem::new(vec![Rule::new(
        Term::sym("f", [Term::var("X"), Term::var("Y")]),
        Term::sym("g", [Term::var("X")]),
    )?]);
    let holes =
        symbolic_predecessors(&erasing, &Term::sym("g", [Term::constant("a")]), &limits, 0)?;
    assert_eq!(holes.len(), 1);
    let hole = &holes[0];
    assert_eq!(hole.existentials.len(), 1);
    let rendered = format!("{:?}", hole.term);
    assert!(rendered.contains(&hole.existentials[0].to_string()));
    println!(
        "one scoped hole: {:?} with existential {}",
        hole.term, hole.existentials[0]
    );

    // The hole stands for every ground instantiation, and each instance
    // really forward-rewrites into the target. The symbolic predecessor
    // is not an invented witness.
    let existential = Variable::new(hole.existentials[0].to_string());
    for ground in ["a", "b"] {
        let mut grounding = Substitution::new();
        grounding.insert(existential.clone(), Term::constant(ground));
        let source = grounding.apply(&hole.term);
        let successors = erasing.successors(&source)?;
        assert_eq!(successors, [Term::sym("g", [Term::constant("a")])]);
    }
    println!("each grounding of the hole replays forward to g(a)");
    Ok(())
}
