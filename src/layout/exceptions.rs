use std::error::Error;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};

use super::{Findings, Sources};
use crate::config;

struct Exception {
    location: String,
    pattern: String,
    directory: bool,
    matcher: GlobMatcher,
    used: bool,
}

impl Exception {
    fn parse(location: String, entry: &toml::Value) -> Result<Self, String> {
        let pattern = entry
            .get("path")
            .and_then(toml::Value::as_str)
            .ok_or("expected a string path")?;
        if entry
            .get("reason")
            .and_then(toml::Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(format!("`{pattern}` needs a nonblank reason"));
        }
        let directory = pattern.ends_with('/');
        let path = pattern.strip_suffix('/').unwrap_or(pattern);
        if !pattern.starts_with("src/")
            || pattern.contains('\\')
            || path
                .split('/')
                .any(|p| matches!(p, "" | "." | "..") || (p.contains("**") && p != "**"))
        {
            return Err(format!(
                "invalid package-relative path `{pattern}`; use / separators and ** only as a whole segment"
            ));
        }
        let matcher = GlobBuilder::new(path)
            .literal_separator(true)
            .build()
            .map_err(|e| e.to_string())?
            .compile_matcher();
        Ok(Self {
            location,
            pattern: pattern.to_owned(),
            directory,
            matcher,
            used: false,
        })
    }

    fn covers(&self, path: &Path, directory: bool) -> bool {
        if self.directory {
            path.ancestors()
                .skip(usize::from(!directory))
                .any(|ancestor| self.matcher.is_match(ancestor))
        } else {
            !directory && self.matcher.is_match(path)
        }
    }
}

#[derive(Default)]
pub(super) struct Exceptions {
    entries: Vec<Exception>,
    // Only *existing* matches open traversal. An unmatched wildcard must not
    // change how a malformed subtree is diagnosed.
    ancestors: std::collections::BTreeSet<PathBuf>,
}

impl Exceptions {
    pub(super) fn load(
        root: &Path,
        sources: &Sources,
        findings: &mut Findings,
    ) -> Result<Self, Box<dyn Error>> {
        let mut policy = Self::default();
        let config = config::load(root)?;
        let Some(section) = config.get("structure") else {
            return Ok(policy);
        };
        let section = section
            .as_table()
            .ok_or("foli-lint.toml: expected [structure] table")?;
        let Some(entries) = section.get("exceptions") else {
            return Ok(policy);
        };
        for (index, entry) in entries
            .as_array()
            .ok_or("foli-lint.toml: use [[structure.exceptions]] entries with path and reason")?
            .iter()
            .enumerate()
        {
            let location = format!("{}:structure.exceptions[{index}]", config::FILE);
            match Exception::parse(location.clone(), entry) {
                Ok(exception) => {
                    let candidates: &mut dyn Iterator<Item = &PathBuf> = if exception.directory {
                        &mut sources.directories.keys()
                    } else {
                        &mut sources.files.iter()
                    };
                    for matched in candidates.filter(|path| exception.matcher.is_match(path)) {
                        policy.ancestors.extend(matched.ancestors().skip(1).map(Path::to_owned));
                    }
                    policy.entries.push(exception);
                }
                Err(message) => findings.report("project_structure", &location, message,
                    "Set path to a file, glob or directory under src/ and explain why it needs a layout exception."),
            }
        }
        Ok(policy)
    }

    pub(super) fn has_match_below(&self, dir: &Path) -> bool {
        self.ancestors.contains(dir)
    }

    // A match is not a use until the layout would otherwise emit an error.
    pub(super) fn permits(&mut self, path: &Path, directory: bool) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.covers(path, directory)) {
            entry.used = true;
            true
        } else {
            false
        }
    }

    pub(super) fn report_stale(&self, findings: &mut Findings) {
        for entry in self.entries.iter().filter(|e| !e.used) {
            findings.report(
                "project_structure",
                &entry.location,
                format!("unused layout exception `{}`", entry.pattern),
                "Remove this entry; it excuses no layout violation.",
            );
        }
    }
}
