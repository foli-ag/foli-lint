use rustc_errors::DiagDecorator;
use rustc_hir::def::DefKind;
use rustc_hir::{Item, ItemKind};
use rustc_lint::{LateContext, LateLintPass, LintContext, declare_tool_lint, impl_lint_pass};
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::def_id::{DefId, DefIndex, LOCAL_CRATE};

use super::super::resolve::path;

declare_tool_lint! {
    pub foli::HANDLER_STATE,
    Deny,
    "extracting aggregate application state in an HTTP handler"
}

pub struct HandlerState {
    aggregates: Vec<String>,
}

impl_lint_pass!(HandlerState => [HANDLER_STATE]);

impl HandlerState {
    pub fn new(paths: &str) -> Self {
        Self {
            aggregates: paths.split(',').map(String::from).collect(),
        }
    }

    fn is_defined(tcx: TyCtxt<'_>, aggregate: &str) -> bool {
        let matches = |id| {
            path(tcx, id) == aggregate
                && matches!(
                    tcx.def_kind(id),
                    DefKind::Struct | DefKind::Enum | DefKind::Union
                )
        };
        let name = aggregate.split("::").next().unwrap_or_default();
        tcx.hir_crate_items(())
            .definitions()
            .any(|id| matches(id.to_def_id()))
            || tcx
                .crates(())
                .iter()
                .filter(|&&krate| krate != LOCAL_CRATE && tcx.crate_name(krate).as_str() == name)
                .any(|&krate| {
                    (0..tcx.num_extern_def_ids(krate)).any(|index| {
                        matches(DefId {
                            krate,
                            index: DefIndex::from_usize(index),
                        })
                    })
                })
    }
}

impl<'tcx> LateLintPass<'tcx> for HandlerState {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        let local = cx.tcx.crate_name(LOCAL_CRATE);
        let bins = std::env::var("FOLI_LINT_BINS").unwrap_or_default();
        for aggregate in &self.aggregates {
            // Other targets cannot see a binary's types; that binary's own check validates them.
            let name = aggregate.split("::").next().unwrap_or_default();
            let other_bin = name != local.as_str() && bins.split(',').any(|bin| bin == name);
            if !other_bin && !Self::is_defined(cx.tcx, aggregate) {
                cx.tcx
                    .dcx()
                    .struct_err(format!("aggregate `{aggregate}` is not defined in this target or its dependencies"))
                    .with_help("pass the defining crate and module path of a struct, enum or union, not a re-export or alias")
                    .emit();
            }
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        let ItemKind::Fn { sig, .. } = item.kind else {
            return;
        };
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        if !path(tcx, tcx.parent(id)).ends_with("::http::handler") {
            return;
        }

        let signature = tcx.fn_sig(id).instantiate_identity();
        let signature = tcx
            .try_normalize_erasing_regions(cx.typing_env(), signature)
            .unwrap_or_else(|_| signature.skip_normalization());
        for (input, ty) in sig.decl.inputs.iter().zip(signature.skip_binder().inputs()) {
            if let ty::Adt(extractor, args) = ty.kind()
                && !extractor.did().is_local()
                && path(tcx, extractor.did()) == "axum::extract::state::State"
                && let Some(state) = args.first().and_then(|arg| arg.as_type())
                && let ty::Adt(inner, _) = state.kind()
                && let path = path(tcx, inner.did())
                && self.aggregates.contains(&path)
            {
                cx.emit_span_lint(HANDLER_STATE, input.span, DiagDecorator(|diag| {
                    diag.primary_message(format!("handler extracts aggregate application state `{path}`"));
                    diag.help("extract the specific dependency (for example, `State<Sessions>`) and implement `FromRef` for it");
                }));
            }
        }
    }
}
