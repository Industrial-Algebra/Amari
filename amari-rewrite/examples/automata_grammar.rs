//! Runnable example: regular tree automata and grammar extraction.
//!
//! A validated bottom-up tree automaton accepts a regular tree language.
//! The same language has a regular-tree-grammar presentation, and the two
//! directions round-trip without changing membership.
//!
//! Run with:
//! `cargo run -p amari-rewrite --no-default-features --example automata_grammar`

use amari_rewrite::language::{
    GrammarProduction, Nonterminal, RankedSymbol, RegularTreeGrammar, TreeAutomaton,
    TreeAutomatonLimits, TreeState, TreeTransition, GRAMMAR_SYNTAX_HEADER,
};
use amari_rewrite::trs::{Symbol, Term};
use amari_rewrite::RewriteResult;

fn a() -> Term {
    Term::constant("a")
}

fn g(inner: Term) -> Term {
    Term::sym("g", [inner])
}

fn main() -> RewriteResult<()> {
    // The language {a, g(a)} over the ranked alphabet {a/0, g/1}.
    let a_state = TreeState::new("s_a");
    let g_state = TreeState::new("s_ga");
    let automaton = TreeAutomaton::new(
        vec![
            RankedSymbol::new(Symbol::new("a"), 0),
            RankedSymbol::new(Symbol::new("g"), 1),
        ],
        vec![a_state.clone(), g_state.clone()],
        vec![
            TreeTransition::new(Symbol::new("a"), vec![], a_state.clone()),
            TreeTransition::new(Symbol::new("g"), vec![a_state.clone()], g_state.clone()),
        ],
        vec![a_state, g_state],
        TreeAutomatonLimits::default(),
    )?;

    assert!(automaton.accepts(&a())?);
    assert!(automaton.accepts(&g(a()))?);
    assert!(!automaton.accepts(&g(g(a())))?);
    let run = automaton.accepting_run(&g(a()))?.expect("g(a) is accepted");
    println!(
        "automaton accepts g(a); root state {:?}, {} assignments",
        run.root_state(),
        run.assignments().len()
    );

    // Extract the equivalent regular tree grammar. Production order and
    // state order are canonical, so the rendering is stable.
    let grammar = RegularTreeGrammar::from_automaton(&automaton)?;
    assert!(grammar.accepts(&a())?);
    assert!(grammar.accepts(&g(a()))?);
    assert!(!grammar.accepts(&g(g(a())))?);
    assert_eq!(grammar.witness()?, Some(a()));
    let rendered = grammar.render();
    assert!(rendered.starts_with(GRAMMAR_SYNTAX_HEADER));
    println!("extracted grammar:\n{rendered}");

    // The reverse direction preserves the language.
    let rebuilt = grammar.to_automaton()?;
    assert_eq!(rebuilt.alphabet(), automaton.alphabet());
    assert!(rebuilt.accepts(&g(a()))?);

    // A hand-written grammar builds the same language directly.
    let start = Nonterminal::new("S");
    let literal = Nonterminal::new("A");
    let manual = RegularTreeGrammar::new(
        vec![start.clone(), literal.clone()],
        vec![
            GrammarProduction::new(
                start.clone(),
                RankedSymbol::new(Symbol::new("g"), 1),
                vec![literal.clone()],
            )?,
            GrammarProduction::new(
                literal.clone(),
                RankedSymbol::new(Symbol::new("a"), 0),
                vec![],
            )?,
        ],
        vec![start, literal],
        &TreeAutomatonLimits::default(),
    )?;
    assert!(manual.accepts(&a())?);
    assert!(manual.accepts(&g(a()))?);
    assert!(!manual.accepts(&g(g(a())))?);
    println!("hand-written grammar agrees on the same two terms");
    Ok(())
}
