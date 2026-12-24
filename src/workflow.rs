//! The sole authored struct in workflow.rs is the workflow. Only an empty
//! set of declarations can be excused, by the owning module declaration.
use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use syn::visit::Visit;
use syn::{AttrStyle, Attribute, Item, ItemStruct};

use crate::layout::{Findings, Sources, Suppression, location};

#[cfg(test)]
mod tests;

const MULTIPLE: &str = "multiple_workflows";
const MISSING: &str = "missing_workflow";

pub fn check(root: &Path) -> Result<(), Box<dyn Error>> {
    let sources = Sources::load(root)?;
    inspect(&sources).finish("workflow")?;
    sources.require_syntax()
}

struct Declaration {
    name: String,
    location: String,
}

#[derive(Default)]
struct Workflow {
    first: Option<Declaration>,
    omission: Option<String>,
    invalid_omission: bool,
}

impl Workflow {
    fn declare(&mut self, declaration: Declaration, findings: &mut Findings) {
        let Some(first) = &self.first else {
            self.first = Some(declaration);
            return;
        };
        findings.report(
            MULTIPLE,
            &declaration.location,
            format!(
                "workflow.rs can contain only one struct; `{}` is additional\n  = note: `{}` was declared first at {}",
                declaration.name, first.name, first.location
            ),
            "Keep only the workflow struct. Move domain models to model/mod.rs or give a distinct workflow its own subfeature.",
        );
    }

    fn validate(&self, path: &Path, findings: &mut Findings) {
        match (&self.first, &self.omission) {
            (Some(_), Some(at)) => findings.report(
                "unused_exception",
                at,
                "unused foli::missing_workflow exception",
                "A workflow is declared. Remove this exception from `mod workflow;`.",
            ),
            (None, None) if !self.invalid_omission => findings.report(
                MISSING,
                &format!("{}:1:1", path.display()),
                "workflow.rs contains no workflow struct",
                "Declare one workflow struct. For a deliberate omission, put #[cfg_attr(foli_lint, allow(foli::missing_workflow, reason = \"explain why\"))] on the parent `mod workflow;`.",
            ),
            _ => {}
        }
    }
}

fn inspect(sources: &Sources) -> Findings {
    let mut findings = Findings::default();
    let mut workflows: BTreeMap<_, Workflow> = sources
        .syntax
        .keys()
        .filter(|path| path.ends_with("workflow.rs"))
        .map(|path| (path.clone(), Workflow::default()))
        .collect();
    for (path, file) in &sources.syntax {
        let mut scanner = Scanner {
            path,
            sources,
            workflows: &mut workflows,
            findings: &mut findings,
        };
        scanner.visit_file(file);
    }
    for (path, workflow) in workflows {
        workflow.validate(&path, &mut findings);
    }
    findings
}

struct Scanner<'a> {
    path: &'a Path,
    sources: &'a Sources,
    workflows: &'a mut BTreeMap<PathBuf, Workflow>,
    findings: &'a mut Findings,
}

impl Scanner<'_> {
    fn attribute(&mut self, attr: &Attribute, target: Option<&Path>) {
        for marker in Suppression::read(attr) {
            let at = location(self.path, marker.span);
            match marker.rule.as_str() {
                "struct_in_workflow" => self.findings.report(
                    "unused_exception",
                    &at,
                    "obsolete foli::struct_in_workflow marker",
                    "Remove the foli::struct_in_workflow marker. The sole struct in workflow.rs is automatically the workflow.",
                ),
                MULTIPLE => self.findings.report(
                    "invalid_exception",
                    &at,
                    "invalid exception for foli::multiple_workflows",
                    "Remove this attribute. multiple_workflows cannot be suppressed; split distinct workflows into subfeatures.",
                ),
                MISSING => {
                    let Some(path) = target.filter(|_| matches!(attr.style, AttrStyle::Outer)) else {
                        self.findings.report(
                            "invalid_exception",
                            &at,
                            "invalid exception for foli::missing_workflow",
                            "Place this exception only on the parent `mod workflow;` declaration that owns workflow.rs.",
                        );
                        continue;
                    };
                    // A malformed target was already reported by the syntax scan.
                    let Some(workflow) = self.workflows.get_mut(path) else {
                        continue;
                    };
                    if let Some(problem) = marker.invalid {
                        self.findings.report(
                            "invalid_exception",
                            &at,
                            "invalid exception for foli::missing_workflow",
                            format!("{problem}; e.g. #[cfg_attr(foli_lint, allow(foli::missing_workflow, reason = \"explain why\"))]."),
                        );
                        workflow.invalid_omission = true;
                    } else if let Some(first) = &workflow.omission {
                        self.findings.report(
                            "unused_exception",
                            &at,
                            "duplicate exception for foli::missing_workflow",
                            format!("Remove this duplicate; the first exception is at {first}."),
                        );
                    } else {
                        workflow.omission = Some(at);
                    }
                }
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Scanner<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        self.attribute(attr, None);
    }

    fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
        if let Some(workflow) = self.workflows.get_mut(self.path) {
            workflow.declare(
                Declaration {
                    name: item.ident.to_string(),
                    location: location(self.path, item.ident.span()),
                },
                self.findings,
            );
        }
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_file(&mut self, file: &'ast syn::File) {
        for attr in &file.attrs {
            self.visit_attribute(attr);
        }
        for item in &file.items {
            // Only a direct child declaration can own the sibling file.
            if let Item::Mod(module) = item
                && let Some(target) = self.sources.workflow_target(self.path, module)
            {
                for attr in &module.attrs {
                    self.attribute(attr, Some(&target));
                }
            } else {
                self.visit_item(item);
            }
        }
    }
}
