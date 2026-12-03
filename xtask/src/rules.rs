//! The crate boundaries recorded under "Enforced boundaries" in
//! `docs/ARCHITECTURE.md`.
//!
//! Each rule is stated here once, in data, so the document and the check cannot
//! drift apart silently.

use crate::graph::Graph;

/// Crates that exist to serve authoring. Nothing a shipped game links may reach
/// them, or editor-only functionality has become a runtime dependency.
const EDITOR_SIDE: &[&str] = &["engine-editor", "engine-devtools"];

/// Backend crates, and the single workspace crate allowed to name each.
///
const BACKEND_OWNERS: &[(&str, &str)] = &[
    ("winit", "engine-platform"),
    ("wgpu", "engine-render"),
    ("rapier3d", "engine-physics"),
    ("kira", "engine-audio"),
];

/// Proc-macro crates and their re-exporting owners (ADR 0011).
const MACRO_OWNERS: &[(&str, &str)] = &[
    ("engine-core-macros", "engine-core"),
    ("engine-ecs-macros", "engine-ecs"),
];

struct OwnershipRule {
    kind: &'static str,
    table_rule: &'static str,
    naming_rule: &'static str,
    owners: &'static [(&'static str, &'static str)],
}

/// One broken boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// Which rule was broken.
    pub rule: &'static str,
    /// What is wrong, and where.
    pub detail: String,
    /// What to do about it.
    pub remedy: String,
}

/// Runs every rule and returns everything that is broken, rather than stopping
/// at the first failure.
pub fn check(graph: &Graph) -> Vec<Violation> {
    let mut violations = Vec::new();
    editor_side_is_unreachable(graph, &mut violations);
    domain_crates_do_not_depend_on_apps(graph, &mut violations);
    let templates: Vec<_> = graph
        .members()
        .iter()
        .filter(|member| member.manifest_path.starts_with("templates/"))
        .map(|member| member.name.as_str())
        .collect();
    if let Some(path) = graph.shortest_runtime_path("engine-editor", &templates) {
        violations.push(Violation {
            rule: "the editor is independent of game templates",
            detail: path.join(" -> "),
            remedy: "load game code through the project Play interface".into(),
        });
    }
    check_ownership(
        graph,
        &mut violations,
        OwnershipRule {
            kind: "backend",
            table_rule: "the backend ownership table is current",
            naming_rule: "backends are named only by the crate that owns them",
            owners: BACKEND_OWNERS,
        },
    );
    check_ownership(
        graph,
        &mut violations,
        OwnershipRule {
            kind: "macro crate",
            table_rule: "the macro ownership table is current",
            naming_rule: "macro crates are named only by the crate that owns them",
            owners: MACRO_OWNERS,
        },
    );
    violations
}

/// `editor` and `devtools` are not reachable from the dependency graph of any
/// runtime crate.
///
/// Only runtime edges count: a test that pulls in `devtools` does not put it in
/// a shipped binary. One path is reported per offending crate - the shortest -
/// rather than every path, because they are usually the same edge seen twice.
fn editor_side_is_unreachable(graph: &Graph, violations: &mut Vec<Violation>) {
    for member in graph.members() {
        if EDITOR_SIDE.contains(&member.name.as_str()) {
            continue;
        }

        let Some(path) = graph.shortest_runtime_path(&member.name, EDITOR_SIDE) else {
            continue;
        };

        let reached = path.last().cloned().unwrap_or_default();
        violations.push(Violation {
            rule: "editor-side crates are unreachable from runtime crates",
            detail: format!(
                "`{}` reaches `{reached}` at runtime: {}",
                member.name,
                path.join(" -> ")
            ),
            remedy: format!("cut the edge into `{reached}`, or move the shared code below it"),
        });
    }
}

/// Domain crates do not depend on `apps`.
///
/// Any dependency table counts: there is no reason for a crate under `crates/`
/// to name an application at all.
fn domain_crates_do_not_depend_on_apps(graph: &Graph, violations: &mut Vec<Violation>) {
    for member in graph.members() {
        if member.is_app() {
            continue;
        }

        for dependency in &member.dependencies {
            let Some(depended_on) = graph.get(&dependency.name) else {
                continue;
            };
            if !depended_on.is_app() {
                continue;
            }

            violations.push(Violation {
                rule: "domain crates do not depend on apps",
                detail: format!(
                    "`{}` names the application `{}` in {} ({})",
                    member.name,
                    depended_on.name,
                    dependency.table(),
                    member.manifest_path
                ),
                remedy: format!(
                    "dependencies run `apps -> app -> domain crates`; move what `{}` needs out of `{}`",
                    member.name, depended_on.name
                ),
            });
        }
    }
}

/// A backend or derive crate is named only by the crate that owns it.
///
/// Every dependency table counts, including target-specific ones: a backend
/// named only for Android is still named.
fn check_ownership(graph: &Graph, violations: &mut Vec<Violation>, rule: OwnershipRule) {
    let kind = rule.kind;
    for &(owned, owner) in rule.owners {
        // A rule that silently stops applying is worse than no rule, so the
        // table is checked against the workspace before it is enforced.
        match graph.get(owner) {
            None => violations.push(Violation {
                rule: rule.table_rule,
                detail: format!(
                    "`{owned}` is recorded as owned by `{owner}`, which is not a workspace crate"
                ),
                remedy: format!("update the owner of `{owned}` in xtask, or drop the entry"),
            }),
            Some(owner_crate) if owner_crate.names(owned).is_none() => {
                violations.push(Violation {
                    rule: rule.table_rule,
                    detail: format!(
                        "`{owner}` is recorded as the owner of `{owned}` but no longer depends on it"
                    ),
                    remedy: format!(
                        "drop the entry for `{owned}` in xtask, or point it at the crate that owns it now"
                    ),
                })
            }
            Some(_) => {}
        }

        for member in graph.members() {
            if member.name == owner {
                continue;
            }
            let Some(dependency) = member.names(owned) else {
                continue;
            };

            violations.push(Violation {
                rule: rule.naming_rule,
                detail: format!(
                    "`{}` names the {kind} `{owned}` in {} ({})",
                    member.name,
                    dependency.table(),
                    member.manifest_path
                ),
                remedy: format!(
                    "`{owner}` owns `{owned}`; expose what `{}` needs from `{owner}` instead",
                    member.name
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Crate, DependencyKind, NamedDependency};

    fn dependency(name: &str, kind: DependencyKind) -> NamedDependency {
        NamedDependency {
            name: name.to_string(),
            kind,
            target: None,
        }
    }

    fn krate(name: &str, path: &str, dependencies: &[NamedDependency]) -> Crate {
        Crate {
            name: name.to_string(),
            manifest_path: path.to_string(),
            dependencies: dependencies.to_vec(),
        }
    }

    /// The workspace shape with apps on top and each backend in its owner.
    fn clean_workspace() -> Graph {
        Graph::new(vec![
            krate(
                "engine-core",
                "crates/core/Cargo.toml",
                &[dependency("engine-core-macros", DependencyKind::Normal)],
            ),
            krate("engine-core-macros", "crates/core-macros/Cargo.toml", &[]),
            krate(
                "engine-ecs",
                "crates/ecs/Cargo.toml",
                &[dependency("engine-ecs-macros", DependencyKind::Normal)],
            ),
            krate("engine-ecs-macros", "crates/ecs-macros/Cargo.toml", &[]),
            krate(
                "engine-platform",
                "crates/platform/Cargo.toml",
                &[dependency("winit", DependencyKind::Normal)],
            ),
            krate(
                "engine-render",
                "crates/render/Cargo.toml",
                &[dependency("wgpu", DependencyKind::Development)],
            ),
            krate(
                "engine-physics",
                "crates/physics/Cargo.toml",
                &[dependency("rapier3d", DependencyKind::Normal)],
            ),
            krate(
                "engine-audio",
                "crates/audio/Cargo.toml",
                &[dependency("kira", DependencyKind::Normal)],
            ),
            krate(
                "engine-app",
                "crates/app/Cargo.toml",
                &[
                    dependency("engine-core", DependencyKind::Normal),
                    dependency("engine-platform", DependencyKind::Normal),
                ],
            ),
            krate("engine-devtools", "crates/devtools/Cargo.toml", &[]),
            krate(
                "platformer-3d",
                "templates/platformer-3d/Cargo.toml",
                &[dependency("engine-app", DependencyKind::Normal)],
            ),
            krate(
                "engine-editor",
                "apps/editor/Cargo.toml",
                &[
                    dependency("engine-app", DependencyKind::Normal),
                    dependency("engine-devtools", DependencyKind::Normal),
                ],
            ),
        ])
    }

    fn with_extra(name: &str, extra: NamedDependency) -> Graph {
        let mut members = clean_workspace().members().to_vec();
        let member = members
            .iter_mut()
            .find(|member| member.name == name)
            .expect("crate under test is in the fixture");
        member.dependencies.push(extra);
        Graph::new(members)
    }

    #[test]
    fn the_intended_shape_passes() {
        assert_eq!(check(&clean_workspace()), Vec::new());
    }

    #[test]
    fn a_runtime_crate_reaching_devtools_is_reported_with_the_path() {
        let graph = with_extra(
            "engine-platform",
            dependency("engine-devtools", DependencyKind::Normal),
        );

        let violations = check(&graph);
        let reported: Vec<&str> = violations
            .iter()
            .map(|violation| violation.detail.as_str())
            .collect();

        assert!(
            reported
                .iter()
                .any(|detail| detail.contains("engine-app -> engine-platform -> engine-devtools")),
            "expected the full path, got {reported:?}"
        );
        assert!(
            reported
                .iter()
                .any(|detail| detail.starts_with("`engine-platform` reaches"))
        );
    }

    #[test]
    fn the_editor_rejects_an_indirect_game_template_dependency() {
        let graph = with_extra(
            "engine-app",
            dependency("platformer-3d", DependencyKind::Normal),
        );
        assert!(
            check(&graph)
                .iter()
                .any(|v| v.detail == "engine-editor -> engine-app -> platformer-3d")
        );
    }

    #[test]
    fn the_release_game_rejects_a_runtime_edge_to_the_editor() {
        let graph = with_extra(
            "engine-app",
            dependency("engine-editor", DependencyKind::Normal),
        );
        assert!(check(&graph).iter().any(|violation| {
            violation.rule == "editor-side crates are unreachable from runtime crates"
                && violation
                    .detail
                    .contains("platformer-3d -> engine-app -> engine-editor")
        }));
    }

    #[test]
    fn a_dev_dependency_on_devtools_is_allowed() {
        let graph = with_extra(
            "engine-platform",
            dependency("engine-devtools", DependencyKind::Development),
        );

        assert_eq!(check(&graph), Vec::new());
    }

    #[test]
    fn a_domain_crate_depending_on_an_app_is_reported() {
        let graph = with_extra(
            "engine-app",
            dependency("engine-editor", DependencyKind::Normal),
        );

        let violations = check(&graph);

        assert!(violations.iter().any(|violation| {
            violation.rule == "domain crates do not depend on apps"
                && violation
                    .detail
                    .contains("`engine-app` names the application `engine-editor`")
        }));
    }

    #[test]
    fn a_second_crate_naming_the_backend_is_reported() {
        let graph = with_extra("engine-app", dependency("winit", DependencyKind::Normal));

        let violations = check(&graph);

        assert_eq!(violations.len(), 1);
        assert_eq!(
            violations[0].rule,
            "backends are named only by the crate that owns them"
        );
        assert!(
            violations[0]
                .detail
                .contains("`engine-app` names the backend `winit` in [dependencies]")
        );
    }

    #[test]
    fn a_backend_named_only_for_one_target_is_still_reported() {
        let graph = with_extra(
            "engine-app",
            NamedDependency {
                name: "winit".to_string(),
                kind: DependencyKind::Normal,
                target: Some("cfg(target_os = \"android\")".to_string()),
            },
        );

        let violations = check(&graph);

        assert_eq!(violations.len(), 1);
        assert!(
            violations[0]
                .detail
                .contains("[target.'cfg(target_os = \"android\")'.dependencies]")
        );
    }

    #[test]
    fn a_backend_named_in_dev_dependencies_is_still_reported() {
        let graph = with_extra(
            "engine-app",
            dependency("winit", DependencyKind::Development),
        );

        let violations = check(&graph);

        assert_eq!(violations.len(), 1);
        assert!(violations[0].detail.contains("[dev-dependencies]"));
    }

    #[test]
    fn a_macro_crate_can_only_be_named_by_its_owner() {
        let graph = with_extra(
            "engine-app",
            dependency("engine-core-macros", DependencyKind::Development),
        );
        let violations = check(&graph);
        assert_eq!(violations.len(), 1);
        assert_eq!(
            violations[0].rule,
            "macro crates are named only by the crate that owns them"
        );
        assert!(violations[0].detail.contains(
            "`engine-app` names the macro crate `engine-core-macros` in [dev-dependencies]"
        ));
    }

    #[test]
    fn an_owner_that_no_longer_uses_its_backend_is_reported_as_a_stale_table() {
        let members: Vec<Crate> = clean_workspace()
            .members()
            .iter()
            .map(|member| {
                let mut member = member.clone();
                member
                    .dependencies
                    .retain(|dependency| dependency.name != "winit");
                member
            })
            .collect();

        let violations = check(&Graph::new(members));

        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, "the backend ownership table is current");
    }

    #[test]
    fn an_owner_that_is_not_a_workspace_crate_is_reported_as_a_stale_table() {
        let graph = Graph::new(
            clean_workspace()
                .members()
                .iter()
                .filter(|member| member.name != "engine-platform")
                .cloned()
                .collect(),
        );

        let violations = check(&graph);

        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, "the backend ownership table is current");
        assert!(violations[0].detail.contains("not a workspace crate"));
    }
}
