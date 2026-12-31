use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Attribute, ItemMod, Meta, Token};

use super::{Findings, Role, Sources, implementation_help, location};

impl Sources {
    fn module_dir(&self, file: &Path) -> PathBuf {
        if self.roots.contains(file) || file.ends_with("mod.rs") {
            file.parent().unwrap().to_owned()
        } else {
            file.with_extension("")
        }
    }

    /// Only a default, out-of-line declaration can grant a workflow exception.
    /// `mod workflow { ... }` and redirects aren't evidence about workflow.rs.
    pub(crate) fn workflow_target(&self, file: &Path, item: &ItemMod) -> Option<PathBuf> {
        if item.content.is_some()
            || item.ident.unraw() != "workflow"
            || item.attrs.iter().any(|a| has_path(&a.meta))
        {
            return None;
        }
        let dir = self.module_dir(file);
        let target = dir.join("workflow.rs");
        (self.files.contains(&target) && !self.files.contains(&dir.join("workflow/mod.rs")))
            .then_some(target)
    }

    /// A test-like filename isn't enough. Every declaration that can load
    /// the default file must be test-only, even in disabled cfg branches.
    pub(super) fn test_module(&self, file: &Path) -> bool {
        if self.syntax.get(file).is_some_and(|f| test_only(&f.attrs)) {
            return true;
        }
        let owner = file.parent().unwrap().with_extension("rs");
        let Some(parent) = self.syntax.get(&owner) else {
            return false;
        };
        let name = file.file_stem().unwrap().to_str().unwrap_or_default();
        let mut found = false;
        for item in &parent.items {
            if let syn::Item::Mod(module) = item
                && module.content.is_none()
                && module.ident.unraw() == name
                && !module.attrs.iter().any(|a| a.path().is_ident("path"))
            {
                if !test_only(&module.attrs) && !test_only(&parent.attrs) {
                    return false;
                }
                found = true;
            }
        }
        found
    }

    fn owner_hint(&self, file: &Path) -> Option<PathBuf> {
        let module = if file.ends_with("mod.rs") {
            file.parent()?
        } else {
            file
        };
        let dir = module.parent()?;
        self.roots
            .iter()
            .find(|p| p.parent() == Some(dir))
            .cloned()
            .or_else(|| {
                [dir.join("mod.rs"), dir.with_extension("rs")]
                    .into_iter()
                    .find(|p| self.files.contains(p))
            })
    }

    pub(super) fn check_modules(
        &self,
        root: &Path,
        rejected: &BTreeSet<PathBuf>,
        roles: &BTreeMap<PathBuf, Role>,
        findings: &mut Findings,
    ) {
        let mut owned = self.roots.clone();
        let invalid = |file: &Path| file.ancestors().any(|ancestor| rejected.contains(ancestor));
        for (file, syntax) in &self.syntax {
            if invalid(file) {
                continue;
            }
            let mut declarations = Declarations {
                root,
                file,
                sources: self,
                rejected,
                roles,
                owned: &mut owned,
                findings,
                dir: self.module_dir(file),
                inline: false,
                test: test_only(&syntax.attrs),
            };
            declarations.visit_file(syntax);
        }
        for file in self.syntax.keys() {
            if owned.contains(file) || invalid(file) {
                continue;
            }
            let Some(name) = (if file.ends_with("mod.rs") {
                file.parent().and_then(Path::file_name)
            } else {
                file.file_stem()
            }) else {
                continue;
            };
            let owner = self.owner_hint(file);
            if owner
                .as_ref()
                .is_some_and(|p| invalid(p) || !self.syntax.contains_key(p))
            {
                continue;
            }
            let parent = owner.map_or_else(
                || "the parent module".to_owned(),
                |p| p.display().to_string(),
            );
            findings.structure(file, "source file has no owning module declaration",
                format!("Declare `mod {};` in {parent} (with cfg if needed), or remove the unused file.", name.to_string_lossy()));
        }
    }
}

struct Declarations<'a> {
    root: &'a Path,
    file: &'a Path,
    sources: &'a Sources,
    rejected: &'a BTreeSet<PathBuf>,
    roles: &'a BTreeMap<PathBuf, Role>,
    owned: &'a mut BTreeSet<PathBuf>,
    findings: &'a mut Findings,
    dir: PathBuf,
    inline: bool,
    test: bool,
}

fn arguments(meta: &Meta) -> Punctuated<Meta, Token![,]> {
    meta.require_list()
        .and_then(|list| list.parse_args_with(Punctuated::parse_terminated))
        .unwrap_or_default()
}

fn test_guard(meta: &Meta) -> bool {
    if meta.path().is_ident("all") {
        return arguments(meta).iter().any(test_guard);
    }
    if meta.path().is_ident("any") {
        let branches = arguments(meta);
        return !branches.is_empty() && branches.iter().all(test_guard);
    }
    matches!(meta, Meta::Path(p) if p.is_ident("test"))
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") && arguments(&a.meta).iter().any(test_guard))
}

fn has_path(meta: &Meta) -> bool {
    meta.path().is_ident("path")
        || (meta.path().is_ident("cfg_attr") && arguments(meta).iter().skip(1).any(has_path))
}

impl Declarations<'_> {
    fn destination(&self, name: &str, direct: &Path, nested: &Path, test: bool) -> String {
        let role = self.roles.get(&self.dir).copied().or_else(|| {
            // The child directory may not exist yet.
            let parent = self.roles.get(self.dir.parent()?)?;
            parent.child(self.dir.file_name()?.to_str()?)
        });
        let file = format!("{name}.rs");
        match role {
            Some(role) if role.allows(&file, || test) => {
                format!("Restore {}, or remove the declaration.", direct.display())
            }
            Some(role)
                if matches!(
                    role.child(name),
                    Some(Role::Feature | Role::Http | Role::Model)
                ) =>
            {
                format!(
                    "Restore the module at {}, or remove the declaration.",
                    nested.display()
                )
            }
            Some(Role::TestModules) => implementation_help(&self.dir, name),
            Some(Role::Http | Role::Model | Role::Sql) => {
                "Remove this declaration or move the implementation to its owning feature role."
                    .into()
            }
            _ => format!(
                "Restore {} or {} in the configured layout, or remove the declaration.",
                direct.display(),
                nested.display()
            ),
        }
    }

    fn private_test(&self, value: &syn::LitStr) -> bool {
        // A path attribute on a non-mod-rs module is relative to the file's
        // physical directory, not the directory of its default children.
        let mut target = if self.inline {
            self.dir.clone()
        } else {
            self.file.parent().unwrap().to_owned()
        };
        for component in Path::new(&value.value()).components() {
            match component {
                Component::Normal(segment) => target.push(segment),
                Component::CurDir => (),
                Component::ParentDir if target.pop() => (),
                _ => return false,
            }
        }
        target.starts_with("test/private")
            && self
                .root
                .join(target)
                .canonicalize()
                .is_ok_and(|p| p.starts_with(self.root.join("test/private")) && p.is_file())
    }

    fn path_attr(&mut self, meta: &Meta, test: bool, external: bool) {
        if meta.path().is_ident("cfg_attr") {
            let mut attrs = arguments(meta).into_iter();
            let guarded = attrs.next().is_some_and(|guard| test_guard(&guard));
            for attr in attrs {
                self.path_attr(&attr, test || guarded, external);
            }
        } else if meta.path().is_ident("path") {
            if test
                && external
                && let Meta::NameValue(pair) = meta
                && let syn::Expr::Lit(literal) = &pair.value
                && let syn::Lit::Str(value) = &literal.lit
                && self.private_test(value)
            {
                return;
            }
            self.findings.report("project_structure", &location(self.file, meta.span()),
                "module path redirects outside its role",
                "Remove #[path] and use the owning module's default location. Only #[cfg(test)] links to existing test/private/ files are allowed.");
        }
    }
}

impl<'ast> Visit<'ast> for Declarations<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        for marker in super::Suppression::read(attr) {
            if marker.rule == "project_structure" {
                self.findings.report("project_structure", &location(self.file, marker.span),
                    "layout exceptions cannot be set in Rust source",
                    "Remove this attribute and document the specific path and reason in [[structure.exceptions]] in foli-lint.toml.");
            }
        }
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        for attr in &item.attrs {
            self.visit_attribute(attr);
        }
        let name = item.ident.unraw().to_string();
        let test = self.test || test_only(&item.attrs);
        let before = self.findings.0.len();
        for attr in &item.attrs {
            self.path_attr(&attr.meta, test, item.content.is_none());
        }
        if item.attrs.iter().any(|a| a.path().is_ident("path")) {
            return;
        }
        if let Some((_, children)) = &item.content {
            let previous = (self.inline, self.test);
            self.inline = true;
            self.test = test;
            self.dir.push(&name);
            for child in children {
                self.visit_item(child);
            }
            self.dir.pop();
            (self.inline, self.test) = previous;
            return;
        }
        let direct = self.dir.join(format!("{name}.rs"));
        let nested = self.dir.join(&name).join("mod.rs");
        let at = location(self.file, item.ident.span());
        // The layout diagnostic already explains how to repair a misplaced
        // module. Don't follow it with an ambiguity or missing-source cascade.
        if self.rejected.contains(&direct) || nested.ancestors().any(|p| self.rejected.contains(p))
        {
            self.owned.extend([direct, nested]);
            return;
        }
        let exists = |path| self.sources.files.contains(path);
        let target = match (exists(&direct), exists(&nested)) {
            (true, false) => direct,
            (false, true) => nested,
            (true, true) => {
                self.findings.report(
                    "project_structure",
                    &at,
                    format!("ambiguous owner for `mod {name};`"),
                    format!(
                        "Keep only the canonical role among {} and {}.",
                        direct.display(),
                        nested.display()
                    ),
                );
                self.owned.extend([direct, nested]);
                return;
            }
            (false, false) => {
                if before != self.findings.0.len() {
                    return;
                }
                self.findings.report(
                    "project_structure",
                    &at,
                    format!("`mod {name};` has no source file"),
                    self.destination(&name, &direct, &nested, test),
                );
                return;
            }
        };
        if self.inline
            && let Some(parent) = self.sources.owner_hint(&target)
            && parent != self.file
        {
            self.findings.report(
                "project_structure",
                &at,
                format!("inline module bypasses the owner of {}", target.display()),
                format!("Declare `mod {name};` in {} instead.", parent.display()),
            );
        }
        self.owned.insert(target);
    }
}
