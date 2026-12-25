//! The selected package's optional foli-lint.toml.
use std::error::Error;
use std::fs;
use std::path::Path;

pub(crate) const FILE: &str = "foli-lint.toml";

pub(crate) fn load(root: &Path) -> Result<toml::Table, Box<dyn Error>> {
    let path = root.join(FILE);
    if !path.try_exists()? {
        return Ok(toml::Table::new());
    }
    Ok(parse(&fs::read_to_string(path)?)?)
}

fn parse(text: &str) -> Result<toml::Table, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("{FILE}: {e}"))?;
    // A misspelled key would otherwise turn its checks off without a word.
    if let Some(key) = table
        .keys()
        .find(|key| !matches!(key.as_str(), "aggregates" | "structure"))
    {
        return Err(format!(
            "{FILE}: unknown key `{key}`; expected `aggregates` or `structure`"
        ));
    }
    Ok(table)
}

/// Defining paths of the application state types, such as `auth::state::AppState`.
pub(crate) fn aggregates(config: &toml::Table) -> Result<Vec<&str>, String> {
    let Some(value) = config.get("aggregates") else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|paths| {
            paths
                .iter()
                .map(|path| path.as_str().filter(|path| is_defining_path(path)))
                .collect()
        })
        .ok_or_else(|| {
            format!("{FILE}: aggregates must list defining paths such as \"auth::state::AppState\"")
        })
}

fn is_defining_path(path: &str) -> bool {
    path.contains("::")
        && path
            .split("::")
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

#[cfg(test)]
mod tests {
    use super::{aggregates, parse};

    #[test]
    fn misspelled_keys_are_errors() {
        assert!(parse("aggregates = []\n[[structure.exceptions]]").is_ok());
        let error = parse("aggregate = ['a::B']").unwrap_err();
        assert!(error.contains("unknown key `aggregate`"), "{error}");
    }

    #[test]
    fn aggregates_are_optional_defining_paths() {
        let read = |text: &str| aggregates(&parse(text).unwrap()).map(|paths| paths.join(","));
        assert_eq!(read("").unwrap(), "");
        assert_eq!(read("aggregates = ['a::B', 'a::C']").unwrap(), "a::B,a::C");
        for invalid in ["'a::B'", "['AppState']", "['a::B,c::D']", "['a::']", "[1]"] {
            assert!(
                read(&format!("aggregates = {invalid}")).is_err(),
                "{invalid}"
            );
        }
    }
}
