//! Pair the expanded operation with its original attribute, not with a guessed
//! handler name. The HTTP passes also consume this index and the resolved calls.
use std::collections::{HashMap, HashSet};

use rustc_ast::{LitKind, attr::AttributeExt, token::TokenKind as Token, tokenstream::TokenTree};
use rustc_attr_ir::{AttrArgs, Attribute};
use rustc_errors::DiagDecorator;
use rustc_hir::{Expr, ExprKind, ItemKind, Node, QPath, def::Res};
use rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};
use rustc_lint::{
    LateContext, LateLintPass, LintContext, LintStore, declare_tool_lint, impl_lint_pass,
};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{
    Span,
    def_id::{DefId, LocalDefId},
};

declare_tool_lint! { pub foli::OPENAPI_INFERRED_CONTRACT, Deny, "manually overriding an inferred operation contract" }
declare_tool_lint! { pub foli::OPENAPI_PARAMETER_SOURCE, Deny, "missing or competing parameter owners" }
declare_tool_lint! { pub foli::OPENAPI_OPERATION_DOCS, Deny, "registered operation without summary and description" }
declare_tool_lint! { pub foli::OPENAPI_OPERATION_PATCH, Deny, "patching one generated operation" }
declare_tool_lint! { pub foli::OPENAPI_FIELD_DOCS, Warn, "undocumented client-visible schema member" }

#[derive(Default)]
struct OpenApi<'tcx> {
    operations: HashMap<LocalDefId, Operation>,
    mounted: HashSet<LocalDefId>,
    params: HashMap<Span, Vec<Ty<'tcx>>>,
    schemas: HashSet<DefId>,
    described: HashSet<(Ty<'tcx>, Ty<'tcx>)>,
    delegates: HashMap<DefId, Vec<Ty<'tcx>>>,
}
impl_lint_pass!(OpenApi<'_> => [OPENAPI_INFERRED_CONTRACT, OPENAPI_PARAMETER_SOURCE, OPENAPI_OPERATION_DOCS, OPENAPI_OPERATION_PATCH, OPENAPI_FIELD_DOCS]);

pub fn register(store: &mut LintStore) {
    store.register_lints(&OpenApi::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::new(OpenApi::default())));
}

pub(super) fn path(tcx: TyCtxt<'_>, id: DefId) -> String {
    format!(
        "{}{}",
        tcx.crate_name(id.krate),
        tcx.def_path(id).to_string_no_crate_verbose()
    )
}

pub(super) fn adt(tcx: TyCtxt<'_>, ty: Ty<'_>) -> String {
    ty.peel_refs()
        .ty_adt_def()
        .map(|d| path(tcx, d.did()))
        .unwrap_or_default()
}

pub(super) fn inherent(tcx: TyCtxt<'_>, id: DefId) -> Option<String> {
    let imp = tcx.inherent_impl_of_assoc(id)?;
    Some(adt(
        tcx,
        tcx.type_of(imp).instantiate_identity().skip_normalization(),
    ))
}

pub(super) fn literal(expr: &Expr<'_>) -> Option<String> {
    if let ExprKind::Lit(lit) = expr.kind
        && let LitKind::Str(value, _) = lit.node
    {
        Some(value.to_string())
    } else {
        None
    }
}

pub(super) fn signature<'tcx>(tcx: TyCtxt<'tcx>, id: LocalDefId) -> (Vec<Ty<'tcx>>, Ty<'tcx>) {
    let sig = tcx
        .fn_sig(id)
        .instantiate_identity()
        .skip_normalization()
        .skip_binder();
    let mut output = tcx
        .get_impl_future_output_ty(sig.output())
        .unwrap_or(sig.output());
    if let ty::Adt(def, args) = output.kind()
        && path(tcx, def.did()) == "core::result::Result"
    {
        output = args.type_at(0);
    }
    (sig.inputs().to_vec(), output)
}

pub(super) struct Registration {
    pub handler: LocalDefId,
    pub site: Span,
    pub shared: bool,
}

impl Registration {
    pub fn from_expr<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Self> {
        let ExprKind::MethodCall(_, _, [_, handler], _) = expr.kind else {
            return None;
        };
        let tcx = cx.tcx;
        let expansion = expr.span.ctxt().outer_expn_data();
        if path(tcx, expansion.macro_def_id?) != "utoipa_axum::routes" {
            return None;
        }
        let ty::FnDef(id, _) = cx.typeck_results().expr_ty(handler).kind() else {
            return None;
        };
        let shared = expr.span.macro_backtrace().any(|frame| {
            frame.macro_def_id.is_some_and(|id| {
                id.is_local()
                    && tcx.item_name(id).as_str() == "route"
                    && tcx.def_path(tcx.parent(id)).to_string_no_crate_verbose() == "::open_api"
            })
        });
        Some(Self {
            handler: id.as_local()?,
            site: expr.span.source_callsite(),
            shared,
        })
    }
}

#[derive(Default)]
pub(super) struct Operation {
    pub attr: Span,
    pub methods: Vec<String>,
    pub url: Option<String>,
    overrides: Vec<String>,
    inline_params: bool,
    typed_params: usize,
}

// The macro has consumed the attribute. Lex its call site, keeping literals
// intact and ignoring comments, nested options and commas inside them.
fn tokens(source: &str) -> Vec<&str> {
    let mut pos = 0;
    tokenize(source, FrontmatterAllowed::No)
        .filter_map(|token| {
            let start = pos;
            pos += token.len as usize;
            (!matches!(
                token.kind,
                TokenKind::Whitespace
                    | TokenKind::LineComment { .. }
                    | TokenKind::BlockComment { .. }
            ))
            .then_some(&source[start..pos])
        })
        .collect()
}

impl Operation {
    pub fn collect(tcx: TyCtxt<'_>) -> HashMap<LocalDefId, Self> {
        let mut attributes = HashMap::new();
        let mut functions = Vec::new();
        for item in tcx.hir_free_items().map(|id| tcx.hir_item(id)) {
            match item.kind {
                // Utoipa preserves the annotated fn's identifier span on its
                // path type. Match the actual proc macro even when renamed.
                ItemKind::Struct(ident, ..) if item.span.from_expansion() => {
                    let frame = item.span.ctxt().outer_expn_data();
                    if frame
                        .macro_def_id
                        .is_some_and(|id| path(tcx, id) == "utoipa_gen::path")
                    {
                        attributes.insert(ident.span, frame.call_site);
                    }
                }
                ItemKind::Fn { ident, .. } if !ident.span.from_expansion() => {
                    functions.push((item.owner_id.def_id, ident.span))
                }
                _ => {}
            }
        }
        functions
            .into_iter()
            .filter_map(|(id, span)| {
                let attr = *attributes.get(&span)?;
                let source = tcx.sess.source_map().span_to_snippet(attr).ok()?;
                Some((id, Self::parse(attr, &source)))
            })
            .collect()
    }

    fn parse(attr: Span, source: &str) -> Self {
        let mut op = Self {
            attr,
            ..Default::default()
        };
        let tokens = tokens(source);
        let mut depth = 0;
        let mut option = "";
        let mut next = false;
        let mut prefix = Some("");
        let mut param_start = false;
        let mut generic_depth = 0usize;
        for (i, &word) in tokens.iter().enumerate() {
            if depth == 2 && option == "params" {
                if param_start && !matches!(word, ")" | ",") {
                    if word == "(" {
                        op.inline_params = true;
                    } else {
                        op.typed_params += 1;
                    }
                }
                match word {
                    "<" => generic_depth += 1,
                    ">" => generic_depth = generic_depth.saturating_sub(1),
                    _ => {}
                }
                param_start = word == "," && generic_depth == 0;
            }
            match word {
                "(" | "[" | "{" if depth > 0 || word == "(" => {
                    if depth == 1 && option == "params" {
                        param_start = true;
                    }
                    depth += 1;
                    next = depth == 1;
                }
                ")" | "]" | "}" if depth > 0 => depth -= 1,
                "," if depth == 1 => next = true,
                _ if (depth == 1 && next) || (depth == 2 && option == "method") => {
                    if depth == 1 {
                        option = word;
                        next = false;
                    }
                    match word {
                        "get" | "post" | "put" | "patch" | "delete" | "head" | "trace"
                        | "options" | "connect" => op.methods.push(word.to_uppercase()),
                        "path" | "context_path" => {
                            let value = tokens
                                .get(i + 2)
                                .and_then(|v| v.strip_prefix('"')?.strip_suffix('"'))
                                .filter(|v| !v.contains('\\'));
                            if word == "path" {
                                op.url = value.map(String::from);
                            } else {
                                prefix = value;
                            }
                        }
                        "request_body" | "responses" | "security" | "tag" | "tags" | "example"
                        | "examples" | "summary" | "description" => {
                            op.overrides.push(word.to_owned())
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        op.url = op
            .url
            .zip(prefix)
            .map(|(url, prefix)| format!("{prefix}{url}"));
        op
    }
}

fn docs(tcx: TyCtxt<'_>, id: LocalDefId) -> String {
    tcx.hir_attrs(tcx.local_def_id_to_hir_id(id))
        .iter()
        .filter_map(|a| a.doc_str_and_fragment_kind().map(|(s, ..)| s.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

impl<'tcx> LateLintPass<'tcx> for OpenApi<'tcx> {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        self.operations = Operation::collect(cx.tcx);
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if let Some(reg) = Registration::from_expr(cx, expr) {
            self.mounted.insert(reg.handler);
        }
        if let ExprKind::Call(f, _) = expr.kind
            && let ty::FnDef(id, args) = cx.typeck_results().expr_ty(f).kind()
            && cx
                .tcx
                .opt_item_name(id)
                .is_some_and(|s| s.as_str() == "into_params")
            && path(cx.tcx, id) == "utoipa::IntoParams::into_params"
            // With axum_extras the call can inherit the handler argument's span
            // instead of the params(...) entry. The generated owner identifies
            // the same attribute in either case, even through a renamed import.
            && let owner = cx.tcx.def_span(expr.hir_id.owner).ctxt().outer_expn_data()
            && owner.macro_def_id.is_some_and(|mac| path(cx.tcx, mac) == "utoipa_gen::path")
        {
            self.params
                .entry(owner.call_site)
                .or_default()
                .push(args.skip_binder().type_at(0));
        }
        if !expr.span.from_expansion() {
            if !cx.tcx.sess.opts.test {
                check_patch(cx, expr);
            }
            if let Some(pair) = extractor_parameters(cx, expr) {
                self.described.insert(pair);
            }
            if let ExprKind::Call(f, []) = expr.kind
                && let ty::FnDef(id, args) = cx.typeck_results().expr_ty(f).kind()
                && path(cx.tcx, id) == "utoipa::IntoResponses::responses"
                && let Some(imp) = cx.tcx.trait_impl_of_assoc(expr.hir_id.owner.to_def_id())
                && path(cx.tcx, cx.tcx.impl_trait_id(imp)) == "utoipa::IntoResponses"
                && let Some(def) = cx
                    .tcx
                    .impl_trait_ref(imp)
                    .instantiate_identity()
                    .skip_normalization()
                    .self_ty()
                    .ty_adt_def()
            {
                self.delegates
                    .entry(def.did())
                    .or_default()
                    .push(args.skip_binder().type_at(0));
            }
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        let mut walk = SchemaWalk::default();
        let mut ops = self.operations.iter().collect::<Vec<_>>();
        ops.sort_by_key(|(_, op)| op.attr.lo());
        for (&id, op) in ops {
            let registered = self.mounted.contains(&id);
            if !registered && !path(tcx, tcx.parent(id.to_def_id())).ends_with("::http::handler") {
                continue;
            }
            let hir = tcx.local_def_id_to_hir_id(id);
            if !op.overrides.is_empty() {
                tcx.emit_node_span_lint(OPENAPI_INFERRED_CONTRACT,hir,op.attr,DiagDecorator(|d|{
                    d.primary_message(format!("operation manually declares `{}`",op.overrides.join("`, `")));
                    d.help("keep method, path and typed parameters; use the signature for bodies and responses, extractors for security, Section for tags and Rust docs for prose");
                }));
            }
            let (inputs, output) = signature(tcx, id);
            self.check_parameters(tcx, hir, op, &inputs);
            if !registered {
                continue;
            }
            let doc = docs(tcx, id);
            let mut lines = doc.trim().lines();
            if !lines.any(|l| l.trim().is_empty()) || !lines.any(|l| !l.trim().is_empty()) {
                tcx.emit_node_span_lint(OPENAPI_OPERATION_DOCS,hir,tcx.def_span(id),DiagDecorator(|d|{
                    d.primary_message("registered operation needs both a summary and a description");
                    d.help("start with a short verb and object without a final period, then a blank doc line and the most important consequence for the caller");
                }));
            }
            for input in inputs {
                self.schema(tcx, id, input, Surface::Boundary, &mut walk);
                for &(extractor, params) in &self.described {
                    if extractor == input {
                        self.schema(tcx, id, params, Surface::Parameters, &mut walk);
                    }
                }
            }
            self.schema(tcx, id, output, Surface::Boundary, &mut walk);
            if let Some(def) = output.ty_adt_def() {
                for &delegate in self.delegates.get(&def.did()).into_iter().flatten() {
                    self.schema(tcx, id, delegate, Surface::Boundary, &mut walk);
                }
            }
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx rustc_hir::Item<'tcx>) {
        if let ItemKind::Impl(_) = item.kind
            && let Some(tr) = cx.tcx.impl_opt_trait_ref(item.owner_id)
            && let tr = tr.instantiate_identity().skip_normalization()
            && matches!(
                path(cx.tcx, tr.def_id).as_str(),
                "utoipa::ToSchema" | "utoipa::IntoParams"
            )
            && let Some(adt) = tr.self_ty().ty_adt_def()
        {
            self.schemas.insert(adt.did());
        }
    }
}

impl<'tcx> OpenApi<'tcx> {
    fn check_parameters(
        &self,
        tcx: TyCtxt<'tcx>,
        hir: rustc_hir::HirId,
        op: &Operation,
        inputs: &[Ty<'tcx>],
    ) {
        let declared = self
            .params
            .get(&op.attr)
            .map(Vec::as_slice)
            .unwrap_or_default();
        // An unavailable expansion is not a missing parameter. Only compare
        // owners when every typed entry corresponds to a resolved call.
        if declared.len() != op.typed_params {
            return;
        }

        let mut expected = Vec::new();
        let mut unknown_owner = false;
        for &input in inputs {
            match adt(tcx, input).as_str() {
                "axum::extract::path::Path" | "axum::extract::query::Query" => {
                    let ty::Adt(_, args) = input.kind() else {
                        return;
                    };
                    expected.push(args.type_at(0));
                }
                "axum::extract::state::State"
                | "axum::json::Json"
                | "sebs_utoipa_axum::response::Json" => {}
                _ => unknown_owner = true,
            }
        }

        let mut seen = HashSet::new();
        let mut issues = Vec::new();
        for &param in declared {
            if !seen.insert(param) {
                issues.push(format!("repeated `{param}`"));
            } else if inputs
                .iter()
                .any(|&input| self.described.contains(&(input, param)))
            {
                issues.push(format!(
                    "`{param}` already contributed by Extractor::describe"
                ));
            } else if !unknown_owner && !expected.contains(&param) {
                issues.push(format!("unrelated `{param}`"));
            }
        }
        for ty in &expected {
            if !seen.contains(ty) && ty.ty_adt_def().is_some_and(|def| def.did().is_local()) {
                issues.push(format!("missing `{ty}`"));
            }
        }
        if op.inline_params
            && expected.iter().any(|t| {
                t.ty_adt_def()
                    .is_some_and(|def| self.schemas.contains(&def.did()))
            })
            && seen.is_empty()
        {
            issues.push("handwritten parameters alongside typed extraction".to_owned());
        }
        if !issues.is_empty() {
            tcx.emit_node_span_lint(OPENAPI_PARAMETER_SOURCE, hir, op.attr, DiagDecorator(|d| {
                d.primary_message(format!("parameter ownership: {}", issues.join(", ")));
                d.help("list each Path<T> and Query<Q> type once in params(...); leave custom extractor parameters to Extractor::describe");
            }));
        }
    }

    fn schema(
        &self,
        tcx: TyCtxt<'tcx>,
        handler: LocalDefId,
        ty: Ty<'tcx>,
        surface: Surface,
        walk: &mut SchemaWalk<'tcx>,
    ) {
        let ty = ty.peel_refs();
        let ty::Adt(def, args) = ty.kind() else {
            if surface == Surface::Schema {
                match ty.kind() {
                    ty::Array(inner, _) | ty::Slice(inner) => {
                        self.schema(tcx, handler, inner, surface, walk);
                    }
                    ty::Tuple(items) => {
                        for inner in items.iter() {
                            self.schema(tcx, handler, inner, surface, walk);
                        }
                    }
                    _ => {}
                }
            }
            return;
        };
        let id = def.did();
        if !id.is_local() {
            // Follow only the payload, never policy, allocator or hasher arguments.
            let (index, next) = match path(tcx, id).as_str() {
                "sebs_utoipa_axum::response::Json" | "axum::json::Json" => (0, Surface::Schema),
                "axum::extract::path::Path" | "axum::extract::query::Query" => {
                    (0, Surface::Parameters)
                }
                "sebs_utoipa_axum::response::Created"
                | "sebs_utoipa_axum::response::Accepted"
                | "foli_axum_rate_limit::extractor::RateLimited"
                | "core::option::Option" => (0, surface),
                "alloc::vec::Vec" | "alloc::boxed::Box" | "alloc::sync::Arc"
                    if surface == Surface::Schema =>
                {
                    (0, surface)
                }
                "alloc::collections::btree::map::BTreeMap"
                | "std::collections::hash::map::HashMap"
                    if surface == Surface::Schema =>
                {
                    (1, surface)
                }
                _ => return,
            };
            if let Some(inner) = args.types().nth(index) {
                self.schema(tcx, handler, inner, next, walk);
            }
            return;
        }
        if surface == Surface::Boundary
            || !self.schemas.contains(&id)
            || tcx
                .hir_span(tcx.local_def_id_to_hir_id(id.expect_local()))
                .from_expansion()
            || walk.active.contains(&id)
            || !walk.visited.insert((ty, surface))
        {
            return;
        }
        walk.active.insert(id);
        for variant in def.variants() {
            if def.is_enum() && !walk.member(tcx, handler, variant.def_id, surface) {
                continue;
            }
            for field in &variant.fields {
                if walk.member(tcx, handler, field.did, surface) {
                    self.schema(
                        tcx,
                        handler,
                        field.ty(tcx, args).skip_normalization(),
                        Surface::Schema,
                        walk,
                    );
                }
            }
        }
        walk.active.remove(&id);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Surface {
    Boundary,
    Schema,
    Parameters,
}

enum Exposure {
    Hidden,
    Flattened,
    Scalar,
    Property,
}

impl Surface {
    fn exposure(self, tcx: TyCtxt<'_>, hir: rustc_hir::HirId) -> Exposure {
        const SCALARS: &[&str] = &[
            "String", "bool", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32",
            "u64", "u128", "usize", "f32", "f64",
        ];
        let mut exposure = Exposure::Property;
        for attr in tcx.hir_attrs(hir) {
            let Attribute::DeriveHelper(attr) = attr else {
                continue;
            };
            let [name] = attr.path.segments.as_ref() else {
                continue;
            };
            let AttrArgs::Delimited(args) = &attr.args else {
                continue;
            };
            let tokens: Vec<_> = args.tokens.iter().collect();
            for option in tokens
                .split(|tree| matches!(tree, TokenTree::Token(t, _) if t.kind == Token::Comma))
            {
                let Some(TokenTree::Token(key, _)) = option.first() else {
                    continue;
                };
                let Token::Ident(key, _) = key.kind else {
                    continue;
                };
                let value = match option {
                    [_, TokenTree::Token(eq, _), TokenTree::Token(value, _)]
                        if eq.kind == Token::Eq
                            && let Token::Ident(name, _) = value.kind =>
                    {
                        Some(name)
                    }
                    _ => None,
                };
                match (name.as_str(), key.as_str(), self) {
                    ("serde", "skip" | "skip_serializing" | "skip_deserializing", _) => {
                        return Exposure::Hidden;
                    }
                    ("serde", "flatten", _) => exposure = Exposure::Flattened,
                    ("schema", "ignore", Surface::Schema)
                    | ("param", "ignore", Surface::Parameters)
                        if option.len() == 1 || value.is_some_and(|v| v.as_str() == "true") =>
                    {
                        return Exposure::Hidden;
                    }
                    ("schema", "value_type", Surface::Schema)
                    | ("param", "value_type", Surface::Parameters)
                        if value.is_some_and(|v| SCALARS.contains(&v.as_str())) =>
                    {
                        exposure = Exposure::Scalar;
                    }
                    _ => {}
                }
            }
        }
        exposure
    }
}

#[derive(Default)]
struct SchemaWalk<'tcx> {
    // Different instantiations expose different children but share declarations.
    visited: HashSet<(Ty<'tcx>, Surface)>,
    active: HashSet<DefId>,
    reported: HashSet<DefId>,
}

impl SchemaWalk<'_> {
    // Hidden members cut off traversal. Flattened and positional fields expose
    // their children without introducing a property of their own.
    fn member(
        &mut self,
        tcx: TyCtxt<'_>,
        handler: LocalDefId,
        id: DefId,
        surface: Surface,
    ) -> bool {
        let local = id.expect_local();
        let hir = tcx.local_def_id_to_hir_id(local);
        let variant = matches!(tcx.hir_node(hir), Node::Variant(_));
        let descend = match surface.exposure(tcx, hir) {
            Exposure::Hidden => return false,
            Exposure::Flattened => return true,
            Exposure::Scalar => false,
            Exposure::Property => true,
        };
        if tcx.item_name(id).as_str().parse::<usize>().is_err()
            && !tcx.hir_span(hir).from_expansion()
            && docs(tcx, local).trim().is_empty()
            && self.reported.insert(id)
        {
            tcx.emit_node_span_lint(
                OPENAPI_FIELD_DOCS,
                hir,
                tcx.def_ident_span(id).unwrap_or_else(|| tcx.def_span(id)),
                DiagDecorator(|d| {
                    let kind = if variant { "variant" } else { "field" };
                    d.primary_message(format!(
                        "client-visible {kind} `{}` has no description",
                        tcx.def_path_str(id)
                    ));
                    d.note(format!("exposed by registered handler `{}`", tcx.def_path_str(handler)));
                    if variant {
                        d.help("add a `///` comment explaining when this variant applies and what the caller can do next");
                    } else {
                        d.help("add a `///` comment explaining what this value means to the caller, including relevant units, deadlines or omission rules");
                    }
                }),
            );
        }
        descend
    }
}

// Require an actual flow from IntoParams into Operation.parameters in
// the local Extractor implementation. Merely implementing IntoParams is
// insufficient: a custom extractor need not expose those parameters.
fn extractor_parameters<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<(Ty<'tcx>, Ty<'tcx>)> {
    let ExprKind::MethodCall(segment, receiver, [mut_arg], _) = expr.kind else {
        return None;
    };
    if segment.ident.as_str() != "extend" {
        return None;
    }
    let tcx = cx.tcx;
    let method = expr.hir_id.owner.to_def_id();
    let imp = tcx.trait_impl_of_assoc(method)?;
    let tr = tcx
        .impl_trait_ref(imp)
        .instantiate_identity()
        .skip_normalization();
    if !tr.def_id.is_local()
        || tcx.def_path(tr.def_id).to_string_no_crate_verbose() != "::open_api::Extractor"
        || tcx.item_name(method).as_str() != "describe"
    {
        return None;
    }
    let types = cx.typeck_results();
    let ExprKind::MethodCall(_, field, ..) = receiver.kind else {
        return None;
    };
    let ExprKind::Field(operation, name) = field.kind else {
        return None;
    };
    if name.as_str() != "parameters"
        || adt(tcx, types.expr_ty(operation)) != "utoipa::openapi::path::Operation"
    {
        return None;
    }
    let mut value = mut_arg;
    for _ in 0..8 {
        match value.kind {
            ExprKind::MethodCall(seg, base, ..)
                if matches!(seg.ident.as_str(), "map" | "into_iter") =>
            {
                value = base
            }
            ExprKind::Path(QPath::Resolved(_, p))
                if let Res::Local(id) = p.res
                    && let Node::LetStmt(binding) = tcx.parent_hir_node(id)
                    && let rustc_hir::PatKind::Binding(
                        rustc_hir::BindingMode::NONE,
                        _,
                        _,
                        None,
                    ) = binding.pat.kind =>
            {
                value = binding.init?
            }
            ExprKind::Call(f, _)
                if let ty::FnDef(id, args) = types.expr_ty(f).kind()
                    && path(tcx, id) == "utoipa::IntoParams::into_params" =>
            {
                return Some((tr.self_ty(), args.skip_binder().type_at(0)));
            }
            _ => return None,
        }
    }
    None
}

// A literal operation ID must guard the write to the same binding, not
// merely appear elsewhere in the function.
fn targeted_id(tcx: TyCtxt<'_>, write: &Expr<'_>, base: &Expr<'_>) -> bool {
    let ExprKind::Path(QPath::Resolved(_, binding)) = base.kind else {
        return false;
    };
    let Res::Local(id) = binding.res else {
        return false;
    };
    tcx.hir_parent_iter(write.hir_id).any(|(_,node)|{
        let Node::Expr(Expr{kind:ExprKind::If(condition,yes,_),..})=node else{return false};
        if !yes.span.contains(write.span){return false;}
        let ExprKind::Binary(op,lhs,rhs)=condition.kind else{return false};
        if op.node!=rustc_hir::BinOpKind::Eq{return false;}
        let ExprKind::Call(f,[key])=rhs.kind else{return false};
        let ExprKind::Path(QPath::Resolved(_,p))=f.kind else{return false};
        if !matches!(p.res,Res::Def(_,ctor) if path(tcx,tcx.parent(ctor))=="core::option::Option::Some") || literal(key).is_none(){return false;}
        let ExprKind::MethodCall(seg,field,[],_)=lhs.kind else{return false};
        let ExprKind::Field(receiver,name)=field.kind else{return false};
        seg.ident.as_str()=="as_deref" && name.as_str()=="operation_id"
            && matches!(receiver.kind,ExprKind::Path(QPath::Resolved(_,p)) if matches!(p.res,Res::Local(other) if other==id))
    })
}

// Follow only a concrete path lookup, not an arbitrary &mut Operation. This
// excludes the common registration adapter and the extractor/section hooks.
fn check_patch<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
    let mut node = match expr.kind {
        ExprKind::Assign(target, ..) => target,
        ExprKind::MethodCall(segment, receiver, ..)
            if matches!(
                segment.ident.as_str(),
                "insert" | "remove" | "push" | "clear" | "extend" | "replace"
            ) =>
        {
            receiver
        }
        _ => return,
    };
    let tcx = cx.tcx;
    let mut field = None;
    for _ in 0..24 {
        match node.kind {
            ExprKind::Field(base, name) => {
                if matches!(
                    name.as_str(),
                    "request_body" | "responses" | "security" | "tags" | "summary" | "description"
                ) && adt(tcx, cx.typeck_results().expr_ty(base))
                    == "utoipa::openapi::path::Operation"
                {
                    if targeted_id(tcx, expr, base) {
                        cx.emit_span_lint(OPENAPI_OPERATION_PATCH,expr.span,DiagDecorator(|d|{
                            d.primary_message(format!("patching `{name}` by operation ID"));
                            d.help("change the signature, response, extractor, Section or documentation at the operation's declaration");
                        }));
                        return;
                    }
                    field = Some(name);
                }
                node = base;
            }
            ExprKind::MethodCall(segment, base, [key], _)
                if field.is_some()
                    && segment.ident.as_str() == "get_mut"
                    && literal(key).is_some_and(|s| s.starts_with('/'))
                    && let ExprKind::Field(paths, _) = base.kind
                    && adt(tcx, cx.typeck_results().expr_ty(paths))
                        == "utoipa::openapi::path::Paths" =>
            {
                cx.emit_span_lint(OPENAPI_OPERATION_PATCH,expr.span,DiagDecorator(|d|{
                    d.primary_message(format!("patching `{}` on an individual generated operation",field.unwrap()));
                    d.help("correct the handler signature, response, extractor, Section or operation docs before registration");
                }));
                return;
            }
            ExprKind::MethodCall(_, base, ..)
            | ExprKind::AddrOf(_, _, base)
            | ExprKind::Unary(_, base) => node = base,
            ExprKind::Path(QPath::Resolved(_, p))
                if let Res::Local(id) = p.res
                    && let Node::Pat(_) = tcx.hir_node(id)
                    && let Node::LetStmt(binding) = tcx.parent_hir_node(id)
                    && let Some(init) = binding.init =>
            {
                node = init
            }
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Operation;
    use rustc_span::DUMMY_SP;

    #[test]
    fn counts_parameter_owners_not_nested_commas_or_handwritten_fields() {
        let op = Operation::parse(
            DUMMY_SP,
            r#"#[endpoint(get, params(
                model::Filter<A, B>, /* omit, this */ Target,
                ("lang" = String, Query, description = "locale, optional"),
            ))]"#,
        );
        assert_eq!(op.typed_params, 2);
        assert!(op.inline_params);
    }

    #[test]
    fn unrelated_options_are_not_parameter_evidence() {
        let op = Operation::parse(
            DUMMY_SP,
            r#"#[endpoint(get, path = "/params", description = "params(Target)")]"#,
        );
        assert_eq!(op.typed_params, 0);
        assert!(!op.inline_params);
    }
}
