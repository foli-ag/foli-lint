use super::super::store::database_handle;
use rustc_errors::DiagDecorator;
use rustc_hir::def::DefKind;
use rustc_hir::{Item, ItemKind};
use rustc_lint::{LateContext, LateLintPass, LintContext, declare_tool_lint, impl_lint_pass};
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::def_id::{DefId, DefIndex, LOCAL_CRATE};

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

    // Use the defining crate and module, never the pretty-printer's visible re-export.
    fn path(tcx: TyCtxt<'_>, id: DefId) -> String {
        format!(
            "{}{}",
            tcx.crate_name(id.krate),
            tcx.def_path(id).to_string_no_crate_verbose()
        )
    }

    fn is_defined(tcx: TyCtxt<'_>, aggregate: &str) -> bool {
        let matches = |id| {
            Self::path(tcx, id) == aggregate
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
        if !Self::path(tcx, tcx.parent(id)).ends_with("::http::handler") {
            return;
        }

        let signature = tcx.fn_sig(id).instantiate_identity();
        let signature = tcx
            .try_normalize_erasing_regions(cx.typing_env(), signature)
            .unwrap_or_else(|_| signature.skip_normalization());
        for (input, ty) in sig.decl.inputs.iter().zip(signature.skip_binder().inputs()) {
            if let ty::Adt(extractor, args) = ty.kind()
                && !extractor.did().is_local()
                && Self::path(tcx, extractor.did()) == "axum::extract::state::State"
                && let Some(state) = args.first().and_then(|arg| arg.as_type())
                && let ty::Adt(inner, _) = state.kind()
                && let path = Self::path(tcx, inner.did())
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

use rustc_hir::{
    self as hir, Expr, ExprKind, FnRetTy, HirId, QPath,
    intravisit::{self, Visitor},
};
use rustc_middle::ty::Ty;
use rustc_span::{FileName, Span, def_id::LocalDefId};
use std::collections::{HashMap, HashSet};

declare_tool_lint! { pub foli::HANDLER_LOCATION, Deny, "operation defined outside its feature handler module" }
declare_tool_lint! { pub foli::HTTP_PERSISTENCE, Deny, "access to persistence from a feature HTTP module" }
declare_tool_lint! { pub foli::HANDLER_WORKFLOW_CONSTRUCTION, Deny, "workflow constructed by the HTTP layer" }
declare_tool_lint! { pub foli::HANDLER_JSON, Deny, "wrong JSON wrapper, spelling or body argument position" }
declare_tool_lint! { pub foli::HANDLER_RESULT, Deny, "untyped HTTP operation result" }

pub fn register(store: &mut rustc_lint::LintStore) {
    store.register_lints(&Handlers::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<Handlers>::default()));
}

#[derive(Default)]
struct Handlers {
    registrations: HashMap<DefId, HashSet<String>>,
    annotated: HashSet<(DefId, String)>,
    workflows: HashSet<DefId>,
    admission: super::extractor::Admission,
}

// rustc can skip a pass when all its declared lints are allowed. Include
// checks delegated to the operation's extractor and payload helpers too.
impl_lint_pass!(Handlers => [
    HANDLER_LOCATION, HTTP_PERSISTENCE, HANDLER_WORKFLOW_CONSTRUCTION, HANDLER_JSON, HANDLER_RESULT,
    super::extractor::EXTRACTOR_CONTRACT, super::extractor::MANUAL_ADMISSION,
    super::model::HTTP_MODEL_LOCATION, super::model::HTTP_TYPED_INPUT, super::model::HTTP_TYPED_OUTPUT,
    super::model::HTTP_WRITE_ONLY_INPUT, super::model::HTTP_UNKNOWN_FIELDS, super::model::HTTP_UNTAGGED_OUTCOME,
]);

pub(super) fn path(tcx: TyCtxt<'_>, id: DefId) -> String {
    HandlerState::path(tcx, id)
}

pub(super) fn adt_path(tcx: TyCtxt<'_>, ty: Ty<'_>) -> Option<String> {
    ty.ty_adt_def().map(|adt| path(tcx, adt.did()))
}

pub(super) const JSON: &str = "sebs_utoipa_axum::response::Json";
pub(super) const AXUM_JSON: &str = "axum::json::Json";

pub(super) fn feature(module: &str) -> Option<&str> {
    module
        .split_once("::http::")
        .map(|(root, _)| root)
        .or_else(|| module.strip_suffix("::http"))
}

fn called(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<DefId> {
    match expr.kind {
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        ExprKind::Call(callee, _) => match cx.typeck_results().expr_ty(callee).kind() {
            ty::FnDef(id, _) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

// Use the expanded Axum registration, including the MethodRouter::on calls emitted by
// utoipa_axum::routes!. This also follows renamed imports and local function bindings.
impl Handlers {
    fn registration(&mut self, cx: &LateContext<'_>, expr: &Expr<'_>, id: DefId, scope: &str) {
        let tcx = cx.tcx;
        if tcx.crate_name(id.krate).as_str() != "axum"
            || id.is_local()
            || !matches!(tcx.def_kind(id), DefKind::Fn | DefKind::AssocFn)
            || !matches!(
                tcx.item_name(id).as_str(),
                "get"
                    | "put"
                    | "post"
                    | "delete"
                    | "head"
                    | "patch"
                    | "options"
                    | "trace"
                    | "any"
                    | "on"
                    | "connect"
            )
        {
            return;
        }
        let parent = tcx.parent(id);
        let router = if tcx.def_kind(parent) == DefKind::Mod {
            path(tcx, parent) == "axum::routing::method_routing"
        } else {
            tcx.inherent_impl_of_assoc(id).is_some_and(|imp| {
                adt_path(tcx, tcx.type_of(imp).instantiate_identity().skip_norm_wip()).as_deref()
                    == Some("axum::routing::method_routing::MethodRouter")
            })
        };
        if !router {
            return;
        }
        let (ExprKind::Call(_, args) | ExprKind::MethodCall(_, _, args, _)) = expr.kind else {
            return;
        };
        if let Some(handler) = args.last()
            && let ty::FnDef(handler_id, _) = cx.typeck_results().expr_ty(handler).kind()
            && handler_id.is_local()
            && tcx.def_kind(handler_id) == DefKind::Fn
        {
            let handler_module = path(tcx, tcx.parent(handler_id));
            if let Some(owner) = feature(scope).or_else(|| feature(&handler_module)) {
                self.registrations
                    .entry(handler_id)
                    .or_default()
                    .insert(owner.to_owned());
            }
        }
    }

    fn discover(&mut self, tcx: TyCtxt<'_>) {
        // Source checks reject additional declarations, even inactive ones.
        // In typed-only runs never guess between multiple active candidates.
        let mut workflows = HashMap::new();
        for item in tcx.hir_free_items().map(|id| tcx.hir_item(id)) {
            let ItemKind::Struct(ident, ..) = item.kind else {
                continue;
            };
            let id = item.owner_id.to_def_id();
            if !item.span.from_expansion() {
                if let FileName::Real(file) = tcx.sess.source_map().span_to_filename(item.span)
                    && let Some(path) = file.local_path()
                    && path.ends_with("workflow.rs")
                {
                    workflows
                        .entry(path.to_owned())
                        .and_modify(|sole| *sole = None)
                        .or_insert(Some(id));
                }
                continue;
            }
            // Pair the sibling generated by this exact attribute expansion
            // with the original function in the same module.
            if let Some(mac) = item.span.ctxt().outer_expn_data().macro_def_id
                && path(tcx, mac) == "utoipa_gen::path"
                && let Some(name) = ident.name.as_str().strip_prefix("__path_")
            {
                self.annotated.insert((tcx.parent(id), name.to_owned()));
            }
        }
        self.workflows.extend(workflows.into_values().flatten());
    }

    fn check_parameters<'tcx>(&self, cx: &LateContext<'tcx>, id: DefId, sig: &hir::FnSig<'tcx>) {
        if feature(&path(cx.tcx, id)).is_none() {
            return;
        }
        let signature = signature(cx.tcx, id);
        for (input, &ty) in sig.decl.inputs.iter().zip(signature.inputs()) {
            if contains(ty, &|ty| database_handle(cx.tcx, ty)) {
                cx.emit_span_lint(HTTP_PERSISTENCE, input.span, DiagDecorator(|diag| {
                    diag.primary_message(format!("HTTP code accepts a database or store handle via `{ty}`"));
                    diag.help("inject a workflow with `State` and move persistence into a workflow method");
                }));
            }
        }
    }

    fn construction(&self, cx: &LateContext<'_>, expr: &Expr<'_>, callee: Option<DefId>) {
        let tcx = cx.tcx;
        let mut result = cx.typeck_results().expr_ty(expr);
        if matches!(
            adt_path(tcx, result).as_deref(),
            Some("core::result::Result" | "core::option::Option")
        ) && let ty::Adt(_, args) = result.kind()
        {
            result = args.type_at(0);
        }
        let Some(adt) = result.ty_adt_def() else {
            return;
        };
        if !self.workflows.contains(&adt.did()) {
            return;
        }
        let constructs = match expr.kind {
            ExprKind::Struct(..) => true,
            ExprKind::Path(ref p) => matches!(
                cx.qpath_res(p, expr.hir_id),
                hir::def::Res::Def(DefKind::Ctor(..), _)
            ),
            ExprKind::Call(..) | ExprKind::MethodCall(..) => callee.is_some_and(|id| {
                if matches!(tcx.def_kind(id), DefKind::Ctor(..)) {
                    return tcx.parent(id) == adt.did();
                }
                // Forwarding an injected value or cloning it isn't construction.
                if tcx.def_kind(id) != DefKind::AssocFn {
                    return false;
                }
                let api = tcx.trait_item_of(id).unwrap_or(id);
                if let Some(trait_id) = tcx.trait_of_assoc(api) {
                    return matches!(
                        path(tcx, trait_id).as_str(),
                        "core::default::Default" | "core::convert::From" | "core::convert::TryFrom"
                    );
                }
                // Compare the declaration before substituting the call's generic
                // arguments: Option<Workflow>::unwrap returns T, not a workflow factory.
                let sig = signature(tcx, id);
                let mut declared = sig.output();
                if let ty::Adt(def, args) = declared.kind()
                    && matches!(
                        path(tcx, def.did()).as_str(),
                        "core::result::Result" | "core::option::Option"
                    )
                {
                    declared = args.type_at(0);
                }
                declared.ty_adt_def() == Some(adt)
                    && !sig
                        .inputs()
                        .iter()
                        .any(|t| t.peel_refs().ty_adt_def() == Some(adt))
            }),
            _ => false,
        };
        if constructs {
            cx.emit_span_lint(HANDLER_WORKFLOW_CONSTRUCTION, expr.span, DiagDecorator(|diag| {
                diag.primary_message(format!("HTTP code constructs workflow `{result}` directly"));
                diag.help(format!("construct it in `state.rs`, implement `FromRef` and inject `State<{result}>` into the handler"));
            }));
        }
    }
}

fn signature<'tcx>(tcx: TyCtxt<'tcx>, id: DefId) -> ty::FnSig<'tcx> {
    let sig = tcx.fn_sig(id).instantiate_identity();
    let sig = tcx
        .try_normalize_erasing_regions(ty::TypingEnv::non_body_analysis(tcx, id), sig)
        .unwrap_or_else(|_| sig.skip_normalization());
    tcx.instantiate_bound_regions_with_erased(sig)
}

fn contains<'tcx>(ty: Ty<'tcx>, test: &impl Fn(Ty<'tcx>) -> bool) -> bool {
    test(ty)
        || match ty.kind() {
            ty::Adt(_, args) => args.types().any(|t| contains(t, test)),
            ty::Tuple(tys) => tys.iter().any(|t| contains(t, test)),
            ty::Ref(_, inner, _) | ty::Slice(inner) | ty::Array(inner, _) => contains(inner, test),
            _ => false,
        }
}

fn persistence_call<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>, id: DefId) -> bool {
    let tcx = cx.tcx;
    let id = tcx.trait_item_of(id).unwrap_or(id);
    if id.is_local() {
        if !path(tcx, id).contains("::store::") {
            return false;
        }
        // Use the instantiated types at the call: an extension accessor can
        // return Store<'_, Self>, and a proof can have its own inherent methods.
        let types = cx.typeck_results();
        let handle = |arg: &Expr<'_>| database_handle(tcx, types.expr_ty_adjusted(arg));
        return database_handle(tcx, types.expr_ty(expr))
            || match expr.kind {
                ExprKind::MethodCall(_, receiver, args, _) => {
                    handle(receiver) || args.iter().any(handle)
                }
                ExprKind::Call(_, args) => args.iter().any(handle),
                _ => false,
            };
    }
    if !tcx.crate_name(id.krate).as_str().starts_with("sqlx_") {
        return false;
    }
    if let Some(trait_id) = tcx.trait_of_assoc(id) {
        return matches!(
            path(tcx, trait_id).as_str(),
            "sqlx_core::executor::Executor"
                | "sqlx_core::acquire::Acquire"
                | "sqlx_core::connection::Connection"
                | "sqlx_core::transaction::TransactionManager"
        );
    }
    let Some(imp) = tcx.inherent_impl_of_assoc(id) else {
        return false;
    };
    let receiver = tcx.type_of(imp).instantiate_identity().skip_norm_wip();
    (database_handle(tcx, receiver)
        && matches!(
            tcx.item_name(id).as_str(),
            "begin"
                | "begin_with"
                | "try_begin"
                | "acquire"
                | "try_acquire"
                | "commit"
                | "rollback"
                | "connect"
                | "connect_with"
                | "transaction"
        ))
        || (matches!(
            adt_path(tcx, receiver).as_deref(),
            Some(
                "sqlx_core::query::Query"
                    | "sqlx_core::query::Map"
                    | "sqlx_core::query_as::QueryAs"
                    | "sqlx_core::query_scalar::QueryScalar"
                    | "sqlx_core::raw_sql::RawSql"
            )
        ) && matches!(
            tcx.item_name(id).as_str(),
            "execute"
                | "execute_many"
                | "fetch"
                | "fetch_one"
                | "fetch_optional"
                | "fetch_all"
                | "fetch_many"
        ))
}

impl<'tcx> LateLintPass<'tcx> for Handlers {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        self.discover(cx.tcx);
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        if let ItemKind::Fn { sig, .. } = item.kind {
            self.check_parameters(cx, item.owner_id.to_def_id(), &sig);
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::ImplItem<'tcx>) {
        if let hir::ImplItemKind::Fn(sig, _) = item.kind {
            self.check_parameters(cx, item.owner_id.to_def_id(), &sig);
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if !matches!(
            expr.kind,
            ExprKind::Call(..)
                | ExprKind::MethodCall(..)
                | ExprKind::Struct(..)
                | ExprKind::Path(..)
        ) {
            return;
        }
        let scope = path(cx.tcx, expr.hir_id.owner.to_def_id());
        let callee = called(cx, expr);
        if let Some(id) = callee {
            self.registration(cx, expr, id, &scope);
            self.admission.observe(cx.tcx, id, expr);
        }
        if feature(&scope).is_none() {
            return;
        }
        if callee.is_some_and(|id| persistence_call(cx, expr, id)) {
            cx.emit_span_lint(HTTP_PERSISTENCE, expr.span, DiagDecorator(|diag| {
                diag.primary_message("HTTP code accesses persistence directly");
                diag.help("move this operation into a workflow method; call the injected workflow instead");
            }));
        }
        if !self.workflows.is_empty() {
            self.construction(cx, expr, callee);
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        let mut models = super::model::Models::new(tcx);
        let contract = super::extractor::Contract::find(tcx);
        for item in tcx.hir_free_items().map(|id| tcx.hir_item(id)) {
            let ItemKind::Fn { sig, ident, .. } = item.kind else {
                continue;
            };
            let id = item.owner_id.to_def_id();
            let module = path(tcx, tcx.parent(id));
            let registered = self.registrations.get(&id);
            if registered.is_none()
                && !self
                    .annotated
                    .contains(&(tcx.parent(id), ident.name.to_string()))
            {
                continue;
            }
            if !module.ends_with("::http::handler")
                || registered.is_some_and(|owners| !owners.contains(feature(&module).unwrap_or("")))
            {
                tcx.emit_node_span_lint(HANDLER_LOCATION, item.hir_id(), ident.span, DiagDecorator(|diag| {
                    diag.primary_message(format!("operation `{ident}` is outside the owning feature's HTTP handler module"));
                    diag.help("define the operation in the registering feature's `http/handler.rs`; leave private helpers unannotated");
                }));
            }
            self.admission.check(tcx, id);
            let signature = signature(tcx, id);
            let mut output = signature.output();
            if sig.header.is_async() {
                let Some(inner) = tcx.get_impl_future_output_ty(output) else {
                    continue;
                };
                output = inner;
            }
            let op = Operation {
                tcx,
                id: item.owner_id.def_id,
                hir: item.hir_id(),
                output: sig.decl.output.span(),
            };
            for (index, (input, &ty)) in sig.decl.inputs.iter().zip(signature.inputs()).enumerate()
            {
                op.json(input, ty, index + 1 < signature.inputs().len());
                contract.check(&op, input.span, ty);
                models.input(&op, input.span, ty);
            }
            if let FnRetTy::Return(ret) = sig.decl.output {
                op.json(ret, output, false);
            }
            models.output(&op, op.result(output));
        }
        models.finish(tcx);
    }
}

pub(super) struct Operation<'tcx> {
    pub tcx: TyCtxt<'tcx>,
    pub id: LocalDefId,
    pub hir: HirId,
    pub output: Span,
}

impl<'tcx> Operation<'tcx> {
    fn result(&self, output: Ty<'tcx>) -> Ty<'tcx> {
        let mut success = output;
        let mut bad_error = false;
        if let ty::Adt(def, args) = output.kind()
            && path(self.tcx, def.did()) == "core::result::Result"
        {
            success = args.type_at(0);
            bad_error =
                adt_path(self.tcx, args.type_at(1)).as_deref() != Some("sebs_problem::Problem");
        }
        if bad_error
            || matches!(
                success.kind(),
                ty::Alias(
                    _,
                    ty::AliasTy {
                        kind: ty::Opaque { .. },
                        ..
                    }
                )
            )
            || matches!(success.kind(), ty::Tuple(fields) if !fields.is_empty())
            || matches!(
                adt_path(self.tcx, success).as_deref(),
                Some("http::response::Response" | "http::status::StatusCode")
            )
        {
            self.tcx.emit_node_span_lint(HANDLER_RESULT, self.hir, self.output, DiagDecorator(|diag| {
                diag.primary_message(format!("operation returns `{output}` without a concrete success and typed problem contract"));
                diag.help("return a named success such as `Json<T>` or `NoContent`, or `Result<Success, sebs_problem::Problem<E>>`");
            }));
        }
        success
    }

    fn json(&self, syntax: &'tcx hir::Ty<'tcx>, ty: Ty<'tcx>, not_last: bool) {
        let mut inner = ty;
        while let ty::Adt(def, args) = inner.kind() {
            if !matches!(
                path(self.tcx, def.did()).as_str(),
                "core::option::Option"
                    | "core::result::Result"
                    | "foli_axum_rate_limit::extractor::RateLimited"
            ) {
                break;
            }
            let Some(first) = args.types().next() else {
                return;
            };
            inner = first;
        }
        let api = adt_path(self.tcx, inner);
        if api.as_deref() == Some("axum::extract::state::State") {
            return;
        }
        let axum = contains(inner, &|t| {
            adt_path(self.tcx, t).as_deref() == Some(AXUM_JSON)
        });
        let json = contains(inner, &|t| adt_path(self.tcx, t).as_deref() == Some(JSON));
        if !axum && !json {
            if not_last
                && matches!(
                    api.as_deref(),
                    Some(
                        "axum::form::Form"
                            | "axum::extract::multipart::Multipart"
                            | "axum::extract::raw_form::RawForm"
                            | "bytes::bytes::Bytes"
                            | "alloc::string::String"
                    )
                )
            {
                self.tcx.emit_node_span_lint(
                    HANDLER_JSON,
                    self.hir,
                    syntax.span,
                    DiagDecorator(|diag| {
                        diag.primary_message("body-consuming extractor precedes another argument");
                        diag.help("move the body extractor to the last argument");
                    }),
                );
            }
            return;
        }
        let mut spelling = JsonSpelling {
            tcx: self.tcx,
            visible: false,
            renamed: false,
        };
        spelling.visit_ty_unambig(syntax);
        if axum || spelling.renamed || !spelling.visible || not_last {
            self.tcx.emit_node_span_lint(HANDLER_JSON, self.hir, syntax.span, DiagDecorator(|diag| {
                diag.primary_message("JSON operation does not expose the expected extractor or response contract");
                if axum || spelling.renamed || !spelling.visible {
                    diag.help("use `sebs_utoipa_axum::response::Json`, keeping `Json` visible in the signature for Utoipa");
                }
                if not_last {
                    diag.help("move the entire body-consuming argument to the last position");
                }
            }));
        }
    }
}

struct JsonSpelling<'tcx> {
    tcx: TyCtxt<'tcx>,
    visible: bool,
    renamed: bool,
}

impl<'tcx> Visitor<'tcx> for JsonSpelling<'tcx> {
    fn visit_ty(&mut self, ty: &'tcx hir::Ty<'tcx, hir::AmbigArg>) {
        if let hir::TyKind::Path(QPath::Resolved(_, p)) = ty.kind
            && let Some(id) = p.res.opt_def_id()
            && path(self.tcx, id) == JSON
            && let Some(segment) = p.segments.last()
        {
            self.visible = true;
            self.renamed |= segment.ident.name.as_str() != "Json";
        }
        intravisit::walk_ty(self, ty);
    }
}
