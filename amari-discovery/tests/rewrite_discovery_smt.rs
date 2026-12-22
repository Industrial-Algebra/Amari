// SPDX-License-Identifier: MIT OR Apache-2.0

//! Discovery surfacing and hard boundaries for solver-backed rewrite
//! validation (0.25 Cohort 10, Task 53).
//!
//! The five capabilities are curated metadata only. `amari-discovery` never
//! enables or forwards the `smt` feature, no solver probe descriptor or
//! adapter exists, and no CLI/probe DTO can invoke a solver. Existing safe
//! symbolic probes stay executable; the prohibition is specific.
//!
//! The test target is gated exactly like the other `rewrite_discovery_*`
//! targets (`standard-probes`, the default).

#![cfg(feature = "standard-probes")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use amari_discovery::{
    CandidateRetriever, CapabilityGraphExpander, CapabilityId, CapabilityRecord, Catalog,
    DiscoveryError, GoalSpec, GraphConstraints, GraphLimits, GraphPath, PlanGenerator, PlanStep,
    PlanningContext, ProbeEngine, ProjectKind, ProjectSnapshot, RankedCandidate, RankingComponents,
    RelationCostPolicy, SnapshotState, StabilityTier,
};
use assert_cmd::Command;
use serde_json::{json, Value};
use tempfile::TempDir;

const EQUIVALENCE: &str = "amari:amari-rewrite:smt:equivalence";
const CONSTRAINTS: &str = "amari:amari-rewrite:smt:constraints";
const ROUND_TRIP: &str = "amari:amari-rewrite:smt:round-trip";
const COMPLETION_INTEGRATION: &str = "amari:amari-rewrite:smt:completion-integration";
const SYNTHESIS_INTEGRATION: &str = "amari:amari-rewrite:smt:synthesis-integration";

const SMT_FEATURE: &str = "amari-rewrite:smt";
const COMPLETION_FEATURE: &str = "amari-rewrite:completion";

const RESIDUAL_REPLAY: &str = "amari:amari-rewrite:reversible:residual-replay";
const SYMBOLIC_PREDECESSORS: &str = "amari:amari-rewrite:inverse:symbolic-predecessors";
const COMPLETION: &str = "amari:amari-rewrite:completion:knuth-bendix";
const SYNTHESIS: &str = "amari:amari-rewrite:synthesis:inverse";

const SAFE_REPLAY_PROBE: &str = "amari-probe:rewrite:residual-replay:v1";
const SAFE_ANALYSIS_PROBE: &str = "amari-probe:rewrite:inverse-analysis:v1";
const SAFE_SYMBOLIC_PROBE: &str = "amari-probe:rewrite:symbolic-predecessors:v1";
const SOLVER_PROBE: &str = "amari-probe:rewrite:smt:v1";

const CAPABILITIES: [&str; 5] = [
    EQUIVALENCE,
    CONSTRAINTS,
    ROUND_TRIP,
    COMPLETION_INTEGRATION,
    SYNTHESIS_INTEGRATION,
];

/// Exact catalog probe descriptor set at the Task 49 base. Task 53 is
/// metadata only and must not alter it.
const BASE_PROBE_IDS: [&str; 25] = [
    "amari-probe:cgt:nim-sum:v1",
    "amari-probe:core:geometric-product:v1",
    "amari-probe:dual:polynomial-derivative:v1",
    "amari-probe:holographic:recall:v2",
    "amari-probe:holographic:superposition:v1",
    "amari-probe:network:shortest-path:v1",
    "amari-probe:optimization:pareto-front:v1",
    "amari-probe:rewrite:analysis:v1",
    "amari-probe:rewrite:backward-search:v1",
    "amari-probe:rewrite:bidirectional-search:v1",
    "amari-probe:rewrite:completion:v1",
    "amari-probe:rewrite:infer-rule:v1",
    "amari-probe:rewrite:inverse-analysis:v1",
    "amari-probe:rewrite:languages:v1",
    "amari-probe:rewrite:normalize:v1",
    "amari-probe:rewrite:predecessors:v1",
    "amari-probe:rewrite:preimages:v1",
    "amari-probe:rewrite:residual-replay:v1",
    "amari-probe:rewrite:specialize:v1",
    "amari-probe:rewrite:symbolic-predecessors:v1",
    "amari-probe:rewrite:synthesize-inverse:v1",
    "amari-probe:surcomplex:rational-division:v1",
    "amari-probe:surreal:rational-arithmetic:v1",
    "amari-probe:tropical:shortest-path:v1",
    "amari-probe:tropical:viterbi:v1",
];

fn command_json(arguments: &[&str]) -> Value {
    let output = Command::cargo_bin("amari")
        .unwrap()
        .args(arguments)
        .arg("--json")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    serde_json::from_slice(&output).unwrap()
}

fn capability(id: &str) -> CapabilityRecord {
    Catalog::embedded()
        .unwrap()
        .capabilities()
        .iter()
        .find(|capability| capability.id.to_string() == id)
        .unwrap_or_else(|| panic!("missing capability {id}"))
        .clone()
}

fn result_ids(value: &Value) -> Vec<String> {
    value["data"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap().to_string())
        .collect()
}

fn graph_relations(value: &Value) -> Vec<(String, String, String)> {
    value["data"]["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relation| {
            (
                relation["from"].as_str().unwrap().to_string(),
                relation["to"].as_str().unwrap().to_string(),
                relation["kind"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn empty_snapshot(hash: &str) -> ProjectSnapshot {
    ProjectSnapshot {
        project_hash: hash.to_owned(),
        project_kind: ProjectKind::Unknown,
        signals: Vec::new(),
        cargo: None,
        rust: None,
        platform: None,
        npm: None,
        typescript: None,
        file_count: 0,
        total_bytes: 0,
        state: SnapshotState::Complete,
        warnings: Vec::new(),
        files: Vec::new(),
    }
}

fn expected_feature_refs(id: &str) -> Vec<String> {
    let features: &[&str] = match id {
        EQUIVALENCE | CONSTRAINTS | ROUND_TRIP | SYNTHESIS_INTEGRATION => &[SMT_FEATURE],
        COMPLETION_INTEGRATION => &[COMPLETION_FEATURE, SMT_FEATURE],
        other => panic!("unexpected solver capability {other}"),
    };
    features
        .iter()
        .map(|feature| (*feature).to_owned())
        .collect()
}

fn required_symbols(id: &str) -> &'static [&'static str] {
    match id {
        EQUIVALENCE => &[
            "amari_rewrite::smt::Z3RewriteSolver",
            "amari_rewrite::smt::Z3RewriteSolver::check_equivalence",
            "amari_rewrite::smt::EquivalenceCertificate",
            "amari_rewrite::smt::EquivalenceEvidence",
        ],
        CONSTRAINTS => &[
            "amari_rewrite::smt::Z3RelationValidator",
            "amari_rewrite::smt::Z3RelationValidator::check_constraints",
            "amari_rewrite::smt::ConstraintCertificate",
            "amari_rewrite::smt::ConstraintVerdict",
        ],
        ROUND_TRIP => &[
            "amari_rewrite::smt::Z3RelationValidator::check_round_trip",
            "amari_rewrite::smt::RoundTripCertificate",
            "amari_rewrite::smt::RoundTripEvidence",
        ],
        COMPLETION_INTEGRATION => &[
            "amari_rewrite::smt::integrate_completion_candidates",
            "amari_rewrite::smt::check_completion_preservation",
            "amari_rewrite::smt::CompletionCandidateVerdict",
            "amari_rewrite::smt::CompletionPreservation",
            "amari_rewrite::smt::SolverSupport",
        ],
        SYNTHESIS_INTEGRATION => &[
            "amari_rewrite::smt::attach_synthesis_evidence",
            "amari_rewrite::smt::SynthesisIntegration",
            "amari_rewrite::smt::SynthesisEvidence",
            "amari_rewrite::smt::SolverSupport",
            "amari_rewrite::synthesis::synthesize_inverse_with_provenance",
        ],
        other => panic!("unexpected solver capability {other}"),
    }
}

fn ranked_candidate(id: &str) -> RankedCandidate {
    let target: CapabilityId = id.parse().unwrap();
    RankedCandidate {
        capability_id: target.clone(),
        path: GraphPath {
            target: target.clone(),
            source_seed: target.clone(),
            capabilities: vec![target],
            steps: Vec::new(),
            total_cost: 0.0,
        },
        components: RankingComponents {
            applicability: 1.0,
            evidence: 0.8,
            effort: 0.2,
            maturity: 1.0,
            runtime: 0.2,
            platform: 1.0,
            verification: 0.5,
            risk: 0.1,
        },
        objectives: [0.0, 0.2, 0.2, 0.0, 0.2, 0.0, 0.5, 0.1],
        confidence: 0.8,
        evidence: Vec::new(),
        validated_assumptions: Vec::new(),
    }
}

fn plan_context(project_kind: ProjectKind, statement: &str) -> PlanningContext {
    PlanningContext {
        snapshot: ProjectSnapshot {
            project_kind,
            ..empty_snapshot("solver-metadata-project")
        },
        goal: GoalSpec {
            statement: statement.to_owned(),
            constraints: Vec::new(),
        },
        probe_results: Vec::new(),
    }
}

fn feature_steps(plan: &amari_discovery::CandidatePlan) -> Vec<(String, String)> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            PlanStep::Feature {
                package, feature, ..
            } => Some((package.clone(), feature.clone())),
            _ => None,
        })
        .collect()
}

fn smt_step() -> (String, String) {
    ("amari-rewrite".to_owned(), "smt".to_owned())
}

fn completion_step() -> (String, String) {
    ("amari-rewrite".to_owned(), "completion".to_owned())
}

#[test]
fn semantic_catalog_marks_solver_capabilities_experimental_and_probe_free() {
    let catalog = Catalog::embedded().unwrap();
    let known: BTreeSet<String> = catalog
        .capabilities()
        .iter()
        .map(|capability| capability.id.to_string())
        .collect();
    for id in CAPABILITIES {
        assert!(known.contains(id), "missing solver capability {id}");
    }

    for id in CAPABILITIES {
        let record = capability(id);
        assert_eq!(
            record.stability,
            StabilityTier::Experimental,
            "{id} must carry the experimental designation"
        );
        assert_eq!(
            record.crate_refs,
            vec!["amari-rewrite".to_string()],
            "{id} must name only the rewrite crate"
        );
        assert_eq!(
            record.feature_refs,
            expected_feature_refs(id),
            "{id} must advertise exactly its documented feature gate"
        );
        assert!(
            record.probe_refs.is_empty(),
            "{id} must not claim a probe: solver validation is catalog-only"
        );
        assert!(
            !record.symbol_refs.is_empty(),
            "{id} must name the symbols it curates"
        );
        assert!(!record.aliases.is_empty(), "{id} must offer search aliases");
        assert!(
            !record.concepts.is_empty(),
            "{id} must classify its concepts"
        );
    }
}

#[test]
fn structural_catalog_resolves_every_solver_symbol_and_feature() {
    let catalog = Catalog::embedded().unwrap();
    let rewrite = catalog
        .crates()
        .iter()
        .find(|record| record.name == "amari-rewrite")
        .expect("amari-rewrite structural record");

    let default = rewrite
        .features
        .iter()
        .find(|feature| feature.name == "default")
        .expect("default feature");
    assert_eq!(
        default.enables,
        vec!["std".to_string()],
        "the default feature must not enable smt"
    );
    let smt = rewrite
        .features
        .iter()
        .find(|feature| feature.name == "smt")
        .expect("the structural catalog must record the non-default smt feature");
    for provider in ["dep:amari-z3", "dep:amari-z3-sys"] {
        assert!(
            smt.enables.iter().any(|edge| edge == provider),
            "smt must enable the dependency-managed provider {provider}: {:?}",
            smt.enables
        );
    }
    assert!(
        !smt.enables.iter().any(|edge| edge == "dep:z3"),
        "smt must not select the upstream second provider"
    );
    assert!(
        smt.enables.iter().any(|edge| edge == "std"),
        "smt must imply std: {:?}",
        smt.enables
    );
    assert!(
        !smt.enables.iter().any(|edge| edge == "completion"),
        "smt must not imply completion"
    );
    assert!(
        rewrite
            .features
            .iter()
            .any(|feature| feature.name == "completion"),
        "the structural catalog must record the completion feature"
    );
    assert!(
        rewrite
            .cfg_gates
            .iter()
            .any(|gate| gate.path == "amari_rewrite::smt" && gate.gate == "feature(\"smt\")"),
        "the structural catalog must gate the smt module on feature(\"smt\")"
    );

    let item_paths: BTreeSet<&str> = rewrite
        .items
        .iter()
        .map(|item| item.path.as_str())
        .collect();
    for id in CAPABILITIES {
        let record = capability(id);
        for symbol in required_symbols(id) {
            assert!(
                record
                    .symbol_refs
                    .iter()
                    .any(|reference| reference == symbol),
                "{id} must curate the required symbol {symbol}: {:?}",
                record.symbol_refs
            );
            assert!(
                item_paths.contains(symbol),
                "{id} references {symbol}, which the structural catalog does not record"
            );
        }
        for symbol in &record.symbol_refs {
            assert!(
                item_paths.contains(symbol.as_str()),
                "{id} references {symbol}, which the structural catalog does not record"
            );
        }
    }

    assert!(
        catalog
            .crates()
            .iter()
            .all(|record| record.name != "amari-discovery"),
        "amari-discovery must never index itself"
    );
}

#[test]
fn search_finds_each_solver_capability_by_stable_term() {
    let queries = [
        (EQUIVALENCE, "solver-backed equivalence"),
        (CONSTRAINTS, "residual constraints"),
        (ROUND_TRIP, "residual round trip"),
        (COMPLETION_INTEGRATION, "completion solver evidence"),
        (SYNTHESIS_INTEGRATION, "synthesis solver evidence"),
    ];
    for (id, query) in queries {
        let ids = result_ids(&command_json(&["discover", "search", query]));
        assert!(
            ids.iter().any(|result| result == id),
            "search for `{query}` should find {id}: {ids:?}"
        );
    }
}

#[test]
fn detail_exposes_smt_gate_and_truthful_boundaries() {
    for id in CAPABILITIES {
        let value = command_json(&["discover", "detail", id]);
        assert_eq!(value["data"]["id"], id);
        assert_eq!(
            value["data"]["stability"], "experimental",
            "{id} must render the experimental tier"
        );
        let features: Vec<String> = value["data"]["feature_refs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|feature| feature.as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            features,
            expected_feature_refs(id),
            "detail for {id} must expose its exact feature gate"
        );
        let description = value["data"]["description"].as_str().unwrap();
        match id {
            EQUIVALENCE => {
                assert!(description.contains("proved"));
                assert!(description.contains("refuted"));
                assert!(description.contains("unknown"));
                assert!(description.contains("unsatisfiable"));
            }
            CONSTRAINTS => {
                assert!(description.contains("solver-satisfiable"));
                assert!(description.contains("refuted"));
                assert!(description.contains("unknown"));
                assert!(description.contains("Core-only"));
                assert!(description.contains("unsatisfiable"));
                assert!(description.contains("unsupported-theory"));
                assert!(description.contains("not equivalence evidence"));
            }
            ROUND_TRIP => {
                assert!(description.contains("Exact replay precedes solver work"));
                assert!(description.contains("additional theory-equality obligation"));
                assert!(description.contains("Proved"));
            }
            COMPLETION_INTEGRATION => {
                assert!(description.contains("original directed system"));
                assert!(description.contains("preservation"));
                assert!(description.contains("solver support"));
            }
            SYNTHESIS_INTEGRATION => {
                assert!(description.contains("provenance-checked"));
                assert!(description.contains("synthesize_inverse_with_provenance"));
                assert!(description.contains("Base candidates are rejected"));
                assert!(description
                    .contains("Refuted and Unknown outcomes pass through without solver work"));
                assert!(description.contains("core replay"));
                assert!(description.contains("never promotes"));
            }
            other => panic!("unexpected solver capability {other}"),
        }
        let probes = value["data"]["probe_refs"].as_array().unwrap();
        assert!(
            probes.is_empty(),
            "detail for {id} must not advertise a probe: {probes:?}"
        );
    }
}

#[test]
fn graph_carries_every_required_solver_relation() {
    let expected: BTreeSet<(String, String, String)> = [
        (EQUIVALENCE, CONSTRAINTS, "supports"),
        (EQUIVALENCE, ROUND_TRIP, "supports"),
        (EQUIVALENCE, COMPLETION_INTEGRATION, "supports"),
        (EQUIVALENCE, SYNTHESIS_INTEGRATION, "supports"),
        (SYMBOLIC_PREDECESSORS, CONSTRAINTS, "supports"),
        (RESIDUAL_REPLAY, ROUND_TRIP, "produces_input_for"),
        (COMPLETION, COMPLETION_INTEGRATION, "produces_input_for"),
        (SYNTHESIS, SYNTHESIS_INTEGRATION, "supports"),
    ]
    .into_iter()
    .map(|(from, to, kind)| (from.to_owned(), to.to_owned(), kind.to_owned()))
    .collect();
    let mut actual = BTreeSet::new();
    for id in CAPABILITIES {
        for (source, target, kind) in graph_relations(&command_json(&["discover", "graph", id])) {
            if CAPABILITIES.contains(&source.as_str()) || CAPABILITIES.contains(&target.as_str()) {
                actual.insert((source, target, kind));
            }
        }
    }
    assert_eq!(
        actual, expected,
        "the complete SMT incident-relation set must match the curated data flow"
    );
}

#[test]
fn recommendation_recalls_solver_equivalence_for_validation_goal() {
    let catalog = Catalog::embedded().unwrap();
    let retriever = CandidateRetriever::default();
    let candidates = retriever
        .retrieve(
            &catalog,
            &empty_snapshot("solver-equivalence-project"),
            "solver-backed equivalence certificate for rewrite validation",
        )
        .unwrap();
    let equivalence = candidates
        .iter()
        .find(|candidate| candidate.capability_id.to_string() == EQUIVALENCE)
        .unwrap_or_else(|| {
            panic!(
                "recommendation recall must surface {EQUIVALENCE}: {:?}",
                candidates
                    .iter()
                    .map(|candidate| candidate.capability_id.to_string())
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        equivalence.retrieval_score.is_finite() && equivalence.retrieval_score > 0.0,
        "recalled equivalence must carry a finite positive retrieval score"
    );
    assert!(
        equivalence
            .matched_evidence
            .iter()
            .any(|term| term == "solver"),
        "recalled equivalence must match on the solver evidence: {:?}",
        equivalence.matched_evidence
    );
}

#[test]
fn recommendation_recalls_round_trip_and_completion_evidence() {
    let catalog = Catalog::embedded().unwrap();
    let retriever = CandidateRetriever::default();

    let round_trip = retriever
        .retrieve(
            &catalog,
            &empty_snapshot("round-trip-project"),
            "residual round-trip law validation",
        )
        .unwrap();
    let candidate = round_trip
        .iter()
        .find(|candidate| candidate.capability_id.to_string() == ROUND_TRIP)
        .unwrap_or_else(|| {
            panic!(
                "recommendation recall must surface {ROUND_TRIP}: {:?}",
                round_trip
                    .iter()
                    .map(|candidate| candidate.capability_id.to_string())
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        candidate.retrieval_score.is_finite() && candidate.retrieval_score > 0.0,
        "recalled round-trip capability must carry a finite positive retrieval score"
    );

    let completion = retriever
        .retrieve(
            &catalog,
            &empty_snapshot("completion-evidence-project"),
            "completion preservation solver evidence",
        )
        .unwrap();
    let candidate = completion
        .iter()
        .find(|candidate| candidate.capability_id.to_string() == COMPLETION_INTEGRATION)
        .unwrap_or_else(|| {
            panic!(
                "recommendation recall must surface {COMPLETION_INTEGRATION}: {:?}",
                completion
                    .iter()
                    .map(|candidate| candidate.capability_id.to_string())
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        candidate.retrieval_score.is_finite() && candidate.retrieval_score > 0.0,
        "recalled completion capability must carry a finite positive retrieval score"
    );
}

#[test]
fn direct_solver_only_plans_do_not_pull_completion_or_guidance_features() {
    let catalog = Catalog::embedded().unwrap();
    let context = plan_context(ProjectKind::RustCargo, "use solver evidence only");
    for id in [EQUIVALENCE, CONSTRAINTS, ROUND_TRIP, SYNTHESIS_INTEGRATION] {
        let plan = PlanGenerator::default()
            .generate(&catalog, &context, &ranked_candidate(id))
            .expect("solver-only plan generates");
        assert_eq!(
            feature_steps(&plan),
            vec![smt_step()],
            "{id} must pull only the smt feature"
        );
    }
}

#[test]
fn graph_derived_equivalence_plan_may_include_completion() {
    let catalog = Catalog::embedded().unwrap();
    let expander =
        CapabilityGraphExpander::new(GraphLimits::default(), RelationCostPolicy::default())
            .unwrap();
    let expansion = expander
        .expand(
            &catalog,
            &[COMPLETION_INTEGRATION.parse().unwrap()],
            &GraphConstraints::default(),
        )
        .unwrap();
    let path = expansion
        .paths
        .into_iter()
        .find(|path| path.target.to_string() == EQUIVALENCE)
        .expect("completion support reaches equivalence");
    let mut candidate = ranked_candidate(EQUIVALENCE);
    candidate.path = path;
    let context = plan_context(ProjectKind::RustCargo, "use graph-derived solver evidence");
    let plan = PlanGenerator::default()
        .generate(&catalog, &context, &candidate)
        .expect("graph-derived plan generates");
    assert_eq!(
        feature_steps(&plan),
        vec![completion_step(), smt_step(), smt_step()],
        "graph nodes explicitly contribute completion and both smt feature steps"
    );
}

#[test]
fn completion_plan_pulls_exactly_completion_and_smt() {
    let catalog = Catalog::embedded().unwrap();
    let context = plan_context(ProjectKind::RustCargo, "validate completion candidates");
    let plan = PlanGenerator::default()
        .generate(
            &catalog,
            &context,
            &ranked_candidate(COMPLETION_INTEGRATION),
        )
        .expect("completion evidence plan generates");
    assert_eq!(
        feature_steps(&plan),
        vec![completion_step(), smt_step()],
        "completion evidence must advertise completion and smt only"
    );
}

#[test]
fn catalog_probe_descriptor_set_is_unchanged_and_solver_free() {
    let catalog = Catalog::embedded().unwrap();
    let actual: BTreeSet<String> = catalog
        .probes()
        .iter()
        .map(|probe| probe.id.to_string())
        .collect();
    let expected: BTreeSet<String> = BASE_PROBE_IDS.iter().map(|id| (*id).to_owned()).collect();
    assert_eq!(
        actual, expected,
        "Task 53 is metadata only: the catalog probe descriptor set must equal the base set"
    );
    assert_eq!(catalog.probes().len(), BASE_PROBE_IDS.len());

    for probe in catalog.probes() {
        let id = probe.id.to_string();
        let schema_text = format!("{} {}", probe.input_schema, probe.output_schema);
        let capability = probe.capability_id.to_string();
        for forbidden in ["smt", "solver", "z3"] {
            assert!(
                !id.to_ascii_lowercase().contains(forbidden),
                "probe id `{id}` must not expose a solver probe"
            );
            assert!(
                !capability.to_ascii_lowercase().contains(forbidden),
                "probe `{id}` belongs to a solver capability"
            );
            assert!(
                !schema_text.to_ascii_lowercase().contains(forbidden),
                "probe `{id}` schema must not expose solver authority"
            );
        }
    }

    for id in CAPABILITIES {
        assert!(
            capability(id).probe_refs.is_empty(),
            "{id} must remain catalog-only"
        );
    }
}

#[test]
fn safe_symbolic_probes_remain_executable_and_solver_probe_is_unknown() {
    let engine = ProbeEngine::new().unwrap();
    for safe in [SAFE_REPLAY_PROBE, SAFE_ANALYSIS_PROBE, SAFE_SYMBOLIC_PROBE] {
        let id = safe.parse().unwrap();
        assert!(
            engine.is_executable(&id),
            "{safe} must stay executable; the solver prohibition is specific"
        );
    }

    let solver = SOLVER_PROBE.parse().unwrap();
    assert!(!engine.is_executable(&solver));
    match engine.execute(&solver, &json!({})) {
        Err(DiscoveryError::InvalidInput(message)) => assert_eq!(
            message, "unknown probe `amari-probe:rewrite:smt:v1`",
            "the library rejection payload must be exact"
        ),
        other => panic!("expected an unknown-probe rejection, got {other:?}"),
    }
}

#[test]
fn cli_rejects_solver_probe_with_exact_payload() {
    let temporary = TempDir::new().unwrap();
    let input = temporary.path().join("solver-probe.json");
    fs::write(&input, b"{}").unwrap();

    let output = Command::cargo_bin("amari")
        .unwrap()
        .args([
            "probe",
            "run",
            SOLVER_PROBE,
            "--input",
            input.to_str().unwrap(),
            "--json",
        ])
        .assert()
        .failure()
        .code(2)
        .get_output()
        .stderr
        .clone();
    let error: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        error,
        json!({
            "details": {"exit_code": 2},
            "kind": "invalid_input",
            "message": "invalid input: unknown probe `amari-probe:rewrite:smt:v1`"
        }),
        "the CLI solver-probe rejection payload must be exact"
    );
}

fn collect_manifest_strings(value: &toml::Value, output: &mut Vec<String>) {
    match value {
        toml::Value::String(text) => output.push(text.clone()),
        toml::Value::Array(values) => {
            for value in values {
                collect_manifest_strings(value, output);
            }
        }
        toml::Value::Table(table) => {
            for value in table.values() {
                collect_manifest_strings(value, output);
            }
        }
        _ => {}
    }
}

fn scan_dependencies(
    dependencies: Option<&toml::Value>,
    section: &str,
    inherited_packages: &BTreeMap<String, String>,
    rewrite_aliases: &mut BTreeSet<String>,
) {
    let Some(dependencies) = dependencies.and_then(toml::Value::as_table) else {
        return;
    };
    for (name, entry) in dependencies {
        if entry.as_str().is_some() {
            if name == "amari-rewrite" {
                rewrite_aliases.insert(name.clone());
            }
            continue;
        }
        let Some(table) = entry.as_table() else {
            continue;
        };
        let package = table.get("package").and_then(toml::Value::as_str);
        let inherits_workspace = table
            .get("workspace")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        let is_rewrite = if inherits_workspace {
            let Some(package) = inherited_packages.get(name) else {
                panic!(
                    "the {section} {name} dependency must not enable smt without a workspace binding"
                );
            };
            package == "amari-rewrite"
        } else {
            package.map_or(name == "amari-rewrite", |package| {
                package == "amari-rewrite"
            })
        };
        if !is_rewrite {
            continue;
        }
        rewrite_aliases.insert(name.clone());
        let has_smt = table
            .get("features")
            .and_then(toml::Value::as_array)
            .is_some_and(|features| {
                features
                    .iter()
                    .any(|feature| feature.as_str() == Some("smt"))
            });
        assert!(
            !has_smt,
            "the {section} {name} dependency must not enable smt"
        );
    }
}

fn workspace_package_bindings(value: &toml::Value) -> BTreeMap<String, String> {
    let mut bindings = BTreeMap::new();
    let Some(dependencies) = value
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(toml::Value::as_table)
    else {
        return bindings;
    };
    for (name, entry) in dependencies {
        let package = entry
            .as_table()
            .and_then(|table| table.get("package"))
            .and_then(toml::Value::as_str)
            .unwrap_or(name);
        bindings.insert(name.clone(), package.to_owned());
    }
    bindings
}

fn assert_no_smt_features(manifest: &str) {
    assert_no_smt_features_with_workspace(manifest, None);
}

fn assert_no_smt_features_with_workspace(manifest: &str, workspace_manifest: Option<&str>) {
    const DEPENDENCY_KINDS: [&str; 5] = [
        "dependencies",
        "dev-dependencies",
        "build-dependencies",
        "dev_dependencies",
        "build_dependencies",
    ];
    let value: toml::Value = toml::from_str(manifest).expect("valid discovery manifest");
    let mut inherited_packages = BTreeMap::new();
    if let Some(workspace_manifest) = workspace_manifest {
        let workspace: toml::Value =
            toml::from_str(workspace_manifest).expect("valid workspace manifest");
        scan_dependencies(
            workspace
                .get("workspace")
                .and_then(|workspace| workspace.get("dependencies")),
            "workspace.dependencies",
            &BTreeMap::new(),
            &mut BTreeSet::new(),
        );
        inherited_packages.extend(workspace_package_bindings(&workspace));
    }
    let mut rewrite_aliases = BTreeSet::new();
    scan_dependencies(
        value
            .get("workspace")
            .and_then(|workspace| workspace.get("dependencies")),
        "workspace.dependencies",
        &inherited_packages,
        &mut BTreeSet::new(),
    );
    inherited_packages.extend(workspace_package_bindings(&value));
    for kind in DEPENDENCY_KINDS {
        scan_dependencies(
            value.get(kind),
            kind,
            &inherited_packages,
            &mut rewrite_aliases,
        );
    }
    if let Some(targets) = value.get("target").and_then(toml::Value::as_table) {
        for (target, configuration) in targets {
            for kind in DEPENDENCY_KINDS {
                scan_dependencies(
                    configuration.get(kind),
                    &format!("target.{target}.{kind}"),
                    &inherited_packages,
                    &mut rewrite_aliases,
                );
            }
        }
    }

    let mut strings = Vec::new();
    if let Some(features) = value.get("features").and_then(toml::Value::as_table) {
        for definition in features.values() {
            collect_manifest_strings(definition, &mut strings);
        }
    }
    for reference in strings {
        if let Some((alias, feature)) = reference.split_once('/') {
            assert!(
                feature != "smt" || !rewrite_aliases.contains(alias.trim_end_matches('?')),
                "feature forwarding must not enable smt: {reference}"
            );
        }
    }
}

fn manifest_requires_workspace(manifest: &str) -> bool {
    fn inherits(dependencies: Option<&toml::Value>) -> bool {
        dependencies
            .and_then(toml::Value::as_table)
            .is_some_and(|dependencies| {
                dependencies.values().any(|entry| {
                    entry
                        .as_table()
                        .and_then(|table| table.get("workspace"))
                        .and_then(toml::Value::as_bool)
                        == Some(true)
                })
            })
    }

    const KINDS: [&str; 5] = [
        "dependencies",
        "dev-dependencies",
        "build-dependencies",
        "dev_dependencies",
        "build_dependencies",
    ];
    let value: toml::Value = toml::from_str(manifest).expect("valid member manifest");
    if KINDS.into_iter().any(|kind| inherits(value.get(kind))) {
        return true;
    }
    value
        .get("target")
        .and_then(toml::Value::as_table)
        .is_some_and(|targets| {
            targets.values().any(|configuration| {
                KINDS
                    .into_iter()
                    .any(|kind| inherits(configuration.get(kind)))
            })
        })
}

fn cargo_membership(metadata: &Value, current: &std::path::Path) -> Result<bool, String> {
    let members = metadata
        .get("workspace_members")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("Cargo metadata omitted workspace_members"))?;
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("Cargo metadata omitted packages"))?;
    let mut member_id = None;
    for package in packages {
        let path = package
            .get("manifest_path")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("Cargo package omitted manifest_path"))?;
        let canonical = std::path::Path::new(path)
            .canonicalize()
            .map_err(|error| format!("cannot canonicalize package manifest {path}: {error}"))?;
        if canonical == current {
            let id = package
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| String::from("Cargo member package omitted its id"))?;
            if let Some(existing) = member_id {
                if existing != id {
                    return Err(format!(
                        "conflicting Cargo package ids for {}: {existing} and {id}",
                        current.display()
                    ));
                }
            } else {
                member_id = Some(id);
            }
        }
    }
    let member_id = member_id.ok_or_else(|| {
        String::from("Cargo metadata did not include the member package manifest")
    })?;
    let member_ids: BTreeSet<&str> = members
        .iter()
        .map(|member| {
            member
                .as_str()
                .ok_or_else(|| String::from("Cargo workspace_members contained a non-string id"))
        })
        .collect::<Result<_, _>>()?;
    Ok(member_ids.contains(member_id))
}

fn parent_workspace_manifest(_member_manifest: &str) -> Result<Option<String>, String> {
    let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let current = manifest_path
        .canonicalize()
        .map_err(|error| format!("cannot canonicalize member manifest: {error}"))?;
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(&manifest_path)
        .output()
        .map_err(|error| format!("cannot execute Cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid Cargo metadata: {error}"))?;
    let workspace_root = metadata
        .get("workspace_root")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("Cargo metadata omitted workspace_root"))?;
    let workspace_manifest = std::path::Path::new(workspace_root)
        .join("Cargo.toml")
        .canonicalize()
        .map_err(|error| format!("cannot canonicalize workspace manifest: {error}"))?;
    if !cargo_membership(&metadata, &current)? {
        return Ok(None);
    }
    fs::read_to_string(workspace_manifest)
        .map(Some)
        .map_err(|error| format!("cannot read workspace manifest: {error}"))
}

#[test]
fn discovery_never_enables_or_forwards_rewrite_smt() {
    let member = include_str!("../Cargo.toml");
    match parent_workspace_manifest(member) {
        Ok(Some(workspace)) => {
            assert_no_smt_features(&workspace);
            assert_no_smt_features_with_workspace(member, Some(&workspace));
        }
        Ok(None) => {
            assert!(
                !manifest_requires_workspace(member),
                "a standalone member with workspace inheritance requires its actual workspace manifest"
            );
            assert_no_smt_features(member);
        }
        Err(error) => panic!("cannot determine the member's actual workspace: {error}"),
    }
    let manifest = include_str!("../Cargo.toml").to_ascii_lowercase();
    assert!(
        !manifest.contains("z3"),
        "amari-discovery must not depend on, or textually forward, the solver"
    );
}

#[test]
fn cargo_membership_rejects_conflicting_ids_in_either_order() {
    let current = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("Cargo.toml")
        .canonicalize()
        .unwrap();
    let path = current.to_string_lossy().to_string();
    for packages in [
        json!([
            {"id": "member-a", "manifest_path": path},
            {"id": "member-b", "manifest_path": path}
        ]),
        json!([
            {"id": "member-b", "manifest_path": path},
            {"id": "member-a", "manifest_path": path}
        ]),
    ] {
        let metadata = json!({
            "workspace_members": ["member-a"],
            "packages": packages,
        });
        let error = cargo_membership(&metadata, &current)
            .expect_err("conflicting package ids must be rejected in either order");
        assert!(
            error.contains("conflicting Cargo package ids"),
            "unexpected metadata error: {error}"
        );
    }
}

#[test]
fn manifest_guard_rejects_direct_and_nested_smt_forwarding() {
    let direct = r#"
[dependencies]
amari-rewrite = { workspace = true, features = ["smt"] }
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(direct))
        .expect_err("a direct smt feature must be rejected");
    let message = error
        .downcast_ref::<String>()
        .expect("a formatted feature rejection");
    assert!(
        message.contains("without a workspace binding"),
        "missing bindings need their specific diagnostic: {message}"
    );

    let nested = r#"
[workspace.dependencies]
amari-rewrite = { path = "amari-rewrite", features = ["smt"] }
[dependencies]
amari-rewrite = { workspace = true, features = ["completion"] }
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(nested))
        .expect_err("an inherited workspace smt feature must be rejected");
    let message = error
        .downcast_ref::<String>()
        .expect("a formatted feature rejection");
    assert!(
        message.contains("workspace.dependencies amari-rewrite dependency must not enable smt"),
        "unexpected rejection: {message}"
    );

    let forwarded = r#"
[dependencies]
amari-rewrite = { features = ["completion"] }
[features]
ai = ["amari-rewrite/smt"]
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(forwarded))
        .expect_err("a feature forward must be rejected");
    let message = error
        .downcast_ref::<String>()
        .expect("a formatted feature rejection");
    assert!(
        message.contains("feature forwarding must not enable smt"),
        "unexpected rejection: {message}"
    );
}

#[test]
fn manifest_guard_rejects_target_renamed_and_weak_smt_forwarding() {
    let target = r#"
[workspace.dependencies]
amari-rewrite = { path = "amari-rewrite" }
[target.'cfg(unix)'.dependencies]
amari-rewrite = { workspace = true, features = ["smt"] }
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(target))
        .expect_err("target-specific smt activation must be rejected");
    let message = error.downcast_ref::<String>().expect("target rejection");
    assert!(
        message
            .contains("target.cfg(unix).dependencies amari-rewrite dependency must not enable smt")
            && !message.contains("without a workspace binding"),
        "a valid target binding must be rejected specifically for smt: {message}"
    );

    let renamed = r#"
[dependencies]
rewrite = { package = "amari-rewrite", features = ["smt"] }
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(renamed))
        .expect_err("renamed smt activation must be rejected");
    let message = error.downcast_ref::<String>().expect("renamed rejection");
    assert!(
        message.contains("dependencies rewrite dependency must not enable smt"),
        "unexpected rejection: {message}"
    );

    let weak = r#"
[dependencies]
rewrite = { package = "amari-rewrite" }
[features]
ai = ["rewrite?/smt"]
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(weak))
        .expect_err("weak smt forwarding must be rejected");
    let message = error.downcast_ref::<String>().expect("weak rejection");
    assert!(
        message.contains("feature forwarding must not enable smt: rewrite?/smt"),
        "unexpected rejection: {message}"
    );
}

#[test]
fn manifest_guard_resolves_workspace_aliases_and_legacy_tables() {
    let workspace = r#"
[workspace.dependencies]
amari_rewrite = { package = "amari-rewrite", path = "amari-rewrite", version = "0.24.1" }
"#;
    let inherited = r#"
[dependencies]
amari_rewrite = { workspace = true, features = ["completion", "smt"] }
"#;
    let error = std::panic::catch_unwind(|| {
        assert_no_smt_features_with_workspace(inherited, Some(workspace))
    })
    .expect_err("inherited alias activation must be rejected");
    let message = error.downcast_ref::<String>().expect("alias rejection");
    assert!(
        message.contains("dependencies amari_rewrite dependency must not enable smt"),
        "unexpected rejection: {message}"
    );

    let forwarded = r#"
[dependencies]
amari_rewrite = { workspace = true, features = ["completion"] }
[features]
ai = ["amari_rewrite/smt"]
"#;
    let error = std::panic::catch_unwind(|| {
        assert_no_smt_features_with_workspace(forwarded, Some(workspace))
    })
    .expect_err("inherited alias forwarding must be rejected");
    let message = error.downcast_ref::<String>().expect("forward rejection");
    assert!(
        message.contains("feature forwarding must not enable smt: amari_rewrite/smt"),
        "unexpected rejection: {message}"
    );

    let locally_shadowed = r#"
[dependencies]
rw = { package = "another-crate", features = ["smt"] }
[features]
ai = ["rw/smt"]
"#;
    let shadow_workspace = r#"
[workspace.dependencies]
rw = { package = "amari-rewrite", path = "amari-rewrite" }
"#;
    assert_no_smt_features_with_workspace(locally_shadowed, Some(shadow_workspace));
    assert_no_smt_features(&format!("{shadow_workspace}{locally_shadowed}"));

    let canonical_shadow = r#"
[workspace.dependencies]
amari-rewrite = { package = "amari-rewrite", path = "amari-rewrite" }
[dependencies]
amari-rewrite = { package = "another-crate", features = ["smt"] }
[features]
ai = ["amari-rewrite/smt"]
"#;
    assert_no_smt_features(canonical_shadow);

    let shorthand = r#"
[dependencies]
amari-rewrite = "0.24.1"
[features]
ai = ["amari-rewrite/smt"]
"#;
    let error = std::panic::catch_unwind(|| assert_no_smt_features(shorthand))
        .expect_err("string shorthand must bind the forwarding alias");
    let message = error.downcast_ref::<String>().expect("shorthand rejection");
    assert!(
        message.contains("feature forwarding must not enable smt: amari-rewrite/smt"),
        "unexpected rejection: {message}"
    );

    let inherited_shadow_workspace = r#"
[workspace.dependencies]
amari-rewrite = { package = "another-crate", path = "another-crate" }
"#;
    let inherited_shadow_member = r#"
[dependencies]
amari-rewrite = { workspace = true, features = ["smt"] }
[features]
ai = ["amari-rewrite/smt"]
"#;
    assert_no_smt_features_with_workspace(
        inherited_shadow_member,
        Some(inherited_shadow_workspace),
    );

    assert!(
        !manifest_requires_workspace("[package.metadata]\nworkspace = true\n"),
        "standalone metadata is not Cargo dependency inheritance"
    );

    for kind in ["dev_dependencies", "build_dependencies"] {
        let manifest = format!(
            "[{kind}]\namari-rewrite = {{ package = \"amari-rewrite\", features = [\"smt\"] }}\n"
        );
        let error = std::panic::catch_unwind(|| assert_no_smt_features(&manifest))
            .expect_err("legacy dependency table must be rejected");
        let message = error.downcast_ref::<String>().expect("legacy rejection");
        assert!(
            message.contains(&format!(
                "{kind} amari-rewrite dependency must not enable smt"
            )),
            "unexpected rejection: {message}"
        );
    }
}

#[test]
fn catalog_human_text_has_no_raw_solver_or_native_details() {
    for id in CAPABILITIES {
        let record = capability(id);
        let mut text = format!(
            "{} {} {} {}",
            record.name,
            record.description,
            record.aliases.join(" "),
            record.concepts.join(" ")
        )
        .to_ascii_lowercase();
        text.push(' ');
        for forbidden in [
            "z3",
            "z3-src",
            "libz3",
            "cmake",
            "gh-release",
            "target/",
            "/home/",
            "/tmp/",
            "model text",
            "diagnostic",
            "native",
            "dlopen",
            "download",
            "external process",
            "executable",
        ] {
            assert!(
                !text.contains(forbidden),
                "{id} exposes raw solver/native detail `{forbidden}`: {text}"
            );
        }
    }
}
