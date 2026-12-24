//! Domain and HTTP failure boundaries. Index impls first: derives can follow their use sites.
use std::collections::{HashMap, HashSet};

use rustc_ast::MetaItemKind;
use rustc_attr_ir::{AttrArgs, Attribute};
use rustc_errors::DiagDecorator;
use rustc_hir as hir;
use rustc_hir::def::DefKind;
use rustc_hir::intravisit::{self, Visitor};
use rustc_hir::{Expr, ExprKind, ItemKind, Pat, PatKind};
use rustc_lint::{
    LateContext, LateLintPass, LintContext, LintStore, declare_tool_lint, impl_lint_pass,
};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{Span, Symbol, def_id::DefId};

declare_tool_lint! { pub foli::DOMAIN_ERROR_LOCATION, Deny, "domain errors or conversions outside their feature error module" }
declare_tool_lint! { pub foli::HTTP_ERROR_LOCATION, Deny, "HTTP problems or conversions outside the destination HTTP error module" }
declare_tool_lint! { pub foli::PROBLEM_INTERNAL_VARIANT, Deny, "an anyhow conversion without one internal server error" }
declare_tool_lint! { pub foli::PROBLEM_CAUSE, Deny, "discarding an internal cause or displaying it to clients" }
declare_tool_lint! { pub foli::INLINE_PROBLEM_MAPPING, Deny, "translating workflow failures inside a handler" }
declare_tool_lint! { pub foli::PROBLEM_CATCH_ALL, Deny, "implicit disclosure policy for new domain error variants" }

#[derive(Default)]
struct Errors {
    owners: HashSet<String>,
    domain: HashSet<DefId>,
    problems: HashSet<DefId>,
    internal: HashMap<DefId, DefId>,
    checked: HashSet<DefId>,
}
impl_lint_pass!(Errors => [DOMAIN_ERROR_LOCATION, HTTP_ERROR_LOCATION, PROBLEM_INTERNAL_VARIANT, PROBLEM_CAUSE, INLINE_PROBLEM_MAPPING, PROBLEM_CATCH_ALL]);

pub fn register(store: &mut LintStore) {
    store.register_lints(&Errors::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<Errors>::default()));
}

fn path(tcx: TyCtxt<'_>, id: DefId) -> String {
    format!(
        "{}{}",
        tcx.crate_name(id.krate),
        tcx.def_path(id).to_string_no_crate_verbose()
    )
}

fn module(tcx: TyCtxt<'_>, id: DefId) -> String {
    let Some(local) = id.as_local() else {
        return String::new();
    };
    tcx.def_path(tcx.parent_module_from_def_id(local).to_def_id())
        .to_string_no_crate_verbose()
}

// Only feature modules; CLI commands and root infrastructure have their own contracts.
fn feature(module: &str) -> Option<String> {
    let parts = module.trim_start_matches("::").split("::");
    if parts
        .clone()
        .any(|p| matches!(p, "cli" | "test" | "tests" | "fixtures"))
    {
        return None;
    }
    let mut owner = String::new();
    for p in parts {
        if matches!(
            p,
            "model" | "http" | "error" | "store" | "workflow" | "proof" | "lifecycle" | "router"
        ) {
            return (!owner.is_empty()).then_some(owner);
        }
        if p.is_empty() {
            break;
        }
        owner.push_str("::");
        owner.push_str(p);
    }
    None
}

fn adt(ty: Ty<'_>) -> Option<DefId> {
    ty.peel_refs().ty_adt_def().map(|d| d.did())
}
fn anyhow(tcx: TyCtxt<'_>, ty: Ty<'_>) -> bool {
    adt(ty).is_some_and(|id| !id.is_local() && path(tcx, id) == "anyhow::Error")
}
fn problem(tcx: TyCtxt<'_>, ty: Ty<'_>) -> Option<DefId> {
    if let ty::Adt(d, args) = ty.peel_refs().kind()
        && !d.did().is_local()
        && path(tcx, d.did()) == "sebs_problem::Problem"
    {
        return adt(args.types().next()?);
    }
    None
}

fn internal_variant(tcx: TyCtxt<'_>, id: DefId) -> Option<DefId> {
    let ItemKind::Enum(_, _, def) = tcx.hir_expect_item(id.as_local()?).kind else {
        return None;
    };
    let mut internal = None;
    for variant in def.variants {
        let mut marked = false;
        let mut status = None;
        for attr in tcx.hir_attrs(variant.hir_id) {
            let Attribute::DeriveHelper(attr) = attr else {
                continue;
            };
            let AttrArgs::Delimited(args) = &attr.args else {
                continue;
            };
            let Some(items) = MetaItemKind::list_from_tokens(args.tokens.clone()) else {
                continue;
            };
            for m in items {
                if attr.path.segments.as_ref() == [Symbol::intern("problem")]
                    && m.has_name(Symbol::intern("internal"))
                    && m.is_word()
                {
                    marked = true;
                }
                if attr.path.segments.as_ref() == [Symbol::intern("response")]
                    && m.has_name(Symbol::intern("status"))
                {
                    status = m
                        .meta_item()
                        .and_then(|m| m.name_value_literal())
                        .and_then(|lit| lit.symbol.as_str().replace('_', "").parse::<u16>().ok());
                }
            }
        }
        if marked {
            if internal.is_some()
                || !matches!(variant.data, hir::VariantData::Unit(..))
                || status.is_some_and(|s| !(500..600).contains(&s))
            {
                return None;
            }
            // Symbolic status constants are validated by the Problem derive's const assertion.
            internal = Some(variant.def_id.to_def_id());
        }
    }
    internal
}

fn callee(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<DefId> {
    match expr.kind {
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        ExprKind::Call(f, _) => match cx.typeck_results().expr_ty(f).kind() {
            ty::FnDef(id, _) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

// Walk only expressions belonging to this body (not closures or nested items).
struct Find<F>(F, Option<Span>);
impl<'tcx, F: Fn(&'tcx Expr<'tcx>) -> bool> Visitor<'tcx> for Find<F> {
    fn visit_expr(&mut self, e: &'tcx Expr<'tcx>) {
        if self.1.is_none() {
            if (self.0)(e) {
                self.1 = Some(e.span);
            } else {
                intravisit::walk_expr(self, e);
            }
        }
    }
}
fn find<'a>(e: &'a Expr<'a>, f: impl Fn(&'a Expr<'a>) -> bool) -> Option<Span> {
    let mut v = Find(f, None);
    v.visit_expr(e);
    v.1
}

fn catch_all(pat: &Pat<'_>) -> bool {
    match pat.kind {
        PatKind::Wild | PatKind::Binding(_, _, _, None) => true,
        PatKind::Ref(p, ..) | PatKind::Binding(_, _, _, Some(p)) => catch_all(p),
        PatKind::Or(ps) => ps.iter().any(catch_all),
        _ => false,
    }
}

impl Errors {
    fn owner(&self, module: &str) -> Option<String> {
        feature(module).or_else(|| self.owners.get(module).cloned())
    }

    fn require_internal(&mut self, cx: &LateContext<'_>, contract: DefId, conversion: Span) {
        if self.problems.contains(&contract)
            && !self.internal.contains_key(&contract)
            && self.checked.insert(contract)
        {
            cx.emit_span_lint(PROBLEM_INTERNAL_VARIANT, conversion, DiagDecorator(|diag| {
                diag.primary_message("this problem accepts an `anyhow::Error` without one internal 5xx variant");
                diag.span_help(cx.tcx.def_span(contract), "mark exactly one unit variant `#[problem(internal)]` and give it a 5xx response status");
            }));
        }
    }

    fn location(&self, cx: &LateContext<'_>, dest: DefId, here: &str, span: Span, http: bool) {
        let Some(owner) = self.owner(&module(cx.tcx, dest)) else {
            return;
        };
        let role = if http { "http::error" } else { "error" };
        let expected = format!("{owner}::{role}");
        if here == expected {
            return;
        }
        let (lint, msg) = if http {
            (
                HTTP_ERROR_LOCATION,
                "HTTP problem contract belongs to the destination feature",
            )
        } else {
            (
                DOMAIN_ERROR_LOCATION,
                "domain failure belongs to the feature's error module",
            )
        };
        cx.emit_span_lint(
            lint,
            span,
            DiagDecorator(|diag| {
                diag.primary_message(msg);
                diag.help(format!(
                    "move this definition or implementation to `src/{}.rs`",
                    expected.trim_start_matches("::").replace("::", "/")
                ));
            }),
        );
    }

    fn mapping<'tcx>(
        &mut self,
        cx: &LateContext<'tcx>,
        expr: &'tcx Expr<'tcx>,
        input: &'tcx Expr<'tcx>,
        arms: &'tcx [hir::Arm<'tcx>],
        handler: bool,
    ) {
        let tcx = cx.tcx;
        let types = cx.typeck_results();
        let Some(source) = adt(types.expr_ty(input)) else {
            return;
        };
        let result = path(tcx, source) == "core::result::Result";
        if !result && !self.domain.contains(&source) {
            return;
        }
        let mut mapping = None;
        let mut translation_only = true;
        for arm in arms {
            let pat = if result {
                let PatKind::TupleStruct(ref q, [inner], _) = arm.pat.kind else {
                    continue;
                };
                let Some(ctor) = cx.qpath_res(q, arm.pat.hir_id).opt_def_id() else {
                    continue;
                };
                if tcx.item_name(tcx.parent(ctor)).as_str() != "Err" {
                    continue;
                }
                inner
            } else {
                arm.pat
            };
            let Some(domain) = adt(types.pat_ty(pat)) else {
                continue;
            };
            if !self.domain.contains(&domain) {
                continue;
            }
            if arm.guard.is_some()
                || matches!(arm.body.kind,ExprKind::Block(b,_) if !b.stmts.is_empty())
            {
                translation_only = false;
            }
            let mut out = arm.body.peel_blocks();
            if let ExprKind::Ret(Some(e)) = out.kind {
                out = e.peel_blocks();
            }
            if let ExprKind::Call(_, [arg]) = out.kind
                && callee(cx, out).is_some_and(|id| {
                    matches!(tcx.def_kind(id), DefKind::Ctor(..))
                        && path(tcx, tcx.parent(id)) == "core::result::Result::Err"
                })
            {
                out = arg.peel_blocks();
            }
            let Some(contract) = problem(tcx, types.expr_ty(out)) else {
                translation_only = false;
                continue;
            };
            // Forwarding the entire error delegates the decision to its From impl.
            if let PatKind::Binding(_, binding, _, None) = pat.kind
                && let Some(id) = callee(cx, out)
                && tcx.trait_of_assoc(id).is_some_and(|tr| {
                    matches!(
                        path(tcx, tr).as_str(),
                        "core::convert::From" | "core::convert::Into"
                    )
                })
                && let ExprKind::MethodCall(_, arg, [], _) | ExprKind::Call(_, [arg]) = out.kind
                && let ExprKind::Path(ref q) = arg.kind
                && matches!(cx.qpath_res(q,arg.hir_id),hir::def::Res::Local(local) if local==binding)
            {
                continue;
            }
            if !self.problems.contains(&contract) {
                continue;
            }
            if arm.guard.is_none()
                && catch_all(pat)
                && tcx.def_kind(domain) == DefKind::Enum
                && !tcx.adt_def(domain).is_variant_list_non_exhaustive()
            {
                cx.emit_span_lint(PROBLEM_CATCH_ALL,pat.span,DiagDecorator(|diag| {
                    diag.primary_message("catch-all implicitly discloses future domain failures the same way");
                    diag.span_note(tcx.def_span(domain),"this local error enum is exhaustive");
                    diag.help("list the equivalent variants explicitly with `|` so new failures need a disclosure decision");
                }));
            }
            let mut cause = None;
            pat.walk_always(|p| {
                if anyhow(tcx, types.pat_ty(p)) {
                    cause = Some(p.span);
                }
            });
            if let Some(span) = cause {
                self.require_internal(cx, contract, expr.span);
                if let Some(&internal) = self.internal.get(&contract)
                    && let Some(bare) = find(out, |e| {
                        if let ExprKind::Path(ref q) = e.kind
                            && let Some(id) = cx.qpath_res(q, e.hir_id).opt_def_id()
                        {
                            id == internal
                                || matches!(tcx.def_kind(id), DefKind::Ctor(..))
                                    && tcx.parent(id) == internal
                        } else {
                            false
                        }
                    })
                {
                    cx.emit_span_lint(PROBLEM_CAUSE,bare,DiagDecorator(|diag| {
                        diag.primary_message("constructing a bare internal variant discards the underlying failure");
                        diag.span_note(span,"this pattern receives an `anyhow::Error`");
                        diag.help("bind the cause and return `cause.into()` or `Problem::from(cause)` instead");
                    }));
                }
            }
            mapping = Some((contract, domain));
        }
        let Some((contract, domain)) = mapping else {
            return;
        };
        let owner = expr.hir_id.owner.to_def_id();
        if !handler
            || !translation_only
            || tcx.def_kind(owner) != DefKind::Fn
            || !tcx.asyncness(owner).is_async()
        {
            return;
        }
        let output = tcx
            .fn_sig(owner)
            .instantiate_identity()
            .skip_normalization()
            .skip_binder()
            .output();
        let Some(response) = tcx.get_impl_future_output_ty(output) else {
            return;
        };
        let ty::Adt(result_def, args) = response.kind() else {
            return;
        };
        if path(tcx, result_def.did()) != "core::result::Result"
            || args.types().nth(1).and_then(|t| problem(tcx, t)) != Some(contract)
        {
            return;
        }
        let workflow = |e: &Expr<'_>| {
            find(e, |call| {
                let Some(id) = callee(cx, call) else {
                    return false;
                };
                if !matches!(tcx.def_kind(id), DefKind::Fn | DefKind::AssocFn)
                    || !module(tcx, id).split("::").any(|part| part == "workflow")
                {
                    return false;
                }
                let output = types.expr_ty(call);
                let actual = tcx.get_impl_future_output_ty(output).unwrap_or(output);
                matches!(actual.kind(),ty::Adt(def,args) if path(tcx,def.did())=="core::result::Result" && args.types().nth(1).and_then(adt)==Some(domain))
            })
        };
        let origin = if result {
            workflow(input)
        } else {
            tcx.hir_parent_iter(expr.hir_id).find_map(|(_, node)| {
                if let hir::Node::Expr(call) = node
                    && let ExprKind::MethodCall(_, recv, _, _) = call.kind
                    && let Some(id) = callee(cx, call)
                    && !id.is_local()
                    && tcx.item_name(id).as_str() == "map_err"
                    && adt(types.expr_ty(recv))
                        .is_some_and(|d| path(tcx, d) == "core::result::Result")
                {
                    workflow(recv)
                } else {
                    None
                }
            })
        };
        if let Some(origin) = origin {
            cx.emit_span_lint(INLINE_PROBLEM_MAPPING,expr.span,DiagDecorator(|diag| {
                diag.primary_message("handler translates workflow failures into HTTP problems inline");
                diag.span_note(origin.source_callsite(),"workflow result originates here");
                diag.help("implement `From<DomainError> for Problem<Contract>` in the destination `http/error.rs` and propagate with `?`");
            }));
        }
    }
}

impl<'tcx> LateLintPass<'tcx> for Errors {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        if tcx.sess.opts.test {
            return;
        }
        for item in tcx.hir_free_items() {
            let id = item.owner_id.to_def_id();
            if tcx.def_kind(id) == DefKind::Mod
                && let Some(owner) = feature(&tcx.def_path(id).to_string_no_crate_verbose())
            {
                self.owners.insert(owner);
            }
        }
        for item in tcx.hir_free_items() {
            let id = item.owner_id.to_def_id();
            if !matches!(tcx.def_kind(id), DefKind::Impl { of_trait: true }) {
                continue;
            }
            let tr = tcx
                .impl_trait_ref(id)
                .instantiate_identity()
                .skip_normalization();
            let Some(dest) = adt(tr.self_ty()) else {
                continue;
            };
            if !dest.is_local() || tr.def_id.is_local() || self.owner(&module(tcx, dest)).is_none()
            {
                continue;
            }
            match path(tcx, tr.def_id).as_str() {
                "core::error::Error" => {
                    self.domain.insert(dest);
                }
                "sebs_problem::ProblemType" if tcx.def_kind(dest) == DefKind::Enum => {
                    self.problems.insert(dest);
                    if let Some(variant) = internal_variant(tcx, dest) {
                        self.internal.insert(dest, variant);
                    }
                }
                _ => {}
            }
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::Item<'tcx>) {
        if cx.tcx.sess.opts.test || item.span.from_expansion() {
            return;
        }
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        let here = module(tcx, id);
        if self.owner(&here).is_none() {
            return;
        }
        if self.problems.contains(&id) || self.domain.contains(&id) {
            self.location(cx, id, &here, tcx.def_span(id), self.problems.contains(&id));
        }
        if !matches!(tcx.def_kind(id), DefKind::Impl { of_trait: true }) {
            return;
        }
        let tr = tcx
            .impl_trait_ref(id)
            .instantiate_identity()
            .skip_normalization();
        let (dest, src) = match path(tcx, tr.def_id).as_str() {
            "core::convert::From" | "core::convert::TryFrom" => (tr.self_ty(), tr.args.type_at(1)),
            "core::convert::Into" | "core::convert::TryInto" => (tr.args.type_at(1), tr.self_ty()),
            "core::error::Error" => {
                if let Some(d) = adt(tr.self_ty())
                    && self.domain.contains(&d)
                    && module(tcx, d) != here
                {
                    self.location(cx, d, &here, tcx.def_span(id), false);
                }
                return;
            }
            _ => return,
        };
        if let Some(d) = adt(dest)
            && self.domain.contains(&d)
        {
            self.location(cx, d, &here, tcx.def_span(id), false);
        }
        if let Some(d) = problem(tcx, dest).or_else(|| adt(dest))
            && self.problems.contains(&d)
        {
            self.location(cx, d, &here, tcx.def_span(id), true);
            if anyhow(tcx, src) {
                self.require_internal(cx, d, tcx.def_span(id));
            }
        }
    }

    fn check_path(&mut self, cx: &LateContext<'tcx>, p: &hir::Path<'tcx>, hir_id: hir::HirId) {
        if cx.tcx.sess.opts.test || p.span.from_expansion() {
            return;
        }
        let tcx = cx.tcx;
        let here = module(tcx, hir_id.owner.to_def_id());
        if !here.ends_with("::error")
            || here.contains("::http::")
            || feature(&here).is_none()
            || tcx.def_kind(hir_id.owner) == DefKind::Use
        {
            return;
        }
        if let Some(mut id) = p.res.opt_def_id() {
            if tcx.def_kind(id) == DefKind::TyAlias
                && let Some(target) =
                    adt(tcx.type_of(id).instantiate_identity().skip_normalization())
            {
                id = target;
            }
            if !id.is_local()
                && matches!(
                    path(tcx, id).as_str(),
                    "sebs_problem::Problem"
                        | "http::status::StatusCode"
                        | "axum_core::response::into_response::IntoResponse"
                )
            {
                cx.emit_span_lint(DOMAIN_ERROR_LOCATION, p.span, DiagDecorator(|diag| {
                    diag.primary_message("domain failure depends on an HTTP contract");
                    diag.help("keep typed failures here and move status selection and response conversion to `http/error.rs`");
                }));
            }
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if cx.tcx.sess.opts.test
            || expr.span.from_expansion()
            || !matches!(
                expr.kind,
                ExprKind::Match(_, _, hir::MatchSource::Normal)
                    | ExprKind::Call(..)
                    | ExprKind::MethodCall(..)
            )
        {
            return;
        }
        let tcx = cx.tcx;
        let here = module(tcx, expr.hir_id.owner.to_def_id());
        if self.owner(&here).is_none() {
            return;
        }
        if let ExprKind::Match(input, arms, _) = expr.kind {
            self.mapping(cx, expr, input, arms, here.ends_with("::http::handler"));
            return;
        }
        let types = cx.typeck_results();
        let Some(contract) = problem(tcx, types.expr_ty(expr)) else {
            return;
        };
        let Some(id) = callee(cx, expr) else { return };
        if let Some(tr) = tcx.trait_of_assoc(id)
            && matches!(
                path(tcx, tr).as_str(),
                "core::convert::From" | "core::convert::Into"
            )
        {
            let arg = match expr.kind {
                ExprKind::Call(_, [a]) | ExprKind::MethodCall(_, a, [], _) => a,
                _ => return,
            };
            if anyhow(tcx, types.expr_ty(arg)) {
                self.require_internal(cx, contract, expr.span);
            }
        }
        if let ExprKind::MethodCall(_, recv, [arg], _) = expr.kind
            && problem(tcx, types.expr_ty(recv)).is_some()
            && !id.is_local()
            && matches!(tcx.item_name(id).as_str(), "detail" | "instance" | "title")
            && let Some(cause) = find(arg, |e| {
                let Some(f) = callee(cx, e) else {
                    return false;
                };
                if f.is_local() {
                    return false;
                }
                match e.kind {
                    ExprKind::MethodCall(_, value, [], _) => {
                        e.hir_id == arg.peel_blocks().hir_id
                            && anyhow(tcx, types.expr_ty(value))
                            && tcx
                                .trait_of_assoc(f)
                                .is_some_and(|tr| path(tcx, tr) == "alloc::string::ToString")
                    }
                    ExprKind::Call(_, [value]) => {
                        anyhow(tcx, types.expr_ty(value))
                            && arg.span.from_expansion()
                            && tcx.crate_name(f.krate).as_str() == "core"
                            && matches!(
                                tcx.opt_item_name(f).map(|s| s.to_string()).as_deref(),
                                Some("new_debug" | "new_display")
                            )
                    }
                    _ => false,
                }
            })
        {
            cx.emit_span_lint(PROBLEM_CAUSE,arg.span.source_callsite(),DiagDecorator(|diag| {
                diag.primary_message("a private error is used to construct public problem text");
                diag.span_note(cause,"internal cause referenced here");
                diag.help("preserve the cause with `Problem::from(cause)` and use separate, safe client-facing text");
            }));
        }
    }
}
