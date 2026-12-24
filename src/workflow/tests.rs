use super::{Sources, check, inspect};
use crate::layout::tests::Tree;

const OMIT: &str = "#[cfg_attr(foli_lint, allow(foli::missing_workflow, reason = \"extends the parent\"))] mod workflow;";

fn tree(parent: &str, body: &str) -> Tree {
    Tree::new(&[
        ("src/lib.rs", "mod account;"),
        ("src/account/mod.rs", parent),
        ("src/account/workflow.rs", body),
    ])
}

fn diagnostics(tree: &Tree) -> String {
    inspect(&Sources::load(&tree.0).unwrap()).output()
}

#[test]
fn the_sole_authored_struct_needs_no_marker() {
    for body in [
        "pub(crate) struct Arbitrary<T>(T);",
        "struct Accounts { x: u8 }",
        "mod nested { struct Accounts; }",
        "fn local() { struct Accounts; }",
        "macro_rules! extra { () => { struct Generated; } } extra!(); struct Accounts;",
    ] {
        check(&tree("mod workflow;", body).0).unwrap();
    }
}

#[test]
fn obsolete_markers_get_removal_guidance_and_do_not_select_a_workflow() {
    for marker in [
        "#[cfg_attr(foli_lint, allow(foli::struct_in_workflow, reason = \"use cases\"))]",
        "#[allow(dead_code, foli::struct_in_workflow, reason=\"use cases\",)]",
        "#[allow(foli::struct_in_workflow)]",
    ] {
        let t = tree("mod workflow;", &format!("{marker} struct Accounts;"));
        let out = diagnostics(&t);
        assert_eq!(out.matches("error[").count(), 1, "{out}");
        assert!(
            out.contains("unused_exception]")
                && out.contains("Remove the foli::struct_in_workflow marker")
        );
        t.put(
            "src/account/workflow.rs",
            &format!("struct A; {marker} struct B;"),
        );
        let out = diagnostics(&t);
        assert!(out.contains("multiple_workflows]") && out.contains("`A` was declared first"));
    }
}

#[test]
fn every_additional_struct_refers_back_to_the_first() {
    let t = tree(
        "mod workflow;",
        "#[cfg(unix)] struct A;\n#[cfg(not(unix))] struct B(u8);\nmod inner { struct C; }\nfn f(){ struct D; }",
    );
    let out = diagnostics(&t);
    assert_eq!(out.matches("error[").count(), 3, "{out}");
    assert_eq!(out.matches("multiple_workflows]").count(), 3);
    assert_eq!(
        out.matches("`A` was declared first at src/account/workflow.rs:1:21")
            .count(),
        3
    );
    for name in ["B", "C", "D"] {
        assert!(out.contains(&format!("`{name}` is additional")));
    }
    assert!(out.contains("model/mod.rs") && out.contains("subfeature"));
}

#[test]
fn omission_permits_zero_workflows_but_does_not_cover_any_struct() {
    let t = tree("mod workflow;", "// struct Fake;\nenum Event {}");
    let out = diagnostics(&t);
    assert_eq!(out.matches("error[").count(), 1, "{out}");
    assert!(out.contains("missing_workflow]") && out.contains("mod workflow;"));
    t.put("src/account/mod.rs", OMIT);
    check(&t.0).unwrap();
    t.put("src/account/workflow.rs", "struct Model; struct Other;");
    let out = diagnostics(&t);
    assert_eq!(out.matches("error[").count(), 2, "{out}");
    assert!(out.contains("unused_exception]") && out.contains("multiple_workflows]"));
}

#[test]
fn omission_is_bound_to_the_actual_parent_and_becomes_stale() {
    let t = tree(OMIT, "struct Flow;");
    t.put("src/lib.rs", "mod account; mod other;");
    t.put("src/other/mod.rs", "mod workflow;");
    t.put("src/other/workflow.rs", "");
    let out = diagnostics(&t);
    assert_eq!(out.matches("error[").count(), 2, "{out}");
    assert!(out.contains("unused_exception]") && out.contains("src/account/mod.rs:1:"));
    assert!(out.contains("missing_workflow]") && out.contains("src/other/workflow.rs:1:1"));
}

#[test]
fn reasons_must_be_single_nonblank_string_literals_and_do_not_create_cascades() {
    for reason in [
        "",
        ",reason=\"\"",
        ",reason=\" \\t\\n\"",
        ",reason=OTHER",
        ",reason=3",
        ",reason=",
        ",reason=\"x\", reason=\"y\"",
    ] {
        let t = tree(
            &format!("#[allow(foli::missing_workflow{reason})] mod workflow;"),
            "",
        );
        let out = diagnostics(&t);
        assert_eq!(out.matches("error[").count(), 1, "{reason} {out}");
        assert!(out.contains("invalid_exception") && out.contains("nonblank"));
    }
}

#[test]
fn inner_wrong_scope_and_forbidden_exceptions_never_suppress() {
    let t = tree(
        "mod workflow;",
        "#![allow(foli::missing_workflow,reason=\"x\")]\n#[allow(foli::missing_workflow,reason=\"x\")] fn helper() {}\n#[allow(foli::multiple_workflows, reason=\"x\")] struct First; struct Second;",
    );
    let out = diagnostics(&t);
    assert_eq!(out.matches("invalid_exception]").count(), 3, "{out}");
    assert_eq!(out.matches("multiple_workflows]").count(), 1);
    assert!(out.contains("cannot be suppressed"));
}

#[test]
fn malformed_guards_wrong_owners_and_repeated_attributes() {
    for owner in [
        OMIT.replace("mod workflow;", "mod unrelated;"),
        OMIT.replace("mod workflow;", "mod workflow {}"),
        format!("#[path=\"other.rs\"] {OMIT}"),
        format!("mod inner {{ {OMIT} }}"),
    ] {
        let out = diagnostics(&tree(&owner, ""));
        assert!(out.contains("invalid_exception") && out.contains("missing_workflow]"));
    }
    for owner in [
        OMIT.replace("foli_lint", "unix"),
        OMIT.replace("allow", "expect"),
    ] {
        let out = diagnostics(&tree(&owner, ""));
        assert!(out.contains("invalid_exception") && !out.contains("missing_workflow]"));
    }
    let attr = OMIT.trim_end_matches("mod workflow;");
    let out = diagnostics(&tree(&format!("{attr}{OMIT}"), ""));
    assert!(out.contains("duplicate exception") && !out.contains("missing_workflow]"));
}

#[test]
fn layout_exceptions_do_not_exempt_workflow_content() {
    let t = tree("mod workflow;", "struct Flow; struct Model;");
    t.except(&["src/account/"]);
    t.put("src/account/adapter.html", "");
    crate::layout::check(&t.0).unwrap();
    assert!(check(&t.0).is_err());
}
