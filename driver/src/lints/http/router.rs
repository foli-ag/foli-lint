use std::collections::{HashMap, HashSet};

use rustc_errors::DiagDecorator;
use rustc_hir::{
    Expr, ExprKind, HirId, ItemKind, Node, QPath,
    def::{DefKind, Res},
};
use rustc_lint::{
    LateContext, LateLintPass, LintContext, LintStore, declare_tool_lint, impl_lint_pass,
};
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::{Span, def_id::LocalDefId};

use super::super::open_api::{Operation, Registration, adt, inherent, literal, path, signature};

declare_tool_lint! { pub foli::ROUTER_REGISTRATION, Deny, "bypassing the owning feature's OpenAPI registration adapter" }
declare_tool_lint! { pub foli::ROUTER_COMPOSITION, Deny, "separating routes from their OpenAPI document before assembly" }
declare_tool_lint! { pub foli::ROUTER_COVERAGE, Deny, "unregistered or conflicting operations" }
declare_tool_lint! { pub foli::ROUTER_STATE_BINDING, Deny, "binding application state before assembly" }

const OPEN: &str = "utoipa_axum::router::OpenApiRouter";
const AXUM: &str = "axum::routing::Router";
const ROUTE_HELP: &str = "define macro_rules! route in src/open_api.rs (crate::open_api::route) and import it from there";

#[derive(Default)]
struct Routers {
    aggregates: HashSet<String>,
    operations: HashMap<LocalDefId, Operation>,
    registrations: HashMap<Span, Vec<LocalDefId>>,
    graph: HashMap<HirId, Flow>,
    joins: Vec<HirId>,
}

// Only follow proven composition edges. In particular there is no edge for
// conditional arms, mutable bindings, unknown prefixes or arbitrary helpers.
enum Flow {
    Routes(Span),
    Forward(HirId),
    Merge {
        left: HirId,
        right: HirId,
        prefix: String,
    },
}

impl_lint_pass!(Routers => [ROUTER_REGISTRATION, ROUTER_COMPOSITION, ROUTER_COVERAGE, ROUTER_STATE_BINDING]);

pub fn register(store: &mut LintStore) {
    store.register_lints(&Routers::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::new(Routers::default())));
}

fn owner(tcx: TyCtxt<'_>, expr: &Expr<'_>) -> Option<LocalDefId> {
    tcx.hir_parent_iter(expr.hir_id)
        .find_map(|(_, node)| match node {
            Node::Item(i) if matches!(i.kind, ItemKind::Fn { .. }) => Some(i.owner_id.def_id),
            Node::ImplItem(i) => Some(i.owner_id.def_id),
            _ => None,
        })
}

fn module(tcx: TyCtxt<'_>, id: LocalDefId) -> String {
    tcx.def_path(tcx.parent_module_from_def_id(id).to_def_id())
        .to_string_no_crate_verbose()
}

impl<'tcx> LateLintPass<'tcx> for Routers {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        self.operations = Operation::collect(cx.tcx);
        self.aggregates = std::env::var("FOLI_LINT_AGGREGATES")
            .unwrap_or_default()
            .split(',')
            .map(String::from)
            .collect();
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        let tcx = cx.tcx;
        if let Some(reg) = Registration::from_expr(cx, expr) {
            self.registrations
                .entry(reg.site)
                .or_default()
                .push(reg.handler);
            let Some(func) = owner(tcx, expr) else { return };
            let here = module(tcx, func);
            let handler = module(tcx, reg.handler);
            if here == "::open_api" || !self.operations.contains_key(&reg.handler) {
                return;
            }
            let right_owner = handler
                .strip_suffix("::http::handler")
                .is_some_and(|feature| here == format!("{feature}::http::router"));
            let returns_open = adt(tcx, signature(tcx, func).1) == OPEN;
            if !reg.shared || !right_owner || !returns_open {
                tcx.emit_node_span_lint(
                    ROUTER_REGISTRATION,
                    tcx.local_def_id_to_hir_id(func),
                    reg.site,
                    DiagDecorator(|d| {
                        d.primary_message(format!(
                            "`{}` bypasses its feature's OpenAPI router",
                            tcx.item_name(reg.handler.to_def_id())
                        ));
                        if !reg.shared {
                            d.help(ROUTE_HELP);
                        }
                        if !right_owner {
                            d.help(format!(
                                "register handlers from `crate{handler}` in their own feature's http/router.rs, not `crate{here}`"
                            ));
                        }
                        if !returns_open {
                            d.help("return `OpenApiRouter<S>` from the registering function");
                        }
                    }),
                );
            }
            return;
        }
        if !matches!(
            expr.kind,
            ExprKind::MethodCall(..)
                | ExprKind::Call(..)
                | ExprKind::Block(..)
                | ExprKind::Path(..)
        ) {
            return;
        }
        let types = cx.typeck_results();
        if expr.span.from_expansion() {
            if matches!(expr.kind, ExprKind::Block(..))
                && adt(tcx, types.expr_ty(expr)) == OPEN
                && expr
                    .span
                    .ctxt()
                    .outer_expn_data()
                    .macro_def_id
                    .is_some_and(|id| {
                        id.is_local()
                            && tcx.def_path(id).to_string_no_crate_verbose() == "::open_api::route"
                    })
            {
                self.graph
                    .insert(expr.hir_id, Flow::Routes(expr.span.source_callsite()));
            }
            return;
        }
        let (def, receiver, args) = match expr.kind {
            ExprKind::Block(block, _) => {
                if let Some(tail) = block.expr
                    && adt(tcx, types.expr_ty(expr)) == OPEN
                {
                    self.graph.insert(expr.hir_id, Flow::Forward(tail.hir_id));
                }
                return;
            }
            ExprKind::Path(QPath::Resolved(_, p)) => {
                if let Res::Local(id) = p.res
                    && let Node::Pat(pat) = tcx.hir_node(id)
                    && let rustc_hir::PatKind::Binding(mode, _, _, None) = pat.kind
                    && mode == rustc_hir::BindingMode::NONE
                    && let Node::LetStmt(binding) = tcx.parent_hir_node(id)
                    && let Some(init) = binding.init
                    && adt(tcx, types.expr_ty(expr)) == OPEN
                {
                    self.graph.insert(expr.hir_id, Flow::Forward(init.hir_id));
                }
                return;
            }
            ExprKind::Call(f, args) => {
                let ty::FnDef(id, _) = types.expr_ty(f).kind() else {
                    return;
                };
                if let Some(local) = id.as_local()
                    && tcx.def_kind(id) == DefKind::Fn
                    && adt(tcx, types.expr_ty(expr)) == OPEN
                {
                    if let Some(body) = tcx.hir_maybe_body_owned_by(local)
                        && let ExprKind::Block(block, _) = body.value.kind
                        && block.stmts.is_empty()
                        && let Some(tail) = block.expr
                    {
                        self.graph.insert(expr.hir_id, Flow::Forward(tail.hir_id));
                    }
                    return;
                }
                let Some((receiver, args)) = args.split_first() else {
                    return;
                };
                (id, receiver, args)
            }
            ExprKind::MethodCall(_, receiver, args, _) => {
                let Some(id) = types.type_dependent_def_id(expr.hir_id) else {
                    return;
                };
                (id, receiver, args)
            }
            _ => return,
        };
        let Some(name) = tcx.opt_item_name(def) else {
            return;
        };
        let name = name.as_str();
        if !matches!(
            name,
            "merge"
                | "nest"
                | "route"
                | "routes"
                | "with_state"
                | "layer"
                | "route_layer"
                | "split_for_parts"
                | "into_openapi"
                | "into"
                | "from"
        ) {
            return;
        }
        let receiver_ty = adt(tcx, types.expr_ty(receiver));
        if !matches!(
            receiver_ty.as_str(),
            OPEN | AXUM | "axum::routing::method_routing::MethodRouter"
        ) {
            return;
        }
        let conversion = matches!(name, "into" | "from")
            && receiver_ty == OPEN
            && adt(tcx, types.expr_ty(expr)) == AXUM
            && matches!(
                path(tcx, def).as_str(),
                "core::convert::Into::into" | "core::convert::From::from"
            );
        if !conversion && inherent(tcx, def).as_ref() != Some(&receiver_ty) {
            return;
        }
        if receiver_ty == OPEN {
            match (name, args) {
                ("merge", [other]) => self.join(expr, receiver, other, String::new()),
                ("nest", [prefix, other]) if let Some(prefix) = literal(prefix) => {
                    self.join(expr, receiver, other, prefix)
                }
                ("with_state" | "layer" | "route_layer", _) => {
                    self.graph
                        .insert(expr.hir_id, Flow::Forward(receiver.hir_id));
                }
                ("routes", [routes]) if routes.span.from_expansion() => {
                    self.graph
                        .insert(routes.hir_id, Flow::Routes(routes.span.source_callsite()));
                    self.join(expr, receiver, routes, String::new());
                }
                _ => {}
            }
        }
        let Some(func) = owner(tcx, expr) else { return };
        let here = module(tcx, func);
        if !here.ends_with("::router") || (here == "::router" && name != "route") {
            return;
        }
        if (conversion || matches!(name, "split_for_parts" | "into_openapi")) && !tcx.sess.opts.test
        {
            cx.emit_span_lint(ROUTER_COMPOSITION,expr.span,DiagDecorator(|d|{
                d.primary_message("router separates live routes from their OpenAPI document before assembly");
                d.help("return OpenApiRouter<S> intact and call split_for_parts() after merging branches in src/router.rs");
            }));
        }
        if name == "with_state"
            && let [state] = args
            && let ty::Adt(def, _) = types.expr_ty_adjusted(state).kind()
            && let key = path(tcx, def.did())
            && self.aggregates.contains(&key)
        {
            cx.emit_span_lint(ROUTER_STATE_BINDING,state.span,DiagDecorator(|d|{
                d.primary_message(format!("feature router binds shared `{key}`"));
                d.help(format!("return OpenApiRouter<{}> and call with_state after merging its branches in src/router.rs",tcx.item_name(def.did())));
            }));
        }
        if name == "route"
            && let [_, method] = args
            && let Some(handler) = raw_handler(cx, method)
            && (self.operations.contains_key(&handler)
                || (!self.operations.is_empty()
                    && module(tcx, handler).ends_with("::http::handler")))
        {
            cx.emit_span_lint(
                ROUTER_REGISTRATION,
                expr.span,
                DiagDecorator(|d| {
                    d.primary_message(
                        "raw Axum registration bypasses section and extractor metadata",
                    );
                    d.help(ROUTE_HELP);
                    d.help(format!(
                        "replace the raw route with `route!(Section, handler::{})` in the feature's http/router.rs",
                        tcx.item_name(handler.to_def_id())
                    ));
                }),
            );
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        let mounted = self
            .registrations
            .values()
            .flatten()
            .copied()
            .collect::<HashSet<_>>();
        let mut operations = self.operations.iter().collect::<Vec<_>>();
        operations.sort_by_key(|(_, op)| op.attr.lo());
        for (&id, _) in operations {
            if !mounted.contains(&id) && module(tcx, id).ends_with("::http::handler") {
                tcx.emit_node_span_lint(ROUTER_COVERAGE,tcx.local_def_id_to_hir_id(id),tcx.def_span(id),DiagDecorator(|d|{
                    d.primary_message("annotated operation is not registered");
                    d.help(format!("merge `route!(Section, handler::{})` into its feature's http/router.rs",tcx.item_name(id.to_def_id())));
                }));
            }
        }
        for &join in &self.joins {
            let Some(Flow::Merge {
                left,
                right,
                prefix,
            }) = self.graph.get(&join)
            else {
                continue;
            };
            let mut first = HashMap::new();
            let mut budget = 4096;
            self.walk(*left, "", &mut budget, &mut |key, site| {
                first.insert(key, site);
            });
            self.walk(*right,prefix,&mut budget,&mut |key,site|{
                if let Some(&previous)=first.get(&key){
                    tcx.emit_node_span_lint(ROUTER_COVERAGE,join,site,DiagDecorator(|d|{
                        d.primary_message(format!("conflicting registrations for `{key}`"));
                        d.span_label(previous,"also registered here");
                        d.help("remove the duplicate or change the method or effective path; renaming a capture does not distinguish routes");
                    }));
                }
            });
        }
    }
}

fn raw_handler<'tcx>(cx: &LateContext<'tcx>, method: &'tcx Expr<'tcx>) -> Option<LocalDefId> {
    let ExprKind::Call(f, args) = method.kind else {
        return None;
    };
    let types = cx.typeck_results();
    let ty::FnDef(def, _) = types.expr_ty(f).kind() else {
        return None;
    };
    if !path(cx.tcx, def).starts_with("axum::routing::method_routing::") {
        return None;
    }
    let ty::FnDef(id, _) = types.expr_ty(args.last()?).kind() else {
        return None;
    };
    id.as_local()
}

impl Routers {
    fn join(&mut self, expr: &Expr<'_>, left: &Expr<'_>, right: &Expr<'_>, prefix: String) {
        self.graph.insert(
            expr.hir_id,
            Flow::Merge {
                left: left.hir_id,
                right: right.hir_id,
                prefix,
            },
        );
        self.joins.push(expr.hir_id);
    }

    fn walk(
        &self,
        root: HirId,
        prefix: &str,
        budget: &mut usize,
        emit: &mut dyn FnMut(String, Span),
    ) {
        let mut stack = vec![(root, prefix.to_owned())];
        while let Some((id, prefix)) = stack.pop() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            match self.graph.get(&id) {
                Some(Flow::Routes(site)) => {
                    for handler in self.registrations.get(site).into_iter().flatten() {
                        if let Some(op) = self.operations.get(handler)
                            && let Some(url) = &op.url
                        {
                            let full = nested(&prefix, url);
                            let route = full
                                .split('/')
                                .map(|s| {
                                    if s.starts_with("{*") && s.ends_with('}') {
                                        "{*}"
                                    } else if s.starts_with('{')
                                        && !s.starts_with("{{")
                                        && s.ends_with('}')
                                    {
                                        "{}"
                                    } else {
                                        s
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("/");
                            for method in &op.methods {
                                emit(format!("{method} {route}"), *site);
                            }
                        }
                    }
                }
                Some(Flow::Forward(next)) => stack.push((*next, prefix)),
                Some(Flow::Merge {
                    left,
                    right,
                    prefix: child,
                }) => {
                    stack.push((*right, nested(&prefix, child)));
                    stack.push((*left, prefix));
                }
                None => {}
            }
        }
    }
}

fn nested(prefix: &str, path: &str) -> String {
    if prefix.is_empty() {
        path.to_owned()
    } else if prefix.ends_with('/') {
        format!("{prefix}{}", path.trim_start_matches('/'))
    } else if path == "/" {
        prefix.to_owned()
    } else {
        format!("{prefix}{path}")
    }
}
