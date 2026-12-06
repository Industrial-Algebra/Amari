export interface RewriteExample {
  name: string;
  title: string;
  category: string;
  description: string;
  sourcePath: string;
  sourceUrl: string;
  command: string;
  features: string[];
  code: string;
  output: string;
}

export interface RecordedTraceStep {
  title: string;
  term: string;
  explanation: string;
}

export interface RecordedTrace {
  title: string;
  sourceExample: string;
  command: string;
  steps: RecordedTraceStep[];
}

export const RECORDED_EXECUTION_DISCLOSURE =
  "Recorded Rust execution; the browser is not running amari-rewrite.";

const sourceUrl = (name: string) =>
  `https://github.com/Industrial-Algebra/Amari/blob/develop/amari-rewrite/examples/${name}.rs`;

export const rewriteExamples: RewriteExample[] = [
  {
    name: "symbolic_predecessors",
    title: "Symbolic predecessors",
    category: "Inverse relations",
    description:
      "Backward application is relational: one target can have several predecessors, and erased variables become scoped existential holes.",
    sourcePath: "amari-rewrite/examples/symbolic_predecessors.rs",
    sourceUrl: sourceUrl("symbolic_predecessors"),
    command: "cargo +stable run -p amari-rewrite --example symbolic_predecessors",
    features: [],
    code: `let system = TermSystem::new(vec![
    Rule::new(Term::constant("a"), Term::constant("b"))?,
    Rule::new(Term::constant("c"), Term::constant("b"))?,
]);
let predecessors = symbolic_predecessors(&system, &Term::constant("b"), &limits, 0)?;
let terms: Vec<Term> = predecessors.iter().map(|p| p.term.clone()).collect();`,
    output: `predecessors of b: [Sym(Symbol("a"), []), Sym(Symbol("c"), [])]
one scoped hole: Sym(Symbol("f"), [Sym(Symbol("a"), []), Var(Variable("?0.1"))]) with existential ?0.1
each grounding of the hole replays forward to g(a)`,
  },
  {
    name: "backward_bidirectional_search",
    title: "Backward and bidirectional search",
    category: "Bounded search",
    description:
      "Typed outcomes distinguish replayable witnesses, exhausted finite closures, and budget-truncated partial searches.",
    sourcePath: "amari-rewrite/examples/backward_bidirectional_search.rs",
    sourceUrl: sourceUrl("backward_bidirectional_search"),
    command:
      "cargo +stable run -p amari-rewrite --example backward_bidirectional_search",
    features: [],
    code: `let outcome = BackwardExplorer::new(&system, config(8, 1_024)).search(
    &target,
    &goal,
    SearchMode::BreadthFirst,
)?;
let BackwardSearchOutcome::Witness(derivation) = &outcome else {
    panic!("expected a backward witness, got {outcome:?}");
};`,
    output: `backward witness: Sym(Symbol("add"), [Sym(Symbol("a"), []), Sym(Symbol("zero"), [])]) via rule RuleId(799389582bb808a67feebd2af4ff7d65fe6fea9d34904261bd4b4216346427a6)
two-sided witness: 1 forward + 1 backward steps
exhausted with authority "closed_symbolic_search"
partial at depth 1 with 1 retained states`,
  },
  {
    name: "residual_roundtrip",
    title: "Residual round trips",
    category: "Exact replay",
    description:
      "Residuals preserve erased bindings and replay an exact source, while inconsistent residuals fail with typed errors instead of acting as authentication tags.",
    sourcePath: "amari-rewrite/examples/residual_roundtrip.rs",
    sourceUrl: sourceUrl("residual_roundtrip"),
    command: "cargo +stable run -p amari-rewrite --example residual_roundtrip",
    features: [],
    code: `let step = ReversibleStep::apply(&system, &source, &rule, &Path::root(), &limits)?;
assert_eq!(step.residual.erased_bindings[0].1, Term::constant("b"));
let recovered = step.residual.replay(&system, &step.target, &limits)?;
assert_eq!(recovered, source);`,
    output: `replay: Sym(Symbol("f"), [Sym(Symbol("a"), []), Sym(Symbol("b"), [])]) -> Sym(Symbol("g"), [Sym(Symbol("a"), [])]) -> Sym(Symbol("f"), [Sym(Symbol("a"), []), Sym(Symbol("b"), [])])
consistent residuals replay their own sources; they are not authentication tags
residual replay authority: exact source or typed rejection`,
  },
  {
    name: "automata_grammar",
    title: "Tree automata and grammar extraction",
    category: "Regular languages",
    description:
      "Validated bottom-up tree automata and regular tree grammars round-trip while preserving membership.",
    sourcePath: "amari-rewrite/examples/automata_grammar.rs",
    sourceUrl: sourceUrl("automata_grammar"),
    command: "cargo +stable run -p amari-rewrite --example automata_grammar",
    features: [],
    code: `let grammar = RegularTreeGrammar::from_automaton(&automaton)?;
assert!(grammar.accepts(&a())?);
assert!(grammar.accepts(&g(a()))?);
assert!(!grammar.accepts(&g(g(a())))?);
let rebuilt = grammar.to_automaton()?;
assert!(rebuilt.accepts(&g(a()))?);`,
    output: `automaton accepts g(a); root state TreeState(Symbol("s_ga")), 2 assignments
extracted grammar:
amari-tree-grammar/v1
nonterminals: s_a s_ga
start: s_a
start: s_ga
s_a -> a
s_ga -> g s_a

hand-written grammar agrees on the same two terms`,
  },
  {
    name: "preimages",
    title: "Exact and approximate preimages",
    category: "Language closure",
    description:
      "Closure certificates distinguish exact membership, approximation-only lower bounds, truncated unknowns, and retained witnesses.",
    sourcePath: "amari-rewrite/examples/preimages.rs",
    sourceUrl: sourceUrl("preimages"),
    command: "cargo +stable run -p amari-rewrite --example preimages",
    features: [],
    code: `let outcome = one_step_preimage(&ground, &target, &limits, &automaton_limits)?;
assert_eq!(
    outcome.certificate().authority(),
    &CertificateAuthority::Exact
);
assert!(outcome.automaton().accepts(&a())?);
assert!(!outcome.automaton().accepts(&f(a(), a()))?);`,
    output: `exact one-step preimage of {f(a,a)} accepts exactly a
exact saturation preimage also accepts a
membership: a is Proven, f(a,a) is Excluded
finite horizons: 0={c}, 1={b,c}, 2={a,b,c}
approximation-only cell: 9 witnessed terms, upper bound absent
truncated miss is Unknown; a retained witness stays Proven`,
  },
  {
    name: "completion_guided",
    title: "Completion-guided search",
    category: "Knuth–Bendix completion",
    description:
      "Completion proposes candidates, but only replay through the original directed system certifies a predecessor.",
    sourcePath: "amari-rewrite/examples/completion_guided.rs",
    sourceUrl: sourceUrl("completion_guided"),
    command:
      "cargo +stable run -p amari-rewrite --example completion_guided --features completion",
    features: ["completion"],
    code: `let outcome = guided_predecessors(
    &original,
    &guidance,
    &target,
    &InverseSearchConfig::default(),
    &mut RelationResources::new(&RelationLimits::default()),
)?;
let GuidedSearchOutcome::VerifiedWitness {
    path,
    candidates_rejected,
} = outcome else {
    panic!("expected a verified original derivation");
};`,
    output: `completed system has 3 rules and 3 trace steps
original replay: [Sym(Symbol("f"), [Sym(Symbol("a"), [])]), Sym(Symbol("h"), [Sym(Symbol("a"), [])])]; rejected completed-only candidate g(a)
precondition failure: InvalidInput`,
  },
  {
    name: "z3_completion_synthesis",
    title: "Z3 completion and synthesis evidence",
    category: "Solver-backed evidence",
    description:
      "SMT checks theory obligations as supporting evidence while original replay and core synthesis outcomes retain authority.",
    sourcePath: "amari-rewrite/examples/z3_completion_synthesis.rs",
    sourceUrl: sourceUrl("z3_completion_synthesis"),
    command:
      "env -u Z3_SRC_SOURCE_DIR cargo +stable run -p amari-rewrite --example z3_completion_synthesis --features smt,completion",
    features: ["smt", "completion"],
    code: `let integration = attach_synthesis_evidence(
    signature(&[("k", 1), ("m", 1), ("a", 0), ("b", 0)]),
    SmtConfig::default(),
    &outcome,
    &positives,
    &[],
    &mut RelationResources::new(&RelationLimits::default()),
    &IntegrationLimits::default(),
)
.expect("provenance matches the canonically supplied examples");
assert_eq!(integration.contradictions(), 0);
assert!(integration.promotes());`,
    output: `completion preservation: 2 obligations proved, 0 refuted, 0 unknown
synthesis evidence: 3 obligations [PositiveProved { positive: 0 }, PositiveProved { positive: 1 }, ReversibleLawProved { clause: 0 }], 0 contradictions, promoted=true`,
  },
  {
    name: "hybrid_guidance",
    title: "Four-lane hybrid guidance",
    category: "Guided inverse search",
    description:
      "Symbolic, neural, geometric, and replay-validated holographic lanes order engine-built candidates without creating transitions.",
    sourcePath: "amari-rewrite/examples/hybrid_guidance.rs",
    sourceUrl: sourceUrl("hybrid_guidance"),
    command:
      "cargo +stable run -p amari-rewrite --example hybrid_guidance --features network,holographic-guidance",
    features: ["network", "holographic-guidance"],
    code: `let strategy = HybridStrategy::new(hybrid_config)
    .with_neural(&neural)
    .with_geometric(&geometric)
    .with_recall(&recall);
let evaluation = strategy.evaluate(&request).expect("admissible round");
for backend in HybridBackend::ALL {
    assert_eq!(
        evaluation.availability(backend),
        Some(HybridAvailability::Available),
        "{backend:?} must actually score the round"
    );
}`,
    output: `four lanes available; combined order [1, 0]
guided search still certifies "closed_symbolic_search"`,
  },
];

export const recordedTraces: RecordedTrace[] = [
  {
    title: "A backward witness meets a forward step",
    sourceExample: "backward_bidirectional_search",
    command:
      "cargo +stable run -p amari-rewrite --example backward_bidirectional_search",
    steps: [
      {
        title: "Target",
        term: "a",
        explanation:
          "Backward search begins at the target term and expands engine-built predecessors.",
      },
      {
        title: "Backward predecessor",
        term: "add(a, zero)",
        explanation:
          "The rule add(X, zero) → X yields one backward step; its derivation replays through the original system.",
      },
      {
        title: "Two-sided meeting",
        term: "h(add(a, zero))",
        explanation:
          "The forward h(X) → X step meets the backward expansion: one forward plus one backward step.",
      },
    ],
  },
  {
    title: "Erased information makes replay exact",
    sourceExample: "residual_roundtrip",
    command: "cargo +stable run -p amari-rewrite --example residual_roundtrip",
    steps: [
      {
        title: "Original source",
        term: "f(a, b)",
        explanation:
          "The source contains b in the argument that the forward rule will erase.",
      },
      {
        title: "Forward target",
        term: "g(a)",
        explanation:
          "Applying f(X, Y) → g(X) erases Y; the residual records Y := b and the rule/source/target identity.",
      },
      {
        title: "Replayed source",
        term: "f(a, b)",
        explanation:
          "Residual replay restores the exact original source. A different binding produces a typed rejection, not a guessed inverse.",
      },
    ],
  },
];
