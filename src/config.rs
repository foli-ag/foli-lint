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
    let table = fs::read_to_string(path)?
        .parse()
        .map_err(|e| format!("{FILE}: {e}"))?;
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
    use super::aggregates;

    #[test]
    fn aggregates_are_optional_defining_paths() {
        let parse = |text: &str| {
            let config = text.parse().unwrap();
            aggregates(&config).map(|paths| paths.join(","))
        };
        assert_eq!(parse("").unwrap(), "");
        assert_eq!(parse("aggregates = ['a::B', 'a::C']").unwrap(), "a::B,a::C");
        for invalid in ["'a::B'", "['AppState']", "['a::B,c::D']", "['a::']", "[1]"] {
            assert!(
                parse(&format!("aggregates = {invalid}")).is_err(),
                "{invalid}"
            );
        }
    }
}
