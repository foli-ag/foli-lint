use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::Sources;
use crate::config;

/// Real files exercise discovery on repeated runs, including files rustc never opens.
pub(crate) struct Tree(pub(crate) PathBuf);

impl Tree {
    pub(crate) fn new(files: &[(&str, &str)]) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let parent = std::env::current_dir().unwrap().join("target");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "lint-test-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let tree = Self(root);
        for (file, content) in files {
            tree.put(file, content);
        }
        tree
    }

    pub(crate) fn put(&self, file: &str, content: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub(crate) fn except(&self, paths: &[&str]) {
        let text: String = paths
            .iter()
            .map(|p| format!("[[structure.exceptions]]\npath = '{p}'\nreason = 'adapter'\n"))
            .collect();
        self.put("foli-lint.toml", &text);
    }

    /// The entry points Cargo would find with default settings.
    pub(crate) fn sources(&self) -> Sources {
        let roots: Vec<_> = ["src/lib.rs", "src/main.rs"]
            .map(PathBuf::from)
            .into_iter()
            .filter(|path| self.0.join(path).exists())
            .collect();
        Sources::load(&self.0, &roots).unwrap()
    }

    pub(crate) fn output(&self) -> String {
        self.output_of(&self.sources())
    }

    fn output_of(&self, sources: &Sources) -> String {
        let config = config::load(&self.0).unwrap();
        sources.layout(&self.0, &config).unwrap().output()
    }

    #[track_caller]
    pub(crate) fn assert_clean(&self) {
        assert_eq!(self.output(), "");
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn application_roots_are_not_a_required_pair() {
    for path in ["src/lib.rs", "src/main.rs"] {
        let tree = Tree::new(&[(path, "")]);
        tree.assert_clean();
    }
    let tree = Tree::new(&[("src/main.rs", "")]);
    let roots = ["src/lib.rs", "src/main.rs"].map(PathBuf::from);
    let sources = Sources::load(&tree.0, &roots).unwrap();
    let out = tree.output_of(&sources);
    assert!(
        out.contains("entry point is missing\n  --> src/lib.rs"),
        "{out}"
    );
}

#[test]
fn tests_alone_are_not_an_application() {
    let tree = Tree::new(&[("tests/check.rs", "")]);
    fs::create_dir(tree.0.join("src")).unwrap();
    let out = tree.output();
    assert!(
        out.contains("no application entry point\n  --> Cargo.toml"),
        "{out}"
    );
}

#[test]
fn recursive_roles_and_conditional_modules() {
    let tree = Tree::new(&[
        ("src/lib.rs", "#[cfg(feature=\"off\")] pub mod account;"),
        ("src/account/mod.rs", "mod deletion; mod router;"),
        ("src/account/router.rs", ""),
        (
            "src/account/deletion/mod.rs",
            "mod model; mod store; mod workflow; mod http;",
        ),
        (
            "src/account/deletion/model/mod.rs",
            "mod serde; mod sqlx; mod utoipa;",
        ),
        ("src/account/deletion/model/serde.rs", ""),
        ("src/account/deletion/model/sqlx.rs", ""),
        ("src/account/deletion/model/utoipa.rs", ""),
        (
            "src/account/deletion/http/mod.rs",
            "mod handler; mod router; mod model;",
        ),
        ("src/account/deletion/http/handler.rs", ""),
        ("src/account/deletion/http/router.rs", ""),
        ("src/account/deletion/http/model.rs", ""),
        (
            "src/account/deletion/store.rs",
            "impl Store { fn delete() {} }",
        ),
        (
            "src/account/deletion/workflow.rs",
            "struct Deletion; impl Deletion { fn check() {} }",
        ),
        ("src/account/deletion/sql/list_v2.sql", ""),
        ("tests/helpers.rs", "not rust"),
    ]);
    tree.assert_clean();
    tree.put("src/account/deletion/http/helpers.rs", "");
    let out = tree.output();
    assert_eq!(out.matches("error[").count(), 1, "{out}");
    assert!(out.contains("http/helpers.rs"));
}

#[test]
fn rejects_first_bad_segment_and_gives_canonical_destinations() {
    let tree = Tree::new(&[
        ("src/main.rs", "mod account;"),
        ("src/account/mod.rs", "mod store; mod http; mod model;"),
        ("src/account/store.rs", ""),
        ("src/account/store/sql/list.sql", ""),
        ("src/account/store/sql/nested/query.sql", ""),
        ("src/account/model.rs", ""),
        ("src/account/http/mod.rs", ""),
        ("src/account/http/handlers.rs", ""),
        ("src/account/service.rs", ""),
        ("src/account/BadName/mod.rs", "mod store;"),
        ("src/account/BadName/store.rs", ""),
        ("src/account/workflow/topic.rs", ""),
    ]);
    let out = tree.output();
    for hint in [
        "src/account/sql/",
        "src/account/model/mod.rs",
        "src/account/http/handler.rs",
        "Put use cases",
        "BadName",
        "src/account/workflow.rs",
    ] {
        assert!(out.contains(hint), "{hint}: {out}");
    }
    assert_eq!(out.matches("error[").count(), 6, "{out}");
    assert!(!out.contains("list.sql") && !out.contains("BadName/store.rs"));
}

#[test]
fn misplaced_handlers_point_to_the_owning_features_http_modules() {
    let tree = Tree::new(&[
        ("src/lib.rs", "mod account;"),
        ("src/account/mod.rs", "mod handlers;"),
        ("src/account/handlers/list.rs", ""),
        ("src/account/handlers/create.rs", ""),
    ]);
    for expected in [1, 2] {
        if expected == 2 {
            tree.put("src/account/handlers/mod.rs", "mod list; mod create;");
        }
        let out = tree.output();
        for file in ["handler.rs", "router.rs", "mod.rs"] {
            let path = format!("src/account/http/{file}");
            assert_eq!(out.matches(&path).count(), expected, "{out}");
        }
        assert!(!out.contains("workflow.rs"), "{out}");
    }
}

#[test]
fn reserved_roles_are_closed_and_parent_router_does_not_replace_local_router() {
    let tree = Tree::new(&[
        ("src/lib.rs", "mod a;"),
        ("src/a/mod.rs", "mod http; mod router; mod model;"),
        ("src/a/http/mod.rs", "mod handler;"),
        ("src/a/http/handler.rs", ""),
        ("src/a/router.rs", ""),
        ("src/a/model/mod.rs", "mod workflow;"),
        ("src/a/model/workflow.rs", ""),
        ("src/a/sql/Bad.sql", ""),
        ("src/a/store/mod.rs", ""),
        ("src/a/error/mod.rs", ""),
        ("src/a/sql/foo/mod.rs", ""),
    ]);
    let out = tree.output();
    for path in [
        "http/router.rs",
        "model/workflow.rs",
        "sql/Bad.sql",
        "a/store.rs",
        "a/error",
        "sql/foo",
    ] {
        assert!(out.contains(path), "{path}: {out}");
    }
}

#[test]
fn ownership_is_bidirectional_and_not_inferred_from_matching_names() {
    let tree = Tree::new(&[
        ("src/lib.rs", "mod a; mod b;"),
        ("src/a/mod.rs", "mod workflow; mod error;"),
        ("src/a/error.rs", ""),
        ("src/b/mod.rs", "mod model;"),
        ("src/b/workflow.rs", ""),
        ("src/b/model/mod.rs", ""),
        ("src/b/model/serde.rs", ""),
    ]);
    let out = tree.output();
    assert!(out.contains("src/a/mod.rs:1:5"));
    assert!(out.contains("Declare `mod workflow;` in src/b/mod.rs"));
    assert!(out.contains("Declare `mod serde;` in src/b/model/mod.rs"));
    tree.put("src/b/mod.rs", "mod model { mod serde; } mod workflow;");
    assert!(tree.output().contains("inline module bypasses"));
}

#[test]
fn malformed_directories_do_not_also_report_ambiguous_or_missing_modules() {
    let t = Tree::new(&[
        ("src/lib.rs", "mod a; mod b;"),
        ("src/a/forgotten/helpers.rs", "mod fake;"),
        ("src/b/mod.rs", "mod store;"),
        ("src/b/store.rs", ""),
        ("src/b/store/mod.rs", ""),
    ]);
    let out = t.output();
    assert_eq!(out.matches("error[").count(), 2, "{out}");
    assert!(out.contains("src/a/mod.rs") && out.contains("store/mod.rs"));
    assert!(!out.contains("helpers.rs") && !out.contains("ambiguous"));
}

#[test]
fn an_empty_feature_needs_a_real_role_not_just_an_exempt_asset() {
    let t = Tree::new(&[("src/lib.rs", "mod account;"), ("src/account/mod.rs", "")]);
    assert!(t.output().contains("no roles"));
    t.put("src/account/extra.html", "");
    t.except(&["src/account/extra.html"]);
    assert!(t.output().contains("no roles"));
    t.except(&["src/account/"]);
    t.assert_clean();
}

#[test]
fn production_splits_point_to_the_parent_or_a_named_subfeature() {
    let t = Tree::new(&[
        ("src/lib.rs", "mod account;"),
        ("src/account/mod.rs", "mod deletion;"),
        ("src/account/deletion/mod.rs", "mod store; mod workflow;"),
        (
            "src/account/deletion/workflow.rs",
            "struct Deletion; mod schedule;",
        ),
        (
            "src/account/deletion/store.rs",
            "#[cfg(feature = \"off\")] mod schedule;",
        ),
    ]);
    // Even a missing module should never suggest creating a production split.
    for present in [false, true] {
        if present {
            t.put(
                "src/account/deletion/workflow/schedule.rs",
                "impl super::Deletion {}",
            );
            t.put("src/account/deletion/store/schedule.rs", "");
        }
        let out = t.output();
        assert_eq!(out.matches("error[").count(), 2, "{out}");
        assert_eq!(out.matches("named subfeature").count(), 2, "{out}");
        for role in ["workflow", "store"] {
            let base = "src/account/deletion";
            assert!(
                out.contains(&format!("internal methods in {base}/{role}.rs")),
                "{out}"
            );
            assert!(out.contains(&format!("{base}/schedule/mod.rs")), "{out}");
            assert!(out.contains(&format!("{base}/schedule/{role}.rs")), "{out}");
            assert_eq!(
                out.contains(&format!("{base}/{role}/schedule.rs")),
                present,
                "{out}"
            );
            assert!(
                !out.contains(&format!("{base}/{role}/schedule/mod.rs")),
                "{out}"
            );
        }
    }
}

#[test]
fn role_children_must_be_exclusively_test_only() {
    let t = Tree::new(&[
        ("src/lib.rs", "mod notes;"),
        ("src/notes/mod.rs", "mod workflow; mod store;"),
        (
            "src/notes/workflow.rs",
            "struct Notes; #[cfg(test)] mod tests;",
        ),
        ("src/notes/workflow/tests.rs", "struct Fixture;"),
        (
            "src/notes/store.rs",
            r#"#[cfg(all(test, unix))] mod fixtures;
               mod cases;
               #[cfg(test)] #[path = "../../test/private/store.rs"] mod private;
               #[cfg(test)] mod inline {}"#,
        ),
        ("src/notes/store/fixtures.rs", ""),
        ("src/notes/store/cases.rs", "#![cfg(test)]"),
        ("test/private/store.rs", ""),
    ]);
    t.assert_clean();
    crate::workflow::check(&t.sources()).unwrap();
    for declaration in [
        "",
        "mod tests;",
        "#[cfg(any(test, unix))] mod tests;",
        "#[cfg(test)] mod tests; #[cfg(not(test))] mod tests;",
    ] {
        t.put(
            "src/notes/workflow.rs",
            &format!("struct Notes; {declaration}"),
        );
        let out = t.output();
        assert_eq!(out.matches("error[").count(), 1, "{declaration}: {out}");
        assert!(
            out.contains("Only test modules") && out.contains("workflow/tests.rs"),
            "{out}"
        );
    }
    t.put(
        "src/notes/workflow.rs",
        "struct Notes; #[cfg(test)] mod tests; #[cfg(test)] mod missing;",
    );
    let out = t.output();
    assert!(
        out.contains("Restore src/notes/workflow/missing.rs"),
        "{out}"
    );
}

#[test]
fn role_file_exceptions_are_scoped_and_do_not_waive_ownership() {
    let t = Tree::new(&[
        ("src/main.rs", "mod notes;"),
        ("src/notes/mod.rs", "mod store; mod workflow;"),
        ("src/notes/store.rs", "mod list; mod insert;"),
        ("src/notes/store/list.rs", ""),
        ("src/notes/store/insert.rs", ""),
        ("src/notes/workflow.rs", "struct Notes;"),
        ("src/notes/workflow/create.rs", ""),
    ]);
    t.except(&["src/notes/store/list.rs", "src/notes/workflow/"]);
    let out = t.output();
    assert_eq!(out.matches("error[").count(), 2, "{out}");
    assert!(
        out.contains("store/insert.rs") && !out.contains("store/list.rs"),
        "{out}"
    );
    assert!(
        out.contains("Declare `mod create;` in src/notes/workflow.rs"),
        "{out}"
    );
    t.put("src/notes/workflow.rs", "struct Notes; mod create;");
    t.except(&["src/notes/store/*.rs", "src/notes/workflow/"]);
    t.assert_clean();
    t.put(
        "src/notes/workflow.rs",
        "struct Notes; #[cfg(test)] mod create;",
    );
    assert!(t.output().contains("unused layout exception"));
}

#[test]
fn parse_failure_must_not_look_like_a_success_or_unused_omission() {
    let t = Tree::new(&[
        ("src/lib.rs", "mod a;"),
        (
            "src/a/mod.rs",
            "#[allow(foli::missing_workflow, reason=\"extends parent\")] mod workflow;",
        ),
        ("src/a/workflow.rs", "struct Broken {"),
    ]);
    let out = t.output();
    assert!(out.contains("src/a/workflow.rs:1:") && out.contains("Fix the Rust syntax"));
    assert_eq!(out.matches("error[").count(), 1);
    let error = crate::workflow::check(&t.sources())
        .unwrap_err()
        .to_string();
    assert!(error.contains("incomplete workflow scan"));
}

#[test]
fn private_test_link_requires_both_scope_and_destination() {
    let tree = Tree::new(&[
        ("src/main.rs", "mod state;"),
        (
            "src/state.rs",
            "#[cfg(all(test, unix))] #[path = \"../test/private/check.rs\"] mod tests;",
        ),
        ("test/private/check.rs", ""),
        ("test/other.rs", ""),
    ]);
    tree.assert_clean();
    for invalid in [
        "#[cfg(not(test))] #[path=\"../test/private/check.rs\"] mod tests;",
        "#[cfg(any(test,unix))] #[path=\"../test/private/check.rs\"] mod tests;",
        "#[cfg(test)] #[path=\"../test/private/../other.rs\"] mod tests;",
        "#[cfg_attr(unix,path=\"../test/private/check.rs\")] mod tests;",
    ] {
        tree.put("src/state.rs", invalid);
        assert!(tree.output().contains("redirects"), "{invalid}");
    }
}

#[test]
fn globstar_is_zero_or_more_segments_and_star_only_one() {
    let tree = Tree::new(&[
        ("src/lib.rs", "mod account;"),
        ("src/account/mod.rs", "mod cleanup; mod email;"),
        ("src/account/cleanup.rs", ""),
        ("src/account/email/mod.rs", "mod cleanup; mod send;"),
        ("src/account/email/cleanup.rs", ""),
        ("src/account/email/send/mod.rs", "mod cleanup; mod error;"),
        ("src/account/email/send/error.rs", ""),
        ("src/account/email/send/cleanup.rs", ""),
    ]);
    tree.except(&["src/account/*/cleanup.rs"]);
    let out = tree.output();
    assert_eq!(out.matches("error[").count(), 2, "{out}");
    assert!(!out.contains("email/cleanup.rs"));
    tree.except(&["src/account/**/cleanup.rs"]);
    tree.assert_clean();
    tree.except(&["src/account/email/cleanup.rs"]);
    assert_eq!(tree.output().matches("error[").count(), 2);
}

#[test]
fn file_patterns_allow_traversal_not_siblings_and_never_waive_ownership() {
    let tree = Tree::new(&[
        ("src/main.rs", "mod browser { mod cookie; }"),
        ("src/browser/cookie.rs", ""),
        ("src/browser/logo.png", ""),
        ("src/browser/nested/cookie.rs", ""),
    ]);
    tree.except(&["src/browser/*.rs"]);
    let out = tree.output();
    assert!(
        out.contains("logo.png")
            && out.contains("browser/nested")
            && !out.contains("browser/cookie.rs"),
        "{out}"
    );
    tree.except(&["src/browser/"]);
    let out = tree.output();
    assert_eq!(out.matches("error[").count(), 1, "{out}");
    assert!(out.contains("nested/cookie.rs") && out.contains("no owning module"));
}

#[test]
fn directory_globs_have_component_boundaries_and_staleness_depends_on_violations() {
    let tree = Tree::new(&[
        ("src/lib.rs", "mod a;"),
        ("src/a/mod.rs", "mod store;"),
        ("src/a/store.rs", ""),
        ("src/a/adapters/nested/a.txt", ""),
        ("src/adapters/b.txt", ""),
        ("src/adapters_extra/b.txt", ""),
    ]);
    tree.except(&["src/**/adapters/", "src/a/store.rs", "src/a/missing.rs"]);
    let out = tree.output();
    assert!(out.contains("adapters_extra"));
    assert_eq!(out.matches("unused layout exception").count(), 2, "{out}");
    assert_eq!(out.matches("error[").count(), 3, "{out}");
    tree.except(&["src/adapters/", "src/a/adapters/", "src/adapters_extra/"]);
    tree.assert_clean();
}

#[test]
fn exceptions_require_safe_paths_nonblank_reasons_and_config_scope() {
    let tree = Tree::new(&[(
        "src/lib.rs",
        "#![cfg_attr(foli_lint, allow(foli::project_structure, reason=\"x\"))]",
    )]);
    tree.put("foli-lint.toml", "[[structure.exceptions]]\npath='src/no.rs'\nreason='  '\n[[structure.exceptions]]\npath='src/x.rs'");
    let out = tree.output();
    assert_eq!(out.matches("nonblank reason").count(), 2);
    assert!(out.contains("cannot be set in Rust source"));
    tree.except(&[
        "/src/a",
        "src/../file",
        "src//file",
        "src/a**/file",
        "src/\\file",
        "src/[",
    ]);
    assert_eq!(tree.output().matches("structure.exceptions[").count(), 6);
}
