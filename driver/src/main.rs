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

fn main() -> ExitCode {
    // Cargo passes the wrapped rustc as argv[1]. Keep it as rustc's argv[0].
    let mut args: Vec<_> = env::args().skip(1).collect();
    let selected = env::var_os("CARGO_PRIMARY_PACKAGE").is_some()
        && env::var_os("CARGO_PKG_NAME") == env::var_os("FOLI_LINT_PACKAGE")
        && (env::var_os("CARGO_BIN_NAME").is_some()
            || args.windows(2).any(|pair| {
                pair[0] == "--crate-type"
                    && matches!(
                        pair[1].as_str(),
                        "lib" | "rlib" | "dylib" | "cdylib" | "staticlib"
                    )
            }));
    let aggregates = if selected {
        let Ok(aggregates) = env::var("FOLI_LINT_AGGREGATES") else {
            eprintln!("foli-lint-driver: missing FOLI_LINT_AGGREGATES; run cargo foli-lint");
            return ExitCode::FAILURE;
        };
        // Register the tool only for this application invocation. In particular,
        // do not pass these nightly options to dependencies through RUSTFLAGS.
        args.extend(
            [
                "--cfg=foli_lint",
                "--check-cfg=cfg(foli_lint)",
                "-Zcrate-attr=feature(register_tool)",
                "-Zcrate-attr=register_tool(foli)",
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
