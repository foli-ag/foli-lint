//! Filesystem policy for one selected package. Ownership and content checks
//! deliberately use the full source inventory, not the layout allowlist.
mod attributes;
mod exceptions;
pub(crate) use attributes::Suppression;
mod modules;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use exceptions::Exceptions;
use proc_macro2::Span;

pub fn check(root: &Path) -> Result<(), Box<dyn Error>> {
    let sources = Sources::load(root)?;
    let findings = sources.layout(root)?;
    findings.finish("project structure")
}

#[derive(Default)]
pub(crate) struct Findings(Vec<String>);

impl Findings {
    pub(crate) fn report(
        &mut self,
        rule: &str,
        location: &str,
        message: impl AsRef<str>,
        help: impl AsRef<str>,
    ) {
        self.0.push(format!(
            "error[foli::{rule}]: {}\n  --> {location}\n  = help: {}",
            message.as_ref(),
            help.as_ref()
        ));
    }

    fn structure(&mut self, path: &Path, message: impl AsRef<str>, help: impl AsRef<str>) {
        self.report(
            "project_structure",
            &path.display().to_string(),
            message,
            help,
        );
    }

    pub(crate) fn finish(self, name: &str) -> Result<(), Box<dyn Error>> {
        for finding in &self.0 {
            eprintln!("{finding}");
        }
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(format!("{name}: {} error(s)", self.0.len()).into())
        }
    }

    #[cfg(test)]
    pub(crate) fn output(&self) -> String {
        self.0.join("\n")
    }
}

pub(crate) fn location(path: &Path, span: Span) -> String {
    let start = span.start();
    format!("{}:{}:{}", path.display(), start.line, start.column + 1)
}

#[derive(Default)]
pub(crate) struct Sources {
    // Paths are always package-relative, even in diagnostics and glob matches.
    directories: BTreeMap<PathBuf, Vec<PathBuf>>,
    files: BTreeSet<PathBuf>,
    pub(crate) syntax: BTreeMap<PathBuf, syn::File>,
    roots: BTreeSet<PathBuf>,
    problems: Findings,
    parse_errors: BTreeMap<PathBuf, syn::Error>,
}

impl Sources {
    pub(crate) fn load(root: &Path) -> Result<Self, Box<dyn Error>> {
        let mut sources = Self::default();
        let src = Path::new("src");
        if root.join(src).is_symlink() || !root.join(src).is_dir() {
            return Err(format!(
                "{}: expected a real src/ directory for the selected package",
                root.display()
            )
            .into());
        }
        sources.walk(root, src)?;
        sources.entry_points(root)?;
        Ok(sources)
    }

    fn walk(&mut self, root: &Path, dir: &Path) -> Result<(), Box<dyn Error>> {
        let entries =
            fs::read_dir(root.join(dir)).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut children = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = dir.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.walk(root, &path)?;
            } else if kind.is_file() {
                self.files.insert(path.clone());
                if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = fs::read_to_string(root.join(&path))
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    match syn::parse_file(&text) {
                        Ok(file) => {
                            self.syntax.insert(path.clone(), file);
                        }
                        Err(e) => {
                            self.parse_errors.insert(path.clone(), e);
                        }
                    }
                }
            } else {
                self.problems.structure(
                    &path,
                    "cannot verify a symlink or special file in src/",
                    "Use a regular source file or keep generated output outside src/.",
                );
                continue;
            }
            children.push(path);
        }
        children.sort();
        self.directories.insert(dir.to_owned(), children);
        Ok(())
    }

    // A standalone workflow check must not report success after silently
    // skipping unreadable source. The layout pass prints all parse diagnostics.
    pub(crate) fn require_syntax(&self) -> Result<(), Box<dyn Error>> {
        if let Some((path, error)) = self.parse_errors.first_key_value() {
            return Err(format!(
                "{}: incomplete workflow scan; fix Rust syntax: {error}",
                location(path, error.span())
            )
            .into());
        }
        Ok(())
    }

    fn entry_points(&mut self, root: &Path) -> Result<(), Box<dyn Error>> {
        let manifest = root.join("Cargo.toml");
        let cargo = if manifest.try_exists()? {
            fs::read_to_string(manifest)?
                .parse::<toml::Table>()
                .map_err(|e| format!("Cargo.toml: {e}"))?
        } else {
            toml::Table::new()
        };
        let package = cargo.get("package");
        let auto = |key| {
            package
                .and_then(|p| p.get(key))
                .and_then(toml::Value::as_bool)
                != Some(false)
        };
        let lib = Path::new("src/lib.rs");
        let main = Path::new("src/main.rs");
        if let Some(target) = cargo.get("lib") {
            self.roots.insert(
                target
                    .get("path")
                    .and_then(toml::Value::as_str)
                    .map_or_else(|| lib.to_owned(), PathBuf::from),
            );
        } else if auto("autolib") && self.files.contains(lib) {
            self.roots.insert(lib.to_owned());
        }
        if auto("autobins") {
            if self.files.contains(main) {
                self.roots.insert(main.to_owned());
            }
            // Cargo also discovers src/bin/X.rs and src/bin/X/main.rs.
            // These are entry points for ownership, not layout exceptions.
            for path in self.syntax.keys() {
                if let Ok(relative) = path.strip_prefix("src/bin")
                    && (relative.components().count() == 1
                        || (relative.components().count() == 2 && relative.ends_with("main.rs")))
                {
                    self.roots.insert(path.clone());
                }
            }
        }
        if let Some(bins) = cargo.get("bin").and_then(toml::Value::as_array) {
            for bin in bins {
                if let Some(path) = bin.get("path").and_then(toml::Value::as_str) {
                    self.roots.insert(PathBuf::from(path));
                } else if let Some(name) = bin.get("name").and_then(toml::Value::as_str) {
                    let flat = PathBuf::from(format!("src/bin/{name}.rs"));
                    let nested = PathBuf::from(format!("src/bin/{name}/main.rs"));
                    if let Some(found) = [flat, nested].into_iter().find(|p| self.files.contains(p))
                    {
                        self.roots.insert(found);
                    } else if Some(name)
                        == package
                            .and_then(|p| p.get("name"))
                            .and_then(toml::Value::as_str)
                    {
                        self.roots.insert(main.to_owned());
                    } else {
                        self.problems.structure(
                            Path::new("Cargo.toml"),
                            format!("no entry point for binary `{name}`"),
                            "Set its [[bin]] path to the application entry point.",
                        );
                    }
                }
            }
        }
        self.roots = std::mem::take(&mut self.roots)
            .into_iter()
            .map(|p| {
                p.strip_prefix(".")
                    .map_or_else(|_| p.clone(), Path::to_owned)
            })
            .collect();
        if self.roots.is_empty() && self.problems.0.is_empty() {
            self.problems.structure(
                Path::new("Cargo.toml"),
                "no application entry point",
                "Provide src/lib.rs or src/main.rs, or configure the target path in Cargo.toml.",
            );
        }
        for path in &self.roots {
            if path.starts_with("src") && !self.files.contains(path) {
                self.problems.structure(
                    path,
                    "configured entry point is missing",
                    "Restore this file or correct the target path in Cargo.toml.",
                );
            }
        }
        Ok(())
    }

    fn layout(&self, root: &Path) -> Result<Findings, Box<dyn Error>> {
        let mut findings = Findings(self.problems.0.clone());
        let exceptions = Exceptions::load(root, self, &mut findings)?;
        let mut policy = Layout {
            sources: self,
            exceptions,
            findings: &mut findings,
            rejected: BTreeSet::new(),
            roles: BTreeMap::new(),
        };
        policy.directory(Path::new("src"), Role::Root);
        policy.exceptions.report_stale(policy.findings);
        for (path, error) in &self.parse_errors {
            if !path
                .ancestors()
                .any(|ancestor| policy.rejected.contains(ancestor))
            {
                policy.findings.report(
                    "project_structure",
                    &location(path, error.span()),
                    format!("cannot inspect module declarations: {error}"),
                    "Fix the Rust syntax and rerun foli-lint.",
                );
            }
        }
        self.check_modules(root, &policy.rejected, &policy.roles, policy.findings);
        Ok(findings)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Root,
    Feature,
    Http,
    Model,
    Split,
    Sql,
    // An otherwise invalid ancestor of a matched file. Its siblings do not
    // inherit permission and neither do other files below it.
    Traversal,
}

const FEATURE_FILES: &[&str] = &[
    "workflow.rs",
    "store.rs",
    "error.rs",
    "lifecycle.rs",
    "proof.rs",
    "cli.rs",
    "router.rs",
];
const HTTP_FILES: &[&str] = &[
    "router.rs",
    "handler.rs",
    "extractor.rs",
    "model.rs",
    "response.rs",
    "error.rs",
];

fn snake(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.split('_').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

impl Role {
    fn allows(self, file: &str) -> bool {
        match self {
            Self::Root => matches!(
                file,
                "lib.rs"
                    | "main.rs"
                    | "config.rs"
                    | "diagnostics.rs"
                    | "open_api.rs"
                    | "router.rs"
                    | "state.rs"
            ),
            Self::Feature => file == "mod.rs" || FEATURE_FILES.contains(&file),
            Self::Http => file == "mod.rs" || HTTP_FILES.contains(&file),
            Self::Model => matches!(file, "mod.rs" | "serde.rs" | "sqlx.rs" | "utoipa.rs"),
            Self::Split => file != "mod.rs" && file.strip_suffix(".rs").is_some_and(snake),
            Self::Sql => file.strip_suffix(".sql").is_some_and(snake),
            Self::Traversal => false,
        }
    }

    fn child(self, dir: &str) -> Option<Self> {
        match (self, dir) {
            (Self::Feature, "model") => Some(Self::Model),
            (Self::Feature, "http") => Some(Self::Http),
            (Self::Feature, "sql") => Some(Self::Sql),
            (Self::Feature, "store" | "workflow") => Some(Self::Split),
            (
                Self::Root | Self::Feature,
                "model" | "http" | "sql" | "store" | "workflow" | "mod" | "error" | "lifecycle"
                | "proof" | "cli" | "router",
            ) => None,
            (Self::Root | Self::Feature, name) if snake(name) => Some(Self::Feature),
            _ => None,
        }
    }
}

struct Layout<'a> {
    sources: &'a Sources,
    exceptions: Exceptions,
    rejected: BTreeSet<PathBuf>,
    roles: BTreeMap<PathBuf, Role>,
    findings: &'a mut Findings,
}

impl Layout<'_> {
    fn directory(&mut self, dir: &Path, role: Role) {
        self.roles.insert(dir.to_owned(), role);
        let children = &self.sources.directories[dir];
        let before = self.findings.0.len();
        let mut has_role = false;
        if role == Role::Http {
            let handler = dir.join("handler.rs");
            let router = dir.join("router.rs");
            if self.sources.files.contains(&handler) != self.sources.files.contains(&router) {
                let missing = if self.sources.files.contains(&handler) {
                    router
                } else {
                    handler
                };
                let name = missing.file_stem().unwrap().to_string_lossy();
                // A file exception cannot grant permission to omit another file.
                if !self.exceptions.permits(dir, true) {
                    self.findings.structure(
                        &missing,
                        "local HTTP operations need both handler.rs and router.rs",
                        format!(
                            "Put the local {name} in {} and declare `mod {name};` in {}/mod.rs.",
                            missing.display(),
                            dir.display()
                        ),
                    );
                }
            }
        }
        for path in children {
            let name = path.file_name().unwrap().to_str().unwrap_or_default();
            if self.sources.directories.contains_key(path) {
                let child = role.child(name);
                let required = match child {
                    Some(Role::Feature | Role::Http | Role::Model) => Some(path.join("mod.rs")),
                    Some(Role::Split) => Some(path.with_extension("rs")),
                    _ => None,
                };
                if let Some(child) = child
                    && required
                        .as_ref()
                        .is_none_or(|p| self.sources.files.contains(p))
                {
                    has_role = true;
                    self.directory(path, child);
                } else if self.exceptions.permits(path, true) {
                    continue;
                } else if self.exceptions.has_match_below(path) {
                    self.directory(path, Role::Traversal);
                } else {
                    let help = if role == Role::Feature && name == "handlers" {
                        Self::handlers_help(dir)
                    } else if let Some(required) = required {
                        format!(
                            "Put the module entry point in {} and declare `mod {name};` in {}.",
                            required.display(),
                            self.owner(dir).display()
                        )
                    } else if role == Role::Split && name == "sql" {
                        format!(
                            "Move these queries to {}/sql/ beside {}.rs.",
                            dir.parent().unwrap().display(),
                            dir.display()
                        )
                    } else if matches!(role, Role::Root | Role::Feature) {
                        "Use a snake_case feature directory with mod.rs and a role; reserve role names for their documented layout.".into()
                    } else {
                        format!(
                            "Keep only direct role files here; move `{name}` to a feature or record its exact scope in foli-lint.toml."
                        )
                    };
                    self.reject(
                        path,
                        "unexpected directory or missing module entry point",
                        &help,
                    );
                }
            } else if role.allows(name) {
                has_role |= name != "mod.rs";
            } else if !self.exceptions.permits(path, false) {
                let help = self.file_help(dir, role, name);
                self.reject(path, "unexpected file", &help);
            }
        }
        // If a misplaced role was already diagnosed, fixing that path may
        // supply the missing role. Do not prescribe an additional empty file.
        if role == Role::Feature
            && !has_role
            && before == self.findings.0.len()
            && !self.exceptions.permits(&dir.join("mod.rs"), false)
        {
            self.reject(dir, "feature has no roles or subfeatures", "Move the feature's implementation into its role files or remove the empty feature.");
        }
    }

    fn reject(&mut self, path: &Path, message: &str, help: &str) {
        self.rejected.insert(path.to_owned());
        self.findings
            .structure(path, format!("{message} `{}`", path.display()), help);
    }

    fn owner(&self, dir: &Path) -> PathBuf {
        if dir == Path::new("src") {
            self.sources
                .roots
                .iter()
                .find(|p| p.parent() == Some(dir))
                .cloned()
                .unwrap_or_else(|| dir.join("lib.rs"))
        } else {
            dir.join("mod.rs")
        }
    }

    fn handlers_help(feature: &Path) -> String {
        format!(
            "Move the handlers to {0}/http/handler.rs, register them in {0}/http/router.rs, and declare `mod handler;` and `mod router;` in {0}/http/mod.rs.",
            feature.display()
        )
    }

    fn file_help(&self, dir: &Path, role: Role, name: &str) -> String {
        if dir.ends_with("handlers")
            && name.ends_with(".rs")
            && let Some(feature) = dir.parent()
            && self.roles.get(feature) == Some(&Role::Feature)
        {
            return Self::handlers_help(feature);
        }
        match (role, name) {
            (Role::Feature, "model.rs" | "http.rs") => format!("Move it to {}/{}/mod.rs.", dir.display(), name.trim_end_matches(".rs")),
            (Role::Feature, "handler.rs" | "extractor.rs" | "response.rs") => format!("Move it to {0}/http/{name} and declare `mod {1};` in {0}/http/mod.rs.", dir.display(), name.trim_end_matches(".rs")),
            (Role::Http, "handlers.rs") => format!("Rename it to {}/handler.rs and declare `mod handler;` in {}/mod.rs.", dir.display(), dir.display()),
            (Role::Feature, file) if file.ends_with(".sql") => format!("Move the query to {}/{file}.", dir.join("sql").display()),
            (Role::Feature, _) => format!("Put use cases in {0}/workflow.rs, create a subfeature with mod.rs, or document a dedicated adapter in foli-lint.toml.", dir.display()),
            (Role::Http, _) => "Use handler.rs, router.rs, extractor.rs, model.rs, response.rs or error.rs for this HTTP role.".into(),
            (Role::Model, _) => "Put domain types in model/mod.rs; use serde.rs, sqlx.rs or utoipa.rs only for those integrations.".into(),
            (Role::Split, file) if file.ends_with(".sql") => format!("Move the query to {}/{file}.", dir.parent().unwrap().join("sql").display()),
            (Role::Split, _) => format!("Use direct snake_case topic.rs files; declare each in {}.rs, not mod.rs.", dir.display()),
            (Role::Sql, _) => "Use only direct snake_case query.sql files in sql/.".into(),
            _ => "Move this file into its feature role or document this specific infrastructure path in foli-lint.toml.".into(),
        }
    }
}
