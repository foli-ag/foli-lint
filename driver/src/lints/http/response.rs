use std::collections::{BTreeSet, HashMap, HashSet};

use rustc_errors::DiagDecorator;
use rustc_hir::{
    Expr, ExprKind, HirId, ImplItem, ImplItemKind, Node, PatKind, QPath, StmtKind, def::Res,
};
use rustc_infer::infer::TyCtxtInferExt;
use rustc_lint::{
    LateContext, LateLintPass, LintContext, LintStore, declare_tool_lint, impl_lint_pass,
};
use rustc_middle::ty::{self, TyCtxt, TypeckResults};
use rustc_span::{
    Span,
    def_id::{DefId, LocalDefId},
};
use rustc_trait_selection::infer::InferCtxtExt;

use super::super::open_api::{Registration, adt, inherent, literal, path, signature};

declare_tool_lint! { pub foli::RESPONSE_LOCATION, Deny, "feature transport behavior outside http/response.rs" }
declare_tool_lint! { pub foli::RESPONSE_CONTRACT, Deny, "custom success missing its runtime or OpenAPI contract" }
declare_tool_lint! { pub foli::RESPONSE_TYPED_STATUS, Deny, "raw status duplicating a typed success or carrying a forbidden body" }
declare_tool_lint! { pub foli::RESPONSE_TYPED_COOKIE, Deny, "direct Set-Cookie write bypassing the application cookie adapter" }
declare_tool_lint! { pub foli::RESPONSE_STATUS_MISMATCH, Deny, "success branch missing from the response contract" }
declare_tool_lint! { pub foli::RESPONSE_REDECLARED_CONTRACT, Deny, "rebuilding an equivalent standard response contract" }

const RUNTIME: &str = "axum_core::response::into_response::IntoResponse";
const SCHEMA: &str = "utoipa::IntoResponses";
const STATUS: &str = "http::status::StatusCode";
const JSON: &str = "sebs_utoipa_axum::response::Json";
const AXUM_JSON: &str = "axum::json::Json";
const HEADERS: &str = "http::header::map::HeaderMap";
const BUILDER: &str = "http::response::Builder";
const REDIRECT: &str = "axum::response::redirect::Redirect";

#[derive(Default)]
struct Responses {
    registered: HashSet<LocalDefId>,
    runtime: HashMap<DefId, LocalDefId>,
    schema: HashMap<DefId, LocalDefId>,
    transport: Vec<(LocalDefId, HirId, Span)>,
    cookies: bool,
}
impl_lint_pass!(Responses => [RESPONSE_LOCATION, RESPONSE_CONTRACT, RESPONSE_TYPED_STATUS, RESPONSE_TYPED_COOKIE, RESPONSE_STATUS_MISMATCH, RESPONSE_REDECLARED_CONTRACT]);

pub fn register(store: &mut LintStore) {
    store.register_lints(&Responses::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::new(Responses::default())));
}

fn standard(name: &str) -> Option<u16> {
    match name {
        JSON | AXUM_JSON => Some(200),
        "sebs_utoipa_axum::response::Created" => Some(201),
        "sebs_utoipa_axum::response::Accepted" => Some(202),
        "sebs_utoipa_axum::response::NoContent" => Some(204),
        _ => None,
    }
}

fn module(tcx: TyCtxt<'_>, id: LocalDefId) -> String {
    tcx.def_path(tcx.parent_module_from_def_id(id).to_def_id())
        .to_string_no_crate_verbose()
}

impl<'tcx> LateLintPass<'tcx> for Responses {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        self.cookies = cx
            .tcx
            .crates(())
            .iter()
            .any(|&krate| cx.tcx.crate_name(krate).as_str() == "foli_axum_cookie");
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx ImplItem<'tcx>) {
        if !matches!(item.kind, ImplItemKind::Fn(..)) {
            return;
        }
        let tcx = cx.tcx;
        let id = item.owner_id.def_id;
        let Some(tr) = tcx.impl_opt_trait_ref(tcx.parent(id.to_def_id())) else {
            return;
        };
        let tr = tr.instantiate_identity().skip_normalization();
        let Some(def) = tr.self_ty().ty_adt_def() else {
            return;
        };
        match path(tcx, tr.def_id).as_str() {
            RUNTIME => {
                self.runtime.insert(def.did(), id);
            }
            SCHEMA => {
                self.schema.insert(def.did(), id);
            }
            _ => {}
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if let Some(reg) = Registration::from_expr(cx, expr) {
            self.registered.insert(reg.handler);
        }
        if expr.span.from_expansion()
            || !matches!(
                expr.kind,
                ExprKind::Call(..)
                    | ExprKind::MethodCall(..)
                    | ExprKind::Tup(..)
                    | ExprKind::Assign(..)
            )
        {
            return;
        }
        let tcx = cx.tcx;
        let owner = expr.hir_id.owner.def_id;
        let here = module(tcx, owner);
        if !here.contains("::http::") || tcx.sess.opts.test {
            return;
        }
        let body = Body {
            tcx,
            types: cx.typeck_results(),
        };
        let mut transport = false;
        let mut cookie = false;
        match expr.kind {
            ExprKind::MethodCall(segment, receiver, [key, ..], _)
                if matches!(
                    segment.ident.as_str(),
                    "append" | "insert" | "header" | "entry"
                ) =>
            {
                if let Some(def) = body.types.type_dependent_def_id(expr.hir_id)
                    && let Some(base) = inherent(tcx, def)
                    && matches!(base.as_str(), HEADERS | BUILDER)
                    && body.name(receiver) == base
                {
                    cookie = body.cookie_key(key);
                    transport = base == BUILDER
                        || cookie
                        || body
                            .types
                            .type_dependent_def_id(receiver.hir_id)
                            .is_some_and(|method| {
                                inherent(tcx, method).as_deref() == Some("http::response::Response")
                            });
                }
            }
            ExprKind::Call(f, _) if let ty::FnDef(id, _) = body.types.expr_ty(f).kind() => {
                transport = matches!(
                    inherent(tcx, id).as_deref(),
                    Some(REDIRECT | "foli_axum_cookie::extract::Cookie")
                ) && matches!(
                    body.name(expr).as_str(),
                    REDIRECT | "foli_axum_cookie::response::SetCookie"
                );
            }
            ExprKind::Tup([key, _]) if self.cookies && body.cookie_key(key) => {
                // A header pair is a response part in an array of headers;
                // don't reject tuples used as data or matched during inspection.
                cookie = matches!(
                    tcx.parent_hir_node(expr.hir_id),
                    Node::Expr(Expr {
                        kind: ExprKind::Array(_),
                        ..
                    })
                ) && tcx.hir_parent_iter(expr.hir_id).any(|(_, node)| {
                    matches!(
                        node,
                        Node::Expr(Expr {
                            kind: ExprKind::Tup(_),
                            ..
                        })
                    )
                });
                transport = cookie;
            }
            _ => {}
        }
        if cookie && self.cookies {
            cx.emit_span_lint(RESPONSE_TYPED_COOKIE,expr.span,DiagDecorator(|d|{
                d.primary_message("direct Set-Cookie write bypasses the cookie adapter");
                d.help("use Cookie::<K>::set(token), Cookie::<K>::clear() or a shared response part in http/response.rs");
            }));
        }
        if transport && here.ends_with("::http::handler") {
            self.transport.push((owner, expr.hir_id, expr.span));
        }
        if here.ends_with("::http::response")
            && let Some(imp) = tcx.trait_impl_of_assoc(owner.to_def_id())
            && path(tcx, tcx.impl_trait_id(imp)) == RUNTIME
        {
            body.typed_status(cx, expr);
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        for &(owner, hir, span) in &self.transport {
            if self.registered.contains(&owner) {
                tcx.emit_node_span_lint(RESPONSE_LOCATION,hir,span,DiagDecorator(|d|{
                    d.primary_message("handler constructs response transport metadata");
                    d.help("return a named success such as SessionIssued(token); move cookies, redirects and headers to its IntoResponse implementation in http/response.rs");
                }));
            }
        }
        if self.registered.is_empty() {
            return;
        }
        let traits = tcx
            .all_traits_including_private()
            .filter(|&id| {
                matches!(tcx.crate_name(id.krate).as_str(), "axum_core" | "utoipa")
                    && matches!(path(tcx, id).as_str(), RUNTIME | SCHEMA)
            })
            .collect::<Vec<_>>();
        let mut checked = HashSet::new();
        let mut registered = self.registered.iter().copied().collect::<Vec<_>>();
        registered.sort_by_key(|&id| tcx.def_span(id).lo());
        for handler in registered {
            let (_, success) = signature(tcx, handler);
            let Some(def) = success.ty_adt_def() else {
                continue;
            };
            let Some(local) = def.did().as_local() else {
                continue;
            };
            if !checked.insert(success) {
                continue;
            }
            let hir = tcx.local_def_id_to_hir_id(local);
            let (infcx, env) = tcx
                .infer_ctxt()
                .build_with_typing_env(ty::TypingEnv::non_body_analysis(tcx, handler));
            for &tr in &traits {
                if !infcx.type_implements_trait(tr, [success], env).may_apply() {
                    tcx.emit_node_span_lint(RESPONSE_CONTRACT,hir,tcx.def_span(local),DiagDecorator(|d|{
                        d.primary_message(format!("registered success `{success}` does not implement `{}`",tcx.item_name(tr)));
                        d.span_label(tcx.def_span(handler),"returned here");
                        d.help("implement both axum::response::IntoResponse and utoipa::IntoResponses or return a standard typed success");
                    }));
                }
            }
            let runtime = self.runtime.get(&def.did()).copied();
            let schema = self.schema.get(&def.did()).copied();
            for id in [Some(local), runtime, schema].into_iter().flatten() {
                if !module(tcx, id).ends_with("::http::response")
                    && !tcx.def_span(id).from_expansion()
                    && (id == local || module(tcx, id) != module(tcx, local))
                {
                    tcx.emit_node_span_lint(RESPONSE_LOCATION,tcx.local_def_id_to_hir_id(id),tcx.def_span(id),DiagDecorator(|d|{
                        d.primary_message(format!("feature success `{success}` or its implementation is outside http/response.rs"));
                        d.help("move the wrapper and its response implementations together to http/response.rs; reuse it from other features");
                    }));
                }
            }
            if let (Some(runtime), Some(schema)) = (runtime, schema) {
                self.compare(tcx, runtime, schema);
            }
        }
    }
}

struct Body<'tcx> {
    tcx: TyCtxt<'tcx>,
    types: &'tcx TypeckResults<'tcx>,
}

impl<'tcx> Body<'tcx> {
    fn name(&self, expr: &Expr<'tcx>) -> String {
        adt(self.tcx, self.types.expr_ty(expr))
    }

    fn cookie_key(&self, expr: &Expr<'tcx>) -> bool {
        if let Some(value) = literal(expr) {
            return value.eq_ignore_ascii_case("set-cookie");
        }
        match expr.kind {
            ExprKind::Path(ref qpath) => match self.types.qpath_res(qpath, expr.hir_id) {
                Res::Def(_, id) if path(self.tcx, id) == "http::header::name::SET_COOKIE" => true,
                Res::Def(rustc_hir::def::DefKind::Const, id)
                    if let Some(local) = id.as_local()
                        && let Some(body) = self.tcx.hir_maybe_body_owned_by(local) =>
                {
                    literal(body.value)
                        .is_some_and(|value| value.eq_ignore_ascii_case("set-cookie"))
                        || matches!(body.value.kind,ExprKind::Path(QPath::Resolved(_,p)) if matches!(p.res,Res::Def(_,key) if path(self.tcx,key)=="http::header::name::SET_COOKIE"))
                }
                Res::Local(id)
                    if let Node::LetStmt(binding) = self.tcx.parent_hir_node(id)
                        && let Some(init) = binding.init
                        && matches!(
                            binding.pat.kind,
                            PatKind::Binding(rustc_hir::BindingMode::NONE, _, _, None)
                        ) =>
                {
                    self.cookie_key(init)
                }
                _ => false,
            },
            ExprKind::Call(f, [key])
                if let ty::FnDef(id, _) = self.types.expr_ty(f).kind()
                    && inherent(self.tcx, id).as_deref()
                        == Some("http::header::name::HeaderName")
                    && self.tcx.item_name(id).as_str() == "from_static" =>
            {
                self.cookie_key(key)
            }
            _ => false,
        }
    }

    fn status(&self, expr: &Expr<'tcx>) -> Option<u16> {
        let ExprKind::Path(ref qpath) = expr.kind else {
            return None;
        };
        let Res::Def(_, id) = self.types.qpath_res(qpath, expr.hir_id) else {
            return None;
        };
        if self.name(expr) != STATUS || inherent(self.tcx, id).as_deref() != Some(STATUS) {
            return None;
        }
        match self.tcx.item_name(id).as_str() {
            "OK" => Some(200),
            "CREATED" => Some(201),
            "ACCEPTED" => Some(202),
            "NO_CONTENT" => Some(204),
            _ => None,
        }
    }

    fn conversion(&self, expr: &'tcx Expr<'tcx>) -> Option<&'tcx Expr<'tcx>> {
        let (def, value) = match expr.kind {
            ExprKind::MethodCall(_, receiver, [], _) => {
                (self.types.type_dependent_def_id(expr.hir_id)?, receiver)
            }
            ExprKind::Call(f, [value]) if let ty::FnDef(id, _) = self.types.expr_ty(f).kind() => {
                (id, value)
            }
            _ => return None,
        };
        (self
            .tcx
            .trait_of_assoc(def)
            .is_some_and(|id| path(self.tcx, id) == RUNTIME))
        .then_some(value)
    }

    fn typed_status(&self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        let (status, payload) = if let Some(value) = self.conversion(expr) {
            match value.kind {
                ExprKind::Tup([first, .., last]) if self.status(first).is_some() => {
                    (first, Some(last))
                }
                ExprKind::Tup([.., last]) => (last, None),
                _ => (value, None),
            }
        } else if let ExprKind::Assign(lhs, rhs, _) = expr.kind
            && let ExprKind::Unary(_, call) = lhs.kind
            && let ExprKind::MethodCall(segment, receiver, _, _) = call.kind
            && segment.ident.as_str() == "status_mut"
            && let Some(def) = self.types.type_dependent_def_id(call.hir_id)
            && inherent(self.tcx, def).as_deref() == Some("http::response::Response")
        {
            // A bare status_mut says nothing about the existing body. Only
            // infer it from a fresh conversion immediately before the write.
            let ExprKind::Path(QPath::Resolved(_, p)) = receiver.kind else {
                return;
            };
            let Res::Local(id) = p.res else { return };
            let Node::LetStmt(binding) = self.tcx.parent_hir_node(id) else {
                return;
            };
            let Some(Node::Block(block)) =
                self.tcx.hir_parent_iter(expr.hir_id).nth(1).map(|(_, n)| n)
            else {
                return;
            };
            if !block.stmts.windows(2).any(|pair| {
                matches!(pair[0].kind,StmtKind::Let(local) if local.hir_id == binding.hir_id)
                    && matches!(pair[1].kind,StmtKind::Semi(write) if write.hir_id == expr.hir_id)
            }) {
                return;
            }
            let Some(payload) = binding.init.and_then(|e| self.conversion(e)) else {
                return;
            };
            (rhs, Some(payload))
        } else {
            return;
        };
        let Some(code) = self.status(status) else {
            return;
        };
        let json = payload.is_some_and(|e| matches!(self.name(e).as_str(), JSON | AXUM_JSON));
        let empty = payload.is_none_or(|e| self.types.expr_ty(e).is_unit());
        let help = match code {
            204 if json
                || payload.is_some_and(|e| {
                    self.types.expr_ty(e).peel_refs().is_str()
                        || self.name(e) == "alloc::string::String"
                }) =>
            {
                "204 cannot carry a body: return NoContent or choose a body-bearing status to preserve the payload"
            }
            204 if empty => "return NoContent instead of a raw 204",
            202 if empty => "return Accepted(()) instead of a raw 202",
            202 if json => "return Accepted(Json(value))",
            201 if json => "return Created(Json(value))",
            200 if json => "return Json(value) without the redundant status",
            _ => return,
        };
        cx.emit_span_lint(
            RESPONSE_TYPED_STATUS,
            status.span,
            DiagDecorator(|d| {
                d.primary_message(format!("raw {code} success in IntoResponse"));
                d.help(help);
            }),
        );
    }
}

#[derive(Default)]
struct Declaration {
    statuses: BTreeSet<u16>,
    exact_no_content: bool,
}

impl Responses {
    fn compare(&self, tcx: TyCtxt<'_>, runtime: LocalDefId, schema: LocalDefId) {
        let Some(declared) = self.declaration(tcx, schema, 0) else {
            return;
        };
        let mut branches = Vec::new();
        self.branches(tcx, runtime, 0, &mut branches, &mut 256);
        let mut seen = HashSet::new();
        for (code, span) in branches {
            if !seen.insert(code) || declared.statuses.contains(&code) {
                continue;
            }
            tcx.emit_node_span_lint(RESPONSE_STATUS_MISMATCH,tcx.local_def_id_to_hir_id(runtime),span,DiagDecorator(|d|{
                d.primary_message(format!("runtime success {code} is missing from IntoResponses"));
                d.span_label(tcx.def_span(schema),"incomplete response declaration");
                d.help("extend the response map with the corresponding typed response's responses() for this branch");
            }));
        }
        if declared.exact_no_content && seen == HashSet::from([204]) {
            tcx.emit_node_span_lint(
                RESPONSE_REDECLARED_CONTRACT,
                tcx.local_def_id_to_hir_id(schema),
                tcx.def_span(schema),
                DiagDecorator(|d| {
                    d.primary_message(
                        "manual 204 entry reproduces the standard NoContent contract",
                    );
                    d.help("delegate directly to NoContent::responses()");
                }),
            );
        }
    }

    fn branches(
        &self,
        tcx: TyCtxt<'_>,
        method: LocalDefId,
        depth: u8,
        out: &mut Vec<(u16, Span)>,
        budget: &mut usize,
    ) {
        if depth >= 12 || *budget == 0 {
            return;
        }
        *budget -= 1;
        let body = Body {
            tcx,
            types: tcx.typeck(method),
        };
        let mut stack = vec![tcx.hir_body_owned_by(method).value];
        while let Some(expr) = stack.pop() {
            match expr.kind {
                ExprKind::Block(block, _) => stack.extend(block.expr),
                ExprKind::Match(_, arms, _) => stack.extend(arms.iter().map(|arm| arm.body)),
                ExprKind::If(_, yes, no) => {
                    stack.push(yes);
                    stack.extend(no);
                }
                ExprKind::Ret(value) => stack.extend(value),
                _ => {
                    let Some(value) = body.conversion(expr) else {
                        continue;
                    };
                    let value = match value.kind {
                        ExprKind::Tup([first, .., _]) if body.name(first) == STATUS => first,
                        ExprKind::Tup([.., last]) => last,
                        _ => value,
                    };
                    if let Some(code) = standard(&body.name(value)).or_else(|| body.status(value)) {
                        out.push((code, value.span));
                    } else if let Some(def) = body.types.expr_ty(value).ty_adt_def()
                        && let Some(&next) = self.runtime.get(&def.did())
                    {
                        let start = out.len();
                        self.branches(tcx, next, depth + 1, out, budget);
                        for (_, span) in &mut out[start..] {
                            *span = value.span;
                        }
                    }
                }
            }
        }
    }

    // Only accept a direct delegate, a closed series of extensions of the
    // returned map, or a literal BTreeMap. Unknown statements invalidate it.
    fn declaration(&self, tcx: TyCtxt<'_>, method: LocalDefId, depth: u8) -> Option<Declaration> {
        if depth >= 12 {
            return None;
        }
        let body = Body {
            tcx,
            types: tcx.typeck(method),
        };
        let ExprKind::Block(mut block, _) = tcx.hir_body_owned_by(method).value.kind else {
            return None;
        };
        while block.stmts.is_empty()
            && let ExprKind::Block(inner, _) = block.expr?.kind
        {
            block = inner;
        }
        let tail = block.expr?;
        let delegate = |expr: &Expr<'_>| {
            let ExprKind::Call(f, []) = expr.kind else {
                return None;
            };
            let ty::FnDef(id, args) = body.types.expr_ty(f).kind() else {
                return None;
            };
            if path(tcx, id) != "utoipa::IntoResponses::responses" {
                return None;
            }
            let ty = args.skip_binder().type_at(0);
            if let Some(code) = standard(&adt(tcx, ty)) {
                return Some(BTreeSet::from([code]));
            }
            let next = *self.schema.get(&ty.ty_adt_def()?.did())?;
            Some(self.declaration(tcx, next, depth + 1)?.statuses)
        };
        if block.stmts.is_empty() {
            if let Some(statuses) = delegate(tail) {
                return Some(Declaration {
                    statuses,
                    exact_no_content: false,
                });
            }
            return body.literal_map(tail);
        }
        let (first, rest) = block.stmts.split_first()?;
        let StmtKind::Let(binding) = first.kind else {
            return None;
        };
        let PatKind::Binding(_, id, _, None) = binding.pat.kind else {
            return None;
        };
        let same = |e: &Expr<'_>| matches!(e.kind,ExprKind::Path(QPath::Resolved(_,p)) if matches!(p.res,Res::Local(other) if other==id));
        if !same(tail) {
            return None;
        }
        let mut statuses = delegate(binding.init?)?;
        for stmt in rest {
            let StmtKind::Semi(expr) = stmt.kind else {
                return None;
            };
            let ExprKind::MethodCall(_, receiver, [other], _) = expr.kind else {
                return None;
            };
            if !same(receiver)
                || path(tcx, body.types.type_dependent_def_id(expr.hir_id)?)
                    != "core::iter::traits::collect::Extend::extend"
            {
                return None;
            }
            statuses.extend(delegate(other)?);
        }
        Some(Declaration {
            statuses,
            exact_no_content: false,
        })
    }
}

impl<'tcx> Body<'tcx> {
    fn strip_into(&self, expr: &'tcx Expr<'tcx>) -> &'tcx Expr<'tcx> {
        if let ExprKind::MethodCall(_, value, [], _) = expr.kind
            && let Some(id) = self.types.type_dependent_def_id(expr.hir_id)
            && path(self.tcx, id) == "core::convert::Into::into"
        {
            value
        } else {
            expr
        }
    }

    fn literal_map(&self, tail: &'tcx Expr<'tcx>) -> Option<Declaration> {
        let ExprKind::Call(f, [array]) = tail.kind else {
            return None;
        };
        let ty::FnDef(id, _) = self.types.expr_ty(f).kind() else {
            return None;
        };
        if path(self.tcx, id) != "core::convert::From::from"
            || self.name(tail) != "alloc::collections::btree::map::BTreeMap"
        {
            return None;
        }
        let ExprKind::Array(entries) = array.kind else {
            return None;
        };
        let mut result = Declaration::default();
        for entry in entries {
            let ExprKind::Tup([key, value]) = entry.kind else {
                return None;
            };
            let code = literal(self.strip_into(key))?.parse::<u16>().ok()?;
            result.statuses.insert(code);
            if entries.len() == 1
                && code == 204
                && let ExprKind::Call(f, [description]) = self.strip_into(value).kind
                && let ty::FnDef(id, _) = self.types.expr_ty(f).kind()
                && inherent(self.tcx, id).as_deref() == Some("utoipa::openapi::response::Response")
                && self.tcx.item_name(id).as_str() == "new"
                && literal(description).as_deref() == Some("No Content")
            {
                result.exact_no_content = true;
            }
        }
        Some(result)
    }
}
