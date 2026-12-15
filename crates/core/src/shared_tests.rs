//! Shared preparations preserve the owned API, strict policy and source isolation.
use super::*;
use serde_json::{json, Value};
fn source() -> Value {
    json!({"url":"urn:shared","version":"1","content":"complete","caseSensitive":false,"hierarchyMeaning":"is-a","concept":[{"code":"Root","concept":[{"code":"Alpha","display":"Alpha"},{"code":"Beta","display":"Beta"}]}]})
}
fn snapshot() -> (Snapshot, Canonical) {
    let root = Canonical::parse("urn:shared:set", None).unwrap();
    let mut snapshot = Snapshot::default();
    snapshot.value_sets.insert(root.clone(),serde_json::from_value(json!({"include":[{"system":"urn:shared","filter":[{"property":"concept","op":"is-a","value":"root"}]}],"exclude":[{"system":"urn:shared","concept":[{"code":"beta"}]}]})).unwrap());
    (snapshot, root)
}
#[test]
fn shared_prepared_sources_match_owned_composition_without_retaining_or_mutating_the_view() {
    let (mut snapshot, root) = snapshot();
    let key = Canonical::parse("urn:shared", None).unwrap();
    snapshot.systems.insert(
        key.clone(),
        PreparedSystem::prepare_for_r4(serde_json::from_value(source()).unwrap()).unwrap(),
    );
    let expected =
        serde_json::to_value(snapshot.expand(&root).unwrap().values().collect::<Vec<_>>()).unwrap();
    let prepared = Arc::new(snapshot.systems.remove(&key).unwrap());
    let shared = SharedSystems::from([(key, prepared.clone())]);
    let count = Arc::strong_count(&prepared);
    for _ in 0..4 {
        let result = snapshot.expand_with_shared(&root, &shared).unwrap();
        assert_eq!(
            serde_json::to_value(result.values().collect::<Vec<_>>()).unwrap(),
            expected
        );
        let plan = PreparedValueSet::prepare_with_shared(&snapshot, &root, &shared).unwrap();
        assert_eq!(
            plan.find("urn:shared", Some("1"), "ALPHA").unwrap().code,
            "Alpha"
        );
        assert!(plan.find("urn:shared", None, "Beta").is_none());
        assert_eq!(Arc::strong_count(&prepared), count);
    }
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..16 {
                    assert_eq!(
                        snapshot.expand_with_shared(&root, &shared).unwrap().len(),
                        2
                    );
                }
            });
        }
    });
    let index = prepared.code_index();
    assert!(index.complete());
    assert_eq!(index.resolve("ALPHA"), Some("Alpha"));
    assert_eq!(index.resolve("Beta"), Some("Beta"));
    assert_eq!(Arc::strong_count(&prepared), count);
    assert_eq!(prepared.concepts.len(), 3);
}
#[test]
fn shared_source_admission_preserves_strict_lifecycle_and_partial_coverage_errors() {
    for mode in [
        "valid",
        "undeclared",
        "unknown",
        "custom",
        "date",
        "conflict",
        "fragment",
    ] {
        let mut value = json!({"url":"urn:shared","version":"1","content":"complete","property":[{"code":"status","uri":"http://hl7.org/fhir/concept-properties#status","type":"code"}],"concept":[{"code":"Alpha","property":[{"code":"status","valueCode":"retired"}]}]});
        match mode {
            "undeclared" => {
                value.as_object_mut().unwrap().remove("property");
            }
            "unknown" => value["concept"][0]["property"][0]["valueCode"] = json!("unknown-state"),
            "custom" => value["property"][0]["uri"] = json!("urn:custom-status"),
            "date" => value["concept"][0]["property"]
                .as_array_mut()
                .unwrap()
                .push(json!({"code":"retirementDate","valueDateTime":"2026-01-01"})),
            "conflict" => value["concept"][0]["property"]
                .as_array_mut()
                .unwrap()
                .push(json!({"code":"inactive","valueBoolean":false})),
            "fragment" => value["content"] = json!("fragment"),
            _ => {}
        }
        let strict = PreparedSystem::prepare_for_r4(serde_json::from_value(value.clone()).unwrap())
            .map(|_| ());
        let lookup =
            PreparedSystem::prepare_for_r4_source(serde_json::from_value(value).unwrap()).unwrap();
        assert!(
            lookup.concept("Alpha").is_some(),
            "Lookup remains available for well-typed opaque lifecycle metadata"
        );
        assert_eq!(
            strict.as_ref().err().map(ToString::to_string),
            lookup.require_r4_composition().err().map(|e| e.to_string()),
            "{mode}"
        );
        let mut snapshot = Snapshot::default();
        let root = Canonical::parse("urn:set", None).unwrap();
        snapshot.value_sets.insert(
            root.clone(),
            serde_json::from_value(json!({"include":[{"system":"urn:shared"}]})).unwrap(),
        );
        let shared = SharedSystems::from([(
            Canonical::parse("urn:shared", None).unwrap(),
            Arc::new(lookup),
        )]);
        assert_eq!(
            snapshot.expand_with_shared(&root, &shared).is_ok(),
            mode == "valid",
            "{mode}"
        );
    }
}
#[test]
fn shared_source_views_reject_duplicate_identity_and_preserve_grammar_projection_restrictions() {
    let (mut snapshot, root) = snapshot();
    let key = Canonical::parse("urn:shared", None).unwrap();
    let prepared = Arc::new(
        PreparedSystem::prepare_for_r4(serde_json::from_value(source()).unwrap()).unwrap(),
    );
    for bad in [
        Canonical::parse("urn:other", None).unwrap(),
        Canonical::parse("urn:shared", Some("2")).unwrap(),
    ] {
        assert!(snapshot
            .expand_with_shared(&root, &SharedSystems::from([(bad, prepared.clone())]))
            .is_err());
    }
    snapshot.systems.insert(
        key.clone(),
        PreparedSystem::prepare_for_r4(serde_json::from_value(source()).unwrap()).unwrap(),
    );
    assert!(snapshot
        .expand_with_shared(&root, &SharedSystems::from([(key, prepared)]))
        .is_err());
    let mut snapshot = Snapshot::default();
    let units = Canonical::parse(ucum::SYSTEM, None).unwrap();
    let prepared=ucum::UcumProvider::prepare_explicit(serde_json::from_value(json!({"url":ucum::SYSTEM,"version":ucum::VERSION,"content":"fragment","concept":[{"code":"mg"}]})).unwrap()).unwrap();
    let shared = SharedSystems::from([(units, Arc::new(prepared))]);
    snapshot.value_sets.insert(
        root.clone(),
        serde_json::from_value(
            json!({"include":[{"system":ucum::SYSTEM,"concept":[{"code":"mg"}]}]}),
        )
        .unwrap(),
    );
    assert_eq!(
        snapshot.expand_with_shared(&root, &shared).unwrap().len(),
        1
    );
    snapshot.value_sets.insert(
        root.clone(),
        serde_json::from_value(json!({"include":[{"system":ucum::SYSTEM}]})).unwrap(),
    );
    assert!(snapshot.expand_with_shared(&root, &shared).is_err());
    assert!(!shared.values().next().unwrap().code_index().complete());
}
#[test]
fn shared_and_owned_views_keep_aggregate_resource_and_concept_admission() {
    let mut snapshot = Snapshot::default();
    let root = Canonical::parse("urn:set", None).unwrap();
    snapshot.value_sets.insert(
        root.clone(),
        serde_json::from_value(json!({"include":[{"system":"urn:shared"}]})).unwrap(),
    );
    let mut shared = SharedSystems::new();
    for n in 0..MAX_RESOURCES {
        let url = format!("urn:limit:{n}");
        let source = json!({"url":url,"version":"1","content":"complete","concept":[{"code":"A"}]});
        shared.insert(
            Canonical::parse(&url, None).unwrap(),
            Arc::new(
                PreparedSystem::prepare_for_r4(serde_json::from_value(source).unwrap()).unwrap(),
            ),
        );
    }
    assert!(snapshot
        .expand_with_shared(&root, &shared)
        .unwrap_err()
        .to_string()
        .contains("resource limit"));
    let definition = |edition: &str| CodeSystem {
        url: "urn:shared".into(),
        version: Some(edition.into()),
        content: "complete".into(),
        case_sensitive: Some(true),
        hierarchy_meaning: None,
        property: vec![],
        concept: (0..50_001)
            .map(|n| Concept {
                code: format!("C{n}"),
                display: None,
                definition: None,
                designation: vec![],
                property: vec![],
                concept: vec![],
            })
            .collect(),
    };
    let system = Arc::new(PreparedSystem::prepare_for_r4(definition("1")).unwrap());
    let shared = SharedSystems::from([
        (
            Canonical::parse("urn:shared", None).unwrap(),
            system.clone(),
        ),
        (Canonical::parse("urn:shared", Some("1")).unwrap(), system),
    ]);
    assert!(snapshot
        .expand_with_shared(&root, &shared)
        .unwrap_err()
        .to_string()
        .contains("concept limit"));

    // Narrow selections do not reduce the number of input concepts.
    let first = Canonical::parse("urn:shared", Some("1")).unwrap();
    let first_system = shared[&first].clone();
    drop(shared);
    snapshot
        .systems
        .insert(first, Arc::try_unwrap(first_system).unwrap());
    snapshot.systems.insert(
        Canonical::parse("urn:shared", Some("2")).unwrap(),
        PreparedSystem::prepare_for_r4(definition("2")).unwrap(),
    );
    snapshot.value_sets.insert(
        root.clone(),
        serde_json::from_value(json!({
            "include":[
                {"system":"urn:shared","version":"1","concept":[{"code":"C0"}]},
                {"system":"urn:shared","version":"2","concept":[{"code":"C0"}]}
            ]
        }))
        .unwrap(),
    );
    assert!(
        matches!(snapshot.expand(&root),Err(Error(reason)) if reason.contains("concept limit"))
    );
}

#[test]
fn owned_snapshot_counts_the_root_and_every_pinned_source() {
    let root = Canonical::parse("urn:set", None).unwrap();
    let mut state = Snapshot::default();
    let mut include = Vec::new();
    for n in 1..=MAX_RESOURCES {
        let version = n.to_string();
        let mut resource = source();
        resource["version"] = json!(version);
        state.systems.insert(
            Canonical::parse("urn:shared", Some(&version)).unwrap(),
            PreparedSystem::prepare_for_r4(serde_json::from_value(resource).unwrap()).unwrap(),
        );
        include.push(json!({"system":"urn:shared","version":version}));
        if n == MAX_RESOURCES - 1 {
            state.value_sets.insert(
                root.clone(),
                serde_json::from_value(json!({"include":include})).unwrap(),
            );
            assert_eq!(state.expand(&root).unwrap().len(), 3 * n);
        }
    }
    state.value_sets.insert(
        root.clone(),
        serde_json::from_value(json!({"include":include})).unwrap(),
    );
    assert!(matches!(state.expand(&root),Err(Error(reason)) if reason.contains("resource limit")));
}

#[test]
fn owned_lookup_sources_cannot_bypass_composition_checks_through_an_import() {
    let key = Canonical::parse("urn:shared", None).unwrap();
    let root = Canonical::parse("urn:root", None).unwrap();
    let system = json!({
        "url":"urn:shared","version":"1","content":"complete",
        "property":[{"code":"life","uri":"http://hl7.org/fhir/concept-properties#status","type":"code"}],
        "concept":[{"code":"active"},{"code":"old","property":[{"code":"life","valueCode":"retired"}]}]
    });
    for mode in ["complete", "fragment", "conflict", "opaque"] {
        let mut value = system.clone();
        match mode {
            "fragment" => value["content"] = json!("fragment"),
            "conflict" => value["concept"][1]["property"]
                .as_array_mut()
                .unwrap()
                .push(json!({"code":"inactive","valueBoolean":false})),
            "opaque" => value["concept"][1]["property"][0]["valueCode"] = json!("unknown-state"),
            _ => {}
        }
        let prepared =
            PreparedSystem::prepare_for_r4_source(serde_json::from_value(value.clone()).unwrap())
                .unwrap();
        assert!(prepared.concept("old").is_some());
        let mut state = Snapshot::default();
        state.value_sets.insert(
            root.clone(),
            serde_json::from_value(
                json!({"inactive":false,"include":[{"valueSet":["urn:import"]}]}),
            )
            .unwrap(),
        );
        state.value_sets.insert(
            Canonical::parse("urn:import", None).unwrap(),
            serde_json::from_value(json!({"include":[{"system":"urn:shared"}]})).unwrap(),
        );
        state.systems.insert(key.clone(), prepared);
        let plan = PreparedValueSet::prepare(&state, &root);
        match PreparedSystem::prepare_for_r4(serde_json::from_value(value).unwrap()) {
            Ok(_) => assert_eq!(
                plan.unwrap()
                    .values()
                    .map(|m| m.code.as_str())
                    .collect::<Vec<_>>(),
                ["active"]
            ),
            Err(err) => assert_eq!(plan.err().map(|e| e.0), Some(err.0), "{mode}"),
        }
    }
}

#[test]
fn owned_sources_cannot_satisfy_a_different_system_or_version() {
    for (url, version) in [("urn:other", "1"), ("urn:shared", "2")] {
        let mut state = Snapshot::default();
        let root = Canonical::parse("urn:set", None).unwrap();
        state.value_sets.insert(
            root.clone(),
            serde_json::from_value(json!({"include":[{"system":url,"version":version}]})).unwrap(),
        );
        state.systems.insert(
            Canonical::parse(url, Some(version)).unwrap(),
            PreparedSystem::prepare_for_r4(serde_json::from_value(source()).unwrap()).unwrap(),
        );
        assert!(state.expand(&root).is_err(), "{url}|{version}");
    }
}
