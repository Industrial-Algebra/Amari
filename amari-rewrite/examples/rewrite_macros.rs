//! Runnable example: syntax-checked `term!`, checked `rule!` and `relation!`,
//! and `derive(Rewritable)`.
//!
//! `term!` checks macro syntax but expands to the unchecked `Term::sym`
//! collector. `rule!` and `relation!` use checked rule construction. No macro
//! performs runtime registration.
//!
//! Run with:
//! `cargo run -p amari-rewrite --features macros --example rewrite_macros`

use amari_rewrite::{
    relation, rule, term,
    trs::{Rule, Term, TermSystem},
    Rewritable, RewriteResult,
};

#[derive(Clone, Debug, PartialEq, Rewritable)]
enum Expr {
    Lit(i64),
    Add {
        #[rewritable(child)]
        lhs: Box<Expr>,
        #[rewritable(child)]
        rhs: Box<Expr>,
    },
}

fn main() -> RewriteResult<()> {
    // `term!`: lowercase names are symbols, uppercase names are variables.
    let pattern = term!(add(zero, X));
    assert_eq!(
        pattern,
        Term::sym("add", [Term::constant("zero"), Term::var("X")])
    );

    // `rule!` is checked: the RHS variable must occur on the LHS.
    let add_zero: Rule = rule!(add(zero, X) => X)?;
    let system = TermSystem::new(vec![add_zero.clone()]);
    let term = term!(add(zero, s(s(a))));
    let normal = system.normalize_with_limit(&term, 8)?;
    println!("rule! normalization: {term:?} => {normal:?}");
    assert_eq!(normal, term!(s(s(a))));

    // `relation!` returns the checked forward rule, its compiled backward
    // contract, an optional reverse rule, and declared constraints.
    let (forward, backward, reverse, constraints) = relation!(pair(X, Y) <=> X)?;
    assert_eq!(forward.lhs(), &term!(pair(X, Y)));
    assert_eq!(forward.rhs(), &term!(X));
    // The reverse direction would invent `Y`, so no reverse rule is
    // fabricated; the erased variable is the residual schema key instead.
    assert!(reverse.is_none());
    assert_eq!(backward.erased_variables(), [String::from("Y")]);
    assert!(constraints.is_empty());

    // The derived `Rewritable` implementation exposes exactly the marked
    // children, in declaration order.
    let expr = Expr::Add {
        lhs: Box::new(Expr::Lit(1)),
        rhs: Box::new(Expr::Lit(2)),
    };
    assert_eq!(expr.child_count(), 2);
    assert_eq!(
        expr.replace_child(1, Expr::Lit(3))?,
        Expr::Add {
            lhs: Box::new(Expr::Lit(1)),
            rhs: Box::new(Expr::Lit(3)),
        }
    );
    println!("macros: term! syntax, checked rules/relations, derived children");
    Ok(())
}
