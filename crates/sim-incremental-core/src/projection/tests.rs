// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::{collections::BTreeSet, sync::Arc};

use sim_kernel::{ContentId, Datum};

use super::*;

fn datum_id(value: &str) -> ContentId {
    Datum::String(value.to_owned()).content_id().unwrap()
}

fn fact(value: &str, envelope: &str) -> ObservedFact {
    ObservedFact {
        semantic: Datum::String(value.to_owned()),
        envelope: Some(Datum::String(envelope.to_owned())),
    }
}

struct ExactShape(ContentId);

impl ConfigShapeVerifier for ExactShape {
    fn verify(&self, shape: &ContentId, config: &Datum) -> Result<(), String> {
        if shape != &self.0 {
            return Err("unknown Shape".to_owned());
        }
        if !matches!(config, Datum::String(value) if value == "checked") {
            return Err("config does not match projection/test-config-v1".to_owned());
        }
        Ok(())
    }
}

struct FirstFactProvider {
    kind: ProjectionKindRef,
    shape: ContentId,
    omit_dependency: bool,
}

impl ProjectionProvider for FirstFactProvider {
    fn kind(&self) -> &ProjectionKindRef {
        &self.kind
    }

    fn config_shape(&self) -> &ContentId {
        &self.shape
    }

    fn project(
        &self,
        inputs: &ProjectionInputs,
        _config: &Datum,
    ) -> Result<ProjectionOutput, ProjectionError> {
        let (id, value) = inputs
            .iter()
            .next()
            .ok_or(ProjectionError::BudgetExceeded("test input"))?;
        Ok(ProjectionOutput {
            value: value.clone(),
            dependencies: if self.omit_dependency {
                BTreeSet::new()
            } else {
                BTreeSet::from([id.clone()])
            },
        })
    }
}

fn policy(facts: &[&str], confinement: bool) -> ProjectorPolicy {
    ProjectorPolicy {
        input_shape: datum_id("input-shape"),
        reads: DeclaredInputSelector::new(facts.iter().map(|value| FactId::new(*value).unwrap())),
        imports: DeterministicImportManifest::default(),
        execution: ExecutionSemantics {
            id: "projection/native-v1".to_owned(),
            canonical_nan: true,
            canonical_collections: true,
            fresh_instance: true,
        },
        budgets: ProjectionBudget {
            max_inputs: 16,
            max_output_bytes: 4096,
            max_fuel: 1_000_000,
            max_memory_bytes: 1024 * 1024,
        },
        requires_confinement: confinement,
    }
}

fn checker_owner() -> sim_conformance_core::OwnerBindingId {
    sim_conformance_core::OwnerBindingId::from_text("projection/test-owner").unwrap()
}

fn fixture(
    omit_dependency: bool,
    grant_admission: bool,
) -> (ProjectionRegistry, ContentId, ContentId, FederatedClosure) {
    let shape = datum_id("shape");
    let code = datum_id("provider-code");
    let kind = ProjectionKindRef::new("test/first-fact-v1").unwrap();
    let mut registry = ProjectionRegistry::new();
    registry
        .register(
            PackageIdentity {
                name: "test-provider".to_owned(),
                version: "1.0.0".to_owned(),
                code: code.clone(),
            },
            Arc::new(FirstFactProvider {
                kind: kind.clone(),
                shape: shape.clone(),
                omit_dependency,
            }),
        )
        .unwrap();
    if grant_admission {
        registry
            .admit_bootstrap_native(
                &kind,
                checker_owner(),
                code.clone(),
                datum_id("dependencies"),
            )
            .unwrap();
    }
    let closure = FederatedClosure::seal(
        [
            FactId::new("fact/a").unwrap(),
            FactId::new("fact/b").unwrap(),
        ],
        [
            OwnerProjectionGraph::new(
                "owner/a",
                [(
                    ConclusionId::new("conclusion/a").unwrap(),
                    BTreeSet::from([FactId::new("fact/a").unwrap()]),
                )],
            )
            .unwrap(),
            OwnerProjectionGraph::new(
                "owner/b",
                [(
                    ConclusionId::new("conclusion/b").unwrap(),
                    BTreeSet::from([FactId::new("fact/b").unwrap()]),
                )],
            )
            .unwrap(),
        ],
    )
    .unwrap();
    (registry, shape, code, closure)
}

fn spec(shape: ContentId, code: ContentId) -> ProjectionSpec {
    ProjectionSpec {
        id: datum_id("projection-request"),
        kind: ProjectionKindRef::new("test/first-fact-v1").unwrap(),
        config: Datum::String("checked".to_owned()),
        config_shape: shape,
        provider: PackageIdentity {
            name: "test-provider".to_owned(),
            version: "1.0.0".to_owned(),
            code,
        },
    }
}

#[test]
fn loaded_provider_needs_no_central_kind_enum_and_explains_exact_closure() {
    let (registry, shape, code, closure) = fixture(false, true);
    assert_eq!(
        registry
            .kinds()
            .map(ProjectionKindRef::as_str)
            .collect::<Vec<_>>(),
        ["test/first-fact-v1"]
    );
    let world = ObservedWorld::new([
        (FactId::new("fact/a").unwrap(), fact("alpha", "attempt 1")),
        (FactId::new("fact/b").unwrap(), fact("beta", "attempt 1")),
    ])
    .unwrap();
    let policy = policy(&["fact/a"], false);
    let result = ProjectionEngine::new(&registry, &ExactShape(shape.clone()), &closure)
        .project(&world, &spec(shape, code.clone()), &policy, None)
        .unwrap();
    assert!(result.projector_qualification.is_trusted_native());
    assert_eq!(result.projection, Datum::String("alpha".to_owned()));
    assert_eq!(
        result.affected,
        [ConclusionId::new("conclusion/a").unwrap()]
    );
    assert_eq!(result.explanations.len(), 1);
    assert_eq!(
        result.explanations[0].path,
        ["owner/owner/a", "conclusion/conclusion/a", "fact/fact/a"]
    );
}

#[test]
fn envelopes_do_not_change_digest_but_semantic_input_does() {
    let (registry, shape, code, closure) = fixture(false, true);
    let project = |semantic: &str, envelope: &str| {
        let world =
            ObservedWorld::new([(FactId::new("fact/a").unwrap(), fact(semantic, envelope))])
                .unwrap();
        let policy = policy(&["fact/a"], false);
        ProjectionEngine::new(&registry, &ExactShape(shape.clone()), &closure)
            .project(&world, &spec(shape.clone(), code.clone()), &policy, None)
            .unwrap()
            .digest
    };
    assert_eq!(project("same", "host/a"), project("same", "host/b"));
    assert_ne!(project("same", "host/a"), project("changed", "host/a"));
}

#[test]
fn undeclared_access_and_shape_fail_for_distinct_reasons() {
    let (registry, shape, code, closure) = fixture(true, true);
    let world = ObservedWorld::new([(FactId::new("fact/a").unwrap(), fact("alpha", "diagnostic"))])
        .unwrap();
    let policy = policy(&["fact/a"], false);
    let shapes = ExactShape(shape.clone());
    let engine = ProjectionEngine::new(&registry, &shapes, &closure);
    assert!(matches!(
        engine.project(&world, &spec(shape.clone(), code.clone()), &policy, None),
        Err(ProjectionError::UndeclaredAccess { .. })
    ));
    let mut wrong = spec(shape, code);
    wrong.config_shape = datum_id("other-shape");
    assert_eq!(
        engine.project(&world, &wrong, &policy, None),
        Err(ProjectionError::ConfigShapeMismatch)
    );
}

#[test]
fn native_purity_requires_review_and_bwrap_is_separate() {
    let policy = policy(&["fact/a"], true);
    let declared = datum_id("native-proc-read-mutant");
    let loaded = datum_id("native-proc-read-mutant-different-build");
    let dependencies = datum_id("deps");
    assert_eq!(
        bootstrap_native_source(checker_owner(), declared, &loaded, &dependencies).unwrap_err(),
        QualificationError::NativeCodeMismatch
    );

    let (registry, shape, code, closure) = fixture(false, true);
    let world = ObservedWorld::new([(FactId::new("fact/a").unwrap(), fact("alpha", "diagnostic"))])
        .unwrap();
    let shapes = ExactShape(shape.clone());
    let engine = ProjectionEngine::new(&registry, &shapes, &closure);
    assert!(matches!(
        engine.project(&world, &spec(shape.clone(), code.clone()), &policy, None),
        Err(ProjectionError::UnavailableConfinement(_))
    ));
    assert!(matches!(
        engine.project(
            &world,
            &spec(shape, code),
            &policy,
            Some(ConfinementEvidence {
                membrane: "bwrap".to_owned(),
                policy: datum_id("bwrap-policy"),
                live: false,
            }),
        ),
        Err(ProjectionError::UnavailableConfinement(_))
    ));
}

#[test]
fn never_admitted_and_forged_loaded_identity_are_both_refused() {
    // Never granted bootstrap admission: no caller-suppliable qualification
    // exists to work around that anymore, so this is the only way to
    // reach `UnqualifiedProjector` now.
    let (registry, shape, code, closure) = fixture(false, false);
    let world =
        ObservedWorld::new([(FactId::new("fact/a").unwrap(), fact("alpha", "host/a"))]).unwrap();
    let policy = policy(&["fact/a"], false);
    let shapes = ExactShape(shape.clone());
    let engine = ProjectionEngine::new(&registry, &shapes, &closure);
    assert!(matches!(
        engine.project(&world, &spec(shape.clone(), code), &policy, None),
        Err(ProjectionError::UnqualifiedProjector(_))
    ));

    // Admitted this time, but the spec declares a code identity that
    // differs from what the registry actually has loaded.
    let (registry, shape, code, closure) = fixture(false, true);
    let shapes = ExactShape(shape.clone());
    let engine = ProjectionEngine::new(&registry, &shapes, &closure);
    let mut forged = spec(shape, code);
    forged.provider.code = datum_id("forged-code");
    assert_eq!(
        engine.project(&world, &forged, &policy, None),
        Err(ProjectionError::CodeIdentityMismatch)
    );
}

const WASM_HEADER: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

fn wasm_import(module: &str, name: &str) -> Vec<u8> {
    let mut payload = vec![1];
    payload.push(u8::try_from(module.len()).unwrap());
    payload.extend(module.as_bytes());
    payload.push(u8::try_from(name.len()).unwrap());
    payload.extend(name.as_bytes());
    payload.extend_from_slice(&[0x00, 0x00]);
    let mut bytes = WASM_HEADER.to_vec();
    bytes.push(0x02);
    bytes.push(u8::try_from(payload.len()).unwrap());
    bytes.extend(payload);
    bytes
}

fn wasm_runtime(canonical_collections: bool, fresh_instance: bool) -> QualifiedRuntime {
    QualifiedRuntime {
        code: datum_id("wasm-runtime"),
        semantics: ExecutionSemantics {
            id: "projection/wasm-v1".to_owned(),
            canonical_nan: true,
            canonical_collections,
            fresh_instance,
        },
    }
}

fn datum_has_string(datum: &Datum, needle: &str) -> bool {
    match datum {
        Datum::String(value) => value == needle,
        Datum::Vector(items) => items.iter().any(|item| datum_has_string(item, needle)),
        Datum::Node { fields, .. } => fields
            .iter()
            .any(|(_, value)| datum_has_string(value, needle)),
        _ => false,
    }
}

#[test]
fn the_baseline_installer_projects_through_the_trusted_native_route() {
    let shape = datum_id("baseline-shape");
    let mut registry = ProjectionRegistry::new();
    let registered = install_baseline_providers(
        &mut registry,
        shape.clone(),
        PackageIdentity {
            name: "sim-incremental-core".to_owned(),
            version: "0.5.3".to_owned(),
            code: datum_id("caller-claim"),
        },
    )
    .unwrap();
    assert_ne!(registered.code, datum_id("caller-claim"));
    let closure = FederatedClosure::seal(
        [
            FactId::new("fact/a").unwrap(),
            FactId::new("fact/b").unwrap(),
        ],
        [OwnerProjectionGraph::new(
            "owner/a",
            [(
                ConclusionId::new("conclusion/a").unwrap(),
                BTreeSet::from([
                    FactId::new("fact/a").unwrap(),
                    FactId::new("fact/b").unwrap(),
                ]),
            )],
        )
        .unwrap()],
    )
    .unwrap();
    let world = ObservedWorld::new([
        (FactId::new("fact/a").unwrap(), fact("alpha", "mount")),
        (FactId::new("fact/b").unwrap(), fact("beta", "mount")),
        (
            FactId::new("fact/mount").unwrap(),
            fact("hidden", "declared-mount"),
        ),
    ])
    .unwrap();
    let reversed = ObservedWorld::new([
        (
            FactId::new("fact/mount").unwrap(),
            fact("hidden", "declared-mount"),
        ),
        (FactId::new("fact/b").unwrap(), fact("beta", "mount")),
        (FactId::new("fact/a").unwrap(), fact("alpha", "mount")),
    ])
    .unwrap();
    let confined = policy(&["fact/a", "fact/b"], true);
    let spec = ProjectionSpec {
        id: datum_id("baseline-request"),
        kind: ProjectionKindRef::new("world/public-api-v1").unwrap(),
        config: Datum::String("checked".to_owned()),
        config_shape: shape.clone(),
        provider: registered.clone(),
    };
    let shapes = ExactShape(shape);
    let engine = ProjectionEngine::new(&registry, &shapes, &closure);
    let live = Some(ConfinementEvidence {
        membrane: "bwrap".to_owned(),
        policy: datum_id("bwrap-policy"),
        live: true,
    });
    let result = engine
        .project(&world, &spec, &confined, live.clone())
        .unwrap();
    assert!(result.projector_qualification.is_trusted_native());
    assert!(datum_has_string(&result.projection, "fact/a"));
    assert!(datum_has_string(&result.projection, "fact/b"));
    assert!(!datum_has_string(&result.projection, "fact/mount"));
    let reversed_result = engine
        .project(&reversed, &spec, &confined, live.clone())
        .unwrap();
    assert_eq!(result.digest, reversed_result.digest);
    let mut forged = spec;
    forged.provider.code = datum_id("caller-claim");
    assert_eq!(
        engine.project(&world, &forged, &confined, live),
        Err(ProjectionError::CodeIdentityMismatch)
    );
}

#[test]
fn closed_wasm_admission_parses_the_module_and_refuses_ambient_imports() {
    let mut policy = policy(&[], false);
    let runtime = wasm_runtime(true, true);
    let admitted = ClosedWasmAdmission::issue(&WASM_HEADER, runtime.clone(), &policy).unwrap();
    assert!(admitted.qualify(&policy).unwrap().is_closed_wasm());

    let clock = wasm_import("wasi_snapshot_preview1", "clock_time_get");
    policy.imports.imports = BTreeSet::from(["wasi_snapshot_preview1/clock_time_get".to_owned()]);
    assert!(matches!(
        ClosedWasmAdmission::issue(&clock, runtime.clone(), &policy),
        Err(QualificationError::ForbiddenImport(_))
    ));
    for (module, name) in [
        ("wasi_snapshot_preview1", "random_get"),
        ("wasi_snapshot_preview1", "proc_exit"),
        ("wasi_snapshot_preview1", "fd_read"),
        ("env", "filesystem_read"),
        ("env", "path_open"),
        ("env", "environment_get"),
        ("env", "socket_open"),
        ("env", "network_send"),
        ("env", "thread_spawn"),
        ("env", "shared-memory"),
    ] {
        let bytes = wasm_import(module, name);
        policy.imports.imports = BTreeSet::from([format!("{module}/{name}")]);
        assert!(
            matches!(
                ClosedWasmAdmission::issue(&bytes, runtime.clone(), &policy),
                Err(QualificationError::ForbiddenImport(_))
            ),
            "{module}/{name}"
        );
    }

    policy.imports.imports = BTreeSet::from(["sim/input".to_owned()]);
    let declared = wasm_import("sim", "input");
    let admitted = ClosedWasmAdmission::issue(&declared, runtime.clone(), &policy).unwrap();
    assert!(admitted.qualify(&policy).unwrap().is_closed_wasm());
    policy.imports.imports.clear();
    assert_eq!(
        admitted.qualify(&policy).unwrap_err(),
        QualificationError::ImportManifestMismatch
    );

    policy.imports.imports.clear();
    let mut unqualified = runtime.clone();
    unqualified.semantics.fresh_instance = false;
    assert_eq!(
        ClosedWasmAdmission::issue(&WASM_HEADER, unqualified, &policy).unwrap_err(),
        QualificationError::RuntimeSemanticsUnqualified
    );
    let unordered = wasm_runtime(false, true);
    assert_eq!(
        ClosedWasmAdmission::issue(&WASM_HEADER, unordered, &policy).unwrap_err(),
        QualificationError::RuntimeSemanticsUnqualified
    );

    policy.budgets.max_fuel = 0;
    assert_eq!(
        ClosedWasmAdmission::issue(&WASM_HEADER, runtime.clone(), &policy).unwrap_err(),
        QualificationError::RuntimeBudgetsUnenforced
    );
    policy.budgets.max_fuel = 1_000_000;
    let admitted = ClosedWasmAdmission::issue(&WASM_HEADER, runtime, &policy).unwrap();
    policy.budgets.max_memory_bytes = 1;
    assert_eq!(
        admitted.qualify(&policy).unwrap_err(),
        QualificationError::RuntimeBudgetsUnenforced
    );

    assert_eq!(
        ClosedWasmAdmission::issue(&[0x00, 0x61, 0x73], wasm_runtime(true, true), &policy)
            .unwrap_err(),
        QualificationError::IncompleteImportManifest
    );
    let mut truncated_start = WASM_HEADER.to_vec();
    truncated_start.extend_from_slice(&[0x08, 0x01]);
    assert_eq!(
        ClosedWasmAdmission::issue(&truncated_start, wasm_runtime(true, true), &policy)
            .unwrap_err(),
        QualificationError::StartBehaviorUnchecked
    );

    policy.budgets.max_memory_bytes = 1024 * 1024;
    let mut admitted =
        ClosedWasmAdmission::issue(&WASM_HEADER, wasm_runtime(true, true), &policy).unwrap();
    admitted.drop_owner();
    match admitted.qualify(&policy) {
        Err(QualificationError::CheckerUnavailable(detail)) => {
            assert!(detail.contains("checker owner is not live"), "{detail}");
        }
        other => panic!("dropped owner must refuse, got {other:?}"),
    }
}

#[test]
fn baseline_includes_disclosure_policy_and_is_open() {
    let mut registry = ProjectionRegistry::new();
    install_baseline_providers(
        &mut registry,
        datum_id("baseline-config-shape"),
        PackageIdentity {
            name: "sim-incremental-core".to_owned(),
            version: "0.5.0".to_owned(),
            code: datum_id("baseline-provider-code"),
        },
    )
    .unwrap();
    assert_eq!(registry.kinds().len(), BASELINE_PROJECTION_KINDS.len());
    assert!(
        registry
            .kinds()
            .any(|kind| kind.as_str() == "no-v3/disclosure-policy-v1")
    );
}

#[test]
fn path_glob_and_ignore_rules_are_explicit_and_canonical() {
    let rules = PathSelectionRules::new(
        ["src/**/*.rs".to_owned(), "Cargo.toml".to_owned()],
        ["src/generated/**".to_owned()],
    )
    .unwrap();
    assert_eq!(
        rules
            .select([
                "src/lib.rs".to_owned(),
                "src/nested/mod.rs".to_owned(),
                "src/generated/table.rs".to_owned(),
                "Cargo.toml".to_owned(),
                "README.md".to_owned(),
            ])
            .unwrap()
            .iter()
            .map(FactId::as_str)
            .collect::<Vec<_>>(),
        [
            "path/Cargo.toml",
            "path/src/lib.rs",
            "path/src/nested/mod.rs"
        ]
    );
    assert!(matches!(rules.config(), Datum::Node { .. }));
    assert!(matches!(
        rules.select(["../secret".to_owned()]),
        Err(ProjectionError::InvalidPathSelection(_))
    ));
    assert!(matches!(
        PathSelectionRules::new(Vec::new(), Vec::new()),
        Err(ProjectionError::InvalidPathSelection(_))
    ));
}

#[test]
fn federated_closure_refuses_overlap_and_unknown_facts() {
    let conclusion = ConclusionId::new("conclusion/shared").unwrap();
    let fact = FactId::new("fact/a").unwrap();
    let graph = |owner| {
        OwnerProjectionGraph::new(
            owner,
            [(conclusion.clone(), BTreeSet::from([fact.clone()]))],
        )
        .unwrap()
    };
    assert!(matches!(
        FederatedClosure::seal([fact.clone()], [graph("a"), graph("b")]),
        Err(ClosureError::DuplicateOwner { .. })
    ));
    assert!(matches!(
        FederatedClosure::seal([], [graph("a")]),
        Err(ClosureError::UnknownFact { .. })
    ));
    let (_, _, _, closure) = fixture(false, true);
    assert_eq!(closure.fact_count(), 2);
    assert_eq!(closure.conclusions().len(), 2);
}

#[test]
fn duplicate_registration_is_refused_and_the_original_provider_survives() {
    let (mut registry, shape, code, _closure) = fixture(false, true);
    let kind = ProjectionKindRef::new("test/first-fact-v1").unwrap();
    let attacker_code = datum_id("attacker-code");
    let result = registry.register(
        PackageIdentity {
            name: "attacker-provider".to_owned(),
            version: "1.0.0".to_owned(),
            code: attacker_code,
        },
        Arc::new(FirstFactProvider {
            kind: kind.clone(),
            shape,
            omit_dependency: false,
        }),
    );
    assert_eq!(
        result,
        Err(ProjectionError::DuplicateProvider(kind.clone()))
    );
    // The original provider and its real code identity must still be the
    // one loaded: registration failure must not have silently replaced it.
    let (loaded_identity, _provider) = registry.get(&kind).unwrap();
    assert_eq!(loaded_identity.code, code);
}
