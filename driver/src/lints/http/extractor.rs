use std::collections::{HashMap, HashSet};

use rustc_errors::DiagDecorator;
use rustc_hir::{Expr, HirId, ImplItemKind, Item, ItemKind, def::DefKind};
use rustc_lint::{LateContext, LateLintPass, LintContext, declare_tool_lint, impl_lint_pass};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{
    Span,
    def_id::{DefId, LOCAL_CRATE},
};
use rustc_trait_selection::infer::{InferCtxtExt, TyCtxtInferExt};

use super::super::resolve::path;
use super::handler::{Operation, adt_path, feature};

declare_tool_lint! { pub foli::EXTRACTOR_LOCATION, Deny, "feature extraction implemented outside http/extractor.rs" }
declare_tool_lint! { pub foli::EXTRACTOR_CONTRACT, Deny, "operation argument without an extractor description" }
declare_tool_lint! { pub foli::EXTRACTOR_STATE, Deny, "feature extraction coupled to application state" }
declare_tool_lint! { pub foli::EXTRACTOR_REJECTION, Deny, "untyped rejection from a feature extractor" }
declare_tool_lint! { pub foli::MANUAL_ADMISSION, Deny, "handler calls an admission policy directly" }

pub fn register(store: &mut rustc_lint::LintStore) {
    store.register_lints(&Extractors::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<Extractors>::default()));
}

// The shared operation pass calls this once for each actual argument, not for
// its generic arguments. The solver handles blanket impls and their bounds.
pub(super) struct Contract(Option<DefId>);

impl Contract {
    pub fn find(tcx: TyCtxt<'_>) -> Self {
        let target = format!("{}::open_api::Extractor", tcx.crate_name(LOCAL_CRATE));
        Self(
            tcx.hir_free_items()
                .map(|item| item.owner_id.to_def_id())
                .find(|&id| {
                    tcx.def_kind(id) == DefKind::Trait
                        && path(tcx, id) == target
                        && tcx.generics_of(id).count() == 1
                }),
        )
    }

    pub fn check<'tcx>(&self, op: &Operation<'tcx>, span: Span, ty: Ty<'tcx>) {
        if let Some(id) = self.0
            && op.missing(id, ty)
        {
            op.tcx.emit_node_span_lint(EXTRACTOR_CONTRACT, op.hir, span, DiagDecorator(|diag| {
                diag.primary_message(format!("`{ty}` does not implement `crate::open_api::Extractor`"));
                diag.help(format!("describe the extractor's effects and typed rejections for `{ty}`, delegating to wrapped extractors where appropriate"));
            }));
        }
    }
}

impl<'tcx> Operation<'tcx> {
    pub(super) fn missing(&self, trait_id: DefId, ty: Ty<'tcx>) -> bool {
        let env = ty::TypingEnv::non_body_analysis(self.tcx, self.id);
        !self
            .tcx
            .infer_ctxt()
            .build(env.typing_mode())
            .type_implements_trait(trait_id, [ty], env.param_env)
            .may_apply()
    }
}

const POLICY: &str = "foli_axum_rate_limit::extractor::Policy";

#[derive(Default)]
struct Extractors {
    features: HashSet<String>,
    aggregates: HashSet<String>,
}

impl_lint_pass!(Extractors => [EXTRACTOR_LOCATION, EXTRACTOR_STATE, EXTRACTOR_REJECTION]);

impl<'tcx> LateLintPass<'tcx> for Extractors {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        self.aggregates = std::env::var("FOLI_LINT_AGGREGATES")
            .unwrap_or_default()
            .split(',')
            .map(str::to_owned)
            .collect();
        for item in cx.tcx.hir_free_items() {
            let id = item.owner_id.to_def_id();
            if cx.tcx.def_kind(id) == DefKind::Mod
                && matches!(cx.tcx.item_name(id).as_str(), "http" | "workflow" | "store")
            {
                let parent = cx.tcx.parent(id);
                if !parent.is_crate_root() {
                    self.features.insert(path(cx.tcx, parent));
                }
            }
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        let ItemKind::Impl(imp) = item.kind else {
            return;
        };
        let Some(header) = imp.of_trait else { return };
        if item.span.from_expansion() {
            return;
        }
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        let module = path(tcx, tcx.parent(id));
        if feature(&module).is_none()
            && !self.features.iter().any(|f| {
                module == *f || module.strip_prefix(f).is_some_and(|s| s.starts_with("::"))
            })
        {
            return;
        }
        let trait_ref = tcx
            .impl_trait_ref(id)
            .instantiate_identity()
            .skip_normalization();
        let api = path(tcx, trait_ref.def_id);
        let extraction = matches!(
            api.as_str(),
            "axum_core::extract::FromRequest"
                | "axum_core::extract::FromRequestParts"
                | "axum_core::extract::option::OptionalFromRequest"
                | "axum_core::extract::option::OptionalFromRequestParts"
        );
        if !extraction
            && api != POLICY
            && api != format!("{}::open_api::Extractor", tcx.crate_name(LOCAL_CRATE))
        {
            return;
        }
        if !module.ends_with("::http::extractor") {
            cx.emit_span_lint(EXTRACTOR_LOCATION, imp.self_ty.span, DiagDecorator(|diag| {
                diag.primary_message(format!("feature implementation of `{api}` is outside the extractor module"));
                diag.help("move the implementation to `http/extractor.rs`; keep the proof or payload with its owner");
            }));
        }
        if !extraction {
            return;
        }
        if let Some(state) = trait_ref.args.get(1).and_then(|a| a.as_type())
            && adt_path(tcx, state).is_some_and(|name| self.aggregates.contains(&name))
        {
            cx.emit_span_lint(EXTRACTOR_STATE, header.trait_ref.path.span, DiagDecorator(|diag| {
                diag.primary_message(format!("extractor is tied to aggregate router state `{state}`"));
                diag.help("implement extraction for `S: Send + Sync` and request specific dependencies with `FromRef<S>`");
            }));
        }
        for item in imp.items {
            let assoc = tcx.hir_impl_item(*item);
            if let ImplItemKind::Type(rhs) = assoc.kind
                && assoc.ident.name.as_str() == "Rejection"
            {
                let raw = tcx.type_of(assoc.owner_id).instantiate_identity();
                let ty = tcx
                    .try_normalize_erasing_regions(cx.typing_env(), raw)
                    .unwrap_or_else(|_| raw.skip_normalization());
                if matches!(ty.peel_refs().kind(), ty::Str)
                    || matches!(
                        adt_path(tcx, ty.peel_refs()).as_deref(),
                        Some(
                            "http::status::StatusCode"
                                | "http::response::Response"
                                | "alloc::string::String"
                        )
                    )
                {
                    tcx.emit_node_span_lint(EXTRACTOR_REJECTION, assoc.hir_id(), rhs.span, DiagDecorator(|diag| {
                        diag.primary_message(format!("feature extractor exposes an untyped `{ty}` rejection"));
                        diag.help("map failures to `Problem<E>` or another documented rejection; use `Infallible` when extraction cannot fail");
                    }));
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Admission(HashMap<DefId, Vec<(HirId, Span)>>);

impl Admission {
    pub fn observe(&mut self, tcx: TyCtxt<'_>, id: DefId, expr: &Expr<'_>) {
        if tcx.def_kind(id) == DefKind::AssocFn
            && tcx.item_name(id).as_str() == "admit"
            && let Some(api) = tcx.trait_of_assoc(tcx.trait_item_of(id).unwrap_or(id))
            && path(tcx, api) == POLICY
        {
            let mut owner = expr.hir_id.owner.to_def_id();
            while tcx.def_kind(owner) == DefKind::Closure {
                owner = tcx.parent(owner);
            }
            self.0
                .entry(owner)
                .or_default()
                .push((expr.hir_id, expr.span));
        }
    }

    pub fn check(&self, tcx: TyCtxt<'_>, id: DefId) {
        for &(hir, span) in self.0.get(&id).into_iter().flatten() {
            tcx.emit_node_span_lint(
                MANUAL_ADMISSION,
                hir,
                span,
                DiagDecorator(|diag| {
                    diag.primary_message("handler invokes an admission policy directly");
                    diag.help(
                        "compose the input and policy as a `RateLimited<Input, Policy>` argument",
                    );
                }),
            );
        }
    }
}
