#![feature(rustc_private)]

extern crate rustc_ast;
extern crate rustc_attr_ir;
extern crate rustc_driver;
extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_infer;
extern crate rustc_interface;
extern crate rustc_lexer;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_parse;
extern crate rustc_session;
extern crate rustc_span;
extern crate rustc_trait_selection;

mod lints;

use std::env;
use std::process::ExitCode;

use rustc_interface::interface;
use rustc_session::config::Externs;
use rustc_span::Symbol;

struct Callbacks {
    // Set only for the selected package; empty when it configures no aggregates.
    aggregates: Option<String>,
}

impl rustc_driver::Callbacks for Callbacks {
    fn config(&mut self, config: &mut interface::Config) {
        let selected = self.aggregates.is_some();
        config.track_state = Some(Box::new(move |sess| {
            // A workspace dependency can become the primary package on the next run.
            for key in [
                "FOLI_LINT_PACKAGE",
                "FOLI_LINT_VERSION",
                "FOLI_LINT_AGGREGATES",
                "FOLI_LINT_BINS",
            ] {
                if selected || key == "FOLI_LINT_PACKAGE" {
                    let value = env::var(key).ok().map(|s| Symbol::intern(&s));
                    sess.env_depinfo
                        .borrow_mut()
                        .insert((Symbol::intern(key), value));
                }
            }
            if selected
                && let Ok(path) = env::current_exe()
                && let Some(path) = path.to_str()
            {
                sess.file_depinfo.borrow_mut().insert(Symbol::intern(path));
            }
        }));
        let Some(aggregates) = self.aggregates.take() else {
            return;
        };
        if !aggregates.is_empty() {
            // rustc skips unused dependencies, but aggregate paths must resolve against all of them.
            let externs = config.opts.externs.iter().map(|(name, entry)| {
                let mut entry = entry.clone();
                entry.force = true;
                (name.clone(), entry)
            });
            config.opts.externs = Externs::new(externs.collect());
        }
        config.register_lints = Some(Box::new(move |_, store| {
            lints::register(store, &aggregates);
        }));
    }
}

// Cargo uses an explicit cfg instead of --test for targets with harness = false.
fn test_build(args: &[String]) -> bool {
    args.iter()
        .any(|arg| matches!(arg.as_str(), "--test" | "--cfg=test"))
        || args.windows(2).any(|pair| pair == ["--cfg", "test"])
}

fn main() -> ExitCode {
    // Cargo passes the wrapped rustc as argv[1]. Keep it as rustc's argv[0].
    let mut args: Vec<_> = env::args().skip(1).collect();
    let selected = env::var_os("CARGO_PRIMARY_PACKAGE").is_some()
        && env::var_os("CARGO_PKG_NAME") == env::var_os("FOLI_LINT_PACKAGE")
        // Tests may reach across layers to set up their data.
        && !test_build(&args)
        && (env::var_os("CARGO_BIN_NAME").is_some()
            || args.windows(2).any(|pair| {
                pair[0] == "--crate-type"
                    && matches!(
                        pair[1].as_str(),
                        "lib" | "rlib" | "dylib" | "cdylib" | "staticlib"
                    )
            }));
    let aggregates = if selected {
        let version = env!("CARGO_PKG_VERSION");
        if env::var("FOLI_LINT_VERSION").as_deref() != Ok(version) {
            eprintln!(
                "foli-lint-driver {version} needs cargo-foli-lint {version}; install the same version of both"
            );
            return ExitCode::FAILURE;
        }
        let Ok(aggregates) = env::var("FOLI_LINT_AGGREGATES") else {
            eprintln!("foli-lint-driver: missing FOLI_LINT_AGGREGATES; run cargo foli-lint");
            return ExitCode::FAILURE;
        };
        rustc_driver::install_ice_hook(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"), |_| ());
        // Register the tool only for this application invocation. In particular,
        // do not pass these nightly options to dependencies through RUSTFLAGS.
        args.extend(
            [
                "--cfg=foli_lint",
                "--check-cfg=cfg(foli_lint)",
                "-Zcrate-attr=feature(register_tool)",
                "-Zcrate-attr=register_tool(foli)",
                // Cargo's [lints] flags can lower even a default Forbid.
                "-Ffoli::store_query_model",
            ]
            .map(String::from),
        );
        Some(aggregates)
    } else {
        None
    };
    let Ok(root) = env::var("FOLI_LINT_SYSROOT") else {
        eprintln!("foli-lint-driver requires FOLI_LINT_SYSROOT");
        return ExitCode::FAILURE;
    };
    args.push(format!("--sysroot={root}"));
    rustc_driver::catch_with_exit_code(|| {
        rustc_driver::compiler_entrypoint(&args, &mut Callbacks { aggregates })
    })
}

#[cfg(test)]
mod tests {
    use super::test_build;

    #[test]
    fn recognizes_both_test_harness_modes_but_not_a_feature_named_test() {
        assert!(test_build(&["--test".into()]));
        assert!(test_build(&["--cfg".into(), "test".into()]));
        assert!(test_build(&["--cfg=test".into()]));
        assert!(!test_build(&["--cfg".into(), "feature=\"test\"".into()]));
    }
}
