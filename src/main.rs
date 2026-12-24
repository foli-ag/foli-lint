mod config;
mod layout;
mod workflow;

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde_json::Value;

const USAGE: &str = "\
Usage: cargo foli-lint [-p PACKAGE] [-- CARGO_CHECK_OPTIONS]

Runs every check on one package and reports all findings.
-p is only needed when the workspace has several packages.
Pass Cargo options such as --manifest-path, --lib and --features after --.

List the application state types in foli-lint.toml, beside the package's Cargo.toml:
  aggregates = [\"my_app::state::AppState\"]";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("cargo foli-lint: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Package {
    name: String,
    root: PathBuf,
    bins: Vec<String>,
}

impl Package {
    // Cargo also accepts registry dependencies with -p, but the workspace wrapper
    // would never visit them. Only accept exact names from the same workspace.
    fn select(
        cargo: &Path,
        name: Option<&str>,
        options: &[OsString],
    ) -> Result<Self, Box<dyn Error>> {
        let mut metadata = Command::new(cargo);
        metadata.args(["metadata", "--no-deps", "--format-version", "1"]);
        let mut args = options.iter();
        while let Some(arg) = args.next() {
            let flag = arg.to_string_lossy();
            let key = flag.split_once('=').map_or(flag.as_ref(), |(key, _)| key);
            if matches!(key, "--workspace" | "--all" | "--exclude" | "--package")
                || key.starts_with("-p")
            {
                return Err("select one package with -p before --".into());
            }
            if matches!(
                key,
                "--manifest-path" | "--config" | "--offline" | "--frozen" | "--locked"
            ) || key.starts_with("-m")
            {
                metadata.arg(arg);
                if matches!(flag.as_ref(), "--manifest-path" | "--config" | "-m") {
                    metadata.arg(args.next().ok_or(USAGE)?);
                }
            }
        }
        let output = metadata
            .stderr(Stdio::inherit())
            .output()
            .map_err(|error| format!("could not run `{} metadata`: {error}", cargo.display()))?;
        if !output.status.success() {
            return Err("could not read Cargo workspace metadata".into());
        }
        let workspace: Value = serde_json::from_slice(&output.stdout)?;
        let members = workspace["packages"]
            .as_array()
            .ok_or("missing packages in Cargo metadata")?;
        let member = choose(members, name)?;
        let name = member["name"]
            .as_str()
            .ok_or("missing package name in Cargo metadata")?
            .to_owned();
        let root = member["manifest_path"]
            .as_str()
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .and_then(Path::parent)
            .ok_or("missing absolute package manifest path in Cargo metadata")?
            .to_owned();
        let bins = member["targets"]
            .as_array()
            .ok_or("missing targets in Cargo metadata")?
            .iter()
            .filter(|target| target["kind"][0] == "bin")
            .filter_map(|target| target["name"].as_str())
            .map(|name| name.replace('-', "_"))
            .collect();
        Ok(Self { name, root, bins })
    }

    fn check_source(&self) -> Result<(), Box<dyn Error>> {
        // Evaluate both before reporting failure: an invalid layout must not hide
        // a workflow violation (or vice versa).
        let checks = [
            ("layout", layout::check(&self.root)),
            ("workflow", workflow::check(&self.root)),
        ];
        let mut failed = false;
        for (check, result) in checks {
            if let Err(error) = result {
                failed = true;
                eprintln!("cargo foli-lint: {check} check failed: {error}");
            }
        }
        if failed {
            return Err(format!("source checks failed for `{}`", self.name).into());
        }
        Ok(())
    }
}

fn choose<'a>(members: &'a [Value], name: Option<&str>) -> Result<&'a Value, String> {
    match (name, members) {
        (Some(name), _) => members
            .iter()
            .find(|member| member["name"] == name)
            .ok_or_else(|| format!("no workspace member named `{name}`")),
        (None, [only]) => Ok(only),
        (None, _) => {
            let names: Vec<_> = members.iter().filter_map(|m| m["name"].as_str()).collect();
            Err(format!("choose a package with -p: {}", names.join(", ")))
        }
    }
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1).peekable();
    args.next_if_eq("foli-lint");

    let mut package = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("-p" | "--package") if package.is_none() => {
                package = Some(args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE)?);
            }
            Some("--") => break,
            _ => return Err(format!("unexpected argument `{}`\n\n{USAGE}", arg.display()).into()),
        }
    }
    let options: Vec<_> = args.collect();

    let sysroot = env::var_os("FOLI_LINT_SYSROOT")
        .map(PathBuf::from)
        .ok_or("missing FOLI_LINT_SYSROOT; use the Nix package or development shell")?;
    let driver = match env::var_os("FOLI_LINT_DRIVER") {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()?.with_file_name("foli-lint-driver"),
    };
    if !driver.is_file() {
        return Err(format!("missing driver: {}", driver.display()).into());
    }

    let cargo = sysroot.join("bin/cargo");
    let package = Package::select(&cargo, package.as_deref(), &options)?;
    let config = config::load(&package.root)?;
    let aggregates = config::aggregates(&config)?;
    if aggregates.is_empty() {
        eprintln!(
            "cargo foli-lint: no aggregates in {}; skipping application state checks",
            package.root.join(config::FILE).display()
        );
    }

    // Report both stages in one run, even if the source tree is invalid.
    let source_result = package.check_source();
    let mut libraries = vec![sysroot.join("lib")];
    if let Some(paths) = env::var_os("LD_LIBRARY_PATH").filter(|paths| !paths.is_empty()) {
        libraries.extend(env::split_paths(&paths));
    }
    let status = Command::new(&cargo)
        .args(["check", "--package", &package.name])
        .args(options)
        .env("RUSTC", sysroot.join("bin/rustc"))
        .env("RUSTC_WORKSPACE_WRAPPER", driver.canonicalize()?)
        .env("LD_LIBRARY_PATH", env::join_paths(libraries)?)
        .env("FOLI_LINT_PACKAGE", package.name)
        .env("FOLI_LINT_AGGREGATES", aggregates.join(","))
        .env("FOLI_LINT_BINS", package.bins.join(","))
        .env("CARGO_INCREMENTAL", "0")
        .status()
        .map_err(|error| {
            format!(
                "could not run `{} check` for typed lints: {error}",
                cargo.display()
            )
        })?;
    source_result?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

#[cfg(test)]
mod tests {
    use super::choose;
    use serde_json::json;

    #[test]
    fn package_is_optional_only_when_unambiguous() {
        let members = [json!({"name": "api"}), json!({"name": "worker"})];
        assert_eq!(choose(&members[..1], None).unwrap()["name"], "api");
        assert_eq!(choose(&members, Some("worker")).unwrap()["name"], "worker");
        assert!(choose(&members, None).unwrap_err().contains("api, worker"));
        assert!(choose(&members, Some("axum")).is_err());
    }
}
