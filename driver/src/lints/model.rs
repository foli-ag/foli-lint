//! Model boundaries and evidence for shared SQL/HTTP projections.
use std::collections::{HashMap, HashSet};

use rustc_ast::{LitKind, MetaItemKind};
use rustc_attr_ir::{AttrArgs, Attribute};
use rustc_errors::DiagDecorator;
use rustc_hir as hir;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::{Expr, ExprKind, ItemKind};
use rustc_lint::{
    LateContext, LateLintPass, LintContext, LintStore, declare_tool_lint, impl_lint_pass,
};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{Span, Symbol, def_id::DefId};

declare_tool_lint! { pub foli::MODEL_SERDE_IMPLEMENTATION, Deny, "misplaced handwritten model serialization" }
declare_tool_lint! { pub foli::MODEL_SQLX_IMPLEMENTATION, Deny, "misplaced handwritten model database mapping" }
declare_tool_lint! { pub foli::MODEL_UTOIPA_IMPLEMENTATION, Deny, "misplaced handwritten model schema" }
declare_tool_lint! { pub foli::SPLIT_QUERY_RESPONSE_MODEL, Deny, "copying a database projection to a duplicate response" }
declare_tool_lint! { pub foli::MODEL_EXPLICIT_PROJECTION, Deny, "output wildcards in public projections" }
declare_tool_lint! { pub foli::MODEL_HIDDEN_FIELDS, Deny, "non-public fields selected by a shared projection" }
declare_tool_lint! { pub foli::MODEL_DATABASE_ACCESS, Deny, "database access in a domain model" }
declare_tool_lint! { pub foli::MODEL_ORCHESTRATION, Deny, "workflow or HTTP dependencies in a domain model" }
declare_tool_lint! { pub foli::MODEL_CLOCK, Deny, "sampling wall time inside domain rules" }
declare_tool_lint! { pub foli::MODEL_ASYNC, Warn, "asynchronous domain rules" }
declare_tool_lint! { pub foli::MODEL_FREE_FUNCTION, Warn, "free functions exposed outside the model" }

// Keep quoted regions opaque and retain byte offsets into SQLx's actual string literal.
#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    offset: usize,
}
fn output_wildcard(sql: &str) -> Option<usize> {
    let mut tokens = Vec::new();
    let b = sql.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let c = b[i];
        i += 1;
        match c {
            c if c.is_ascii_whitespace() => continue,
            b'-' if b.get(i) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i) == Some(&b'*') => {
                i += 1;
                let mut depth = 1;
                while depth > 0 {
                    match b.get(i..i + 2)? {
                        b"/*" => {
                            depth += 1;
                            i += 2;
                        }
                        b"*/" => {
                            depth -= 1;
                            i += 2;
                        }
                        _ => i += 1,
                    }
                }
                continue;
            }
            b'\'' | b'"' | b'`' => {
                let escape = c == b'\'' && start > 0 && b[start - 1].eq_ignore_ascii_case(&b'e');
                loop {
                    let ch = *b.get(i)?;
                    i += 1;
                    if ch == c {
                        if b.get(i) != Some(&c) {
                            break;
                        }
                        i += 1;
                    } else if escape && ch == b'\\' {
                        i += 1;
                    }
                }
            }
            b'$' => {
                while b
                    .get(i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    i += 1;
                }
                if b.get(i) == Some(&b'$') {
                    i += 1;
                    let delim = &sql[start..i];
                    i += sql[i..].find(delim)? + delim.len();
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || !c.is_ascii() => {
                while b.get(i).is_some_and(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$') || !c.is_ascii()
                }) {
                    i += 1;
                }
            }
            _ => {}
        }
        tokens.push(Token {
            text: &sql[start..i],
            offset: start,
        });
    }
    result_list(&tokens, 0)
}

// Only descend into parentheses that *are* set-operation branches, never CTEs,
// scalar subqueries, function arguments, or expressions in the FROM clause.
fn result_list(tokens: &[Token<'_>], depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    let mut list = false;
    let mut expect_branch = true;
    let mut mutation = false;
    let mut first = true;
    let mut previous: &str = "";
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        i += 1;
        let word = t.text;
        if word == "(" {
            let start = i;
            let mut level = 1;
            while level > 0 {
                match tokens.get(i)?.text {
                    "(" => level += 1,
                    ")" => level -= 1,
                    _ => {}
                }
                i += 1;
            }
            if expect_branch && let Some(offset) = result_list(&tokens[start..i - 1], depth + 1) {
                return Some(offset);
            }
            // DISTINCT ON (...) precedes the first result expression.
            first = list && previous.eq_ignore_ascii_case("ON");
        } else if ["UNION", "INTERSECT", "EXCEPT"]
            .iter()
            .any(|k| word.eq_ignore_ascii_case(k))
        {
            list = false;
            expect_branch = !mutation;
        } else if word.eq_ignore_ascii_case("WITH") {
            expect_branch = false;
        } else if ["INSERT", "UPDATE", "DELETE", "MERGE"]
            .iter()
            .any(|k| word.eq_ignore_ascii_case(k))
        {
            mutation = true;
            expect_branch = false;
            list = false;
        } else if word.eq_ignore_ascii_case("RETURNING")
            || !mutation && word.eq_ignore_ascii_case("SELECT")
        {
            list = true;
            first = true;
            expect_branch = false;
        } else if [
            "FROM", "WHERE", "GROUP", "ORDER", "LIMIT", "HAVING", "INTO", "OFFSET", "FOR",
            "WINDOW", "FETCH", ";",
        ]
        .iter()
        .any(|k| word.eq_ignore_ascii_case(k))
        {
            list = false;
        } else if list {
            if word == "*" && (first || previous == ".") {
                return Some(t.offset);
            }
            if !word.eq_ignore_ascii_case("ALL") && !word.eq_ignore_ascii_case("DISTINCT") {
                first = word == ",";
            }
        }
        previous = word;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::output_wildcard;

    #[test]
    fn only_output_columns() {
        for sql in [
            "WITH t AS (SELECT * FROM a) SELECT id, a * b, count(*) FROM t",
            "WITH t AS (UPDATE a SET x=4 RETURNING *) SELECT x FROM t",
            "SELECT count(*), coalesce((SELECT * FROM b), 1) FROM a",
            "SELECT 'SELECT *', \"*\", $text$ RETURNING * $text$ FROM a -- SELECT *",
            "SELECT /* outer /* SELECT * */ still a comment */ a * 2 FROM b",
            "INSERT INTO a SELECT * FROM b RETURNING id",
            "SELECT x FROM a UNION ALL (SELECT id FROM (SELECT * FROM c) t)",
            "SELECT 2 * 4 AS 値, (2+1) * 5",
        ] {
            assert_eq!(output_wildcard(sql), None, "{sql}");
        }
    }

    #[test]
    fn points_to_the_output_star() {
        for sql in [
            "SELECT * FROM a",
            "WITH t AS (SELECT * FROM a) SELECT DISTINCT ON (id) * FROM t",
            "UPDATE a SET x=2 RETURNING a.*",
            "SELECT count(*) FROM a UNION ALL (SELECT \"t\" . * FROM t)",
            "(SELECT a.* FROM a) UNION SELECT b FROM b",
            "SELECT count(*), /* comment */ t.* FROM t",
        ] {
            assert_eq!(output_wildcard(sql), sql.rfind('*'), "{sql}");
        }
    }
}

struct Query {
    row: DefId,
    span: Span,
    hir_id: hir::HirId,
    sql: Option<Symbol>,
}
struct CopyMapping {
    source: DefId,
    destination: DefId,
    span: Span,
    hir_id: hir::HirId,
}
#[derive(Default)]
struct Models {
    queries: Vec<Query>,
    sql: HashMap<Span, Symbol>,
    resources: HashSet<DefId>,
    copies: Vec<CopyMapping>,
    reported: HashSet<Span>,
    callbacks: Vec<(Span, &'static str)>,
}
impl_lint_pass!(Models => [MODEL_SERDE_IMPLEMENTATION,MODEL_SQLX_IMPLEMENTATION,MODEL_UTOIPA_IMPLEMENTATION,SPLIT_QUERY_RESPONSE_MODEL,MODEL_EXPLICIT_PROJECTION,MODEL_HIDDEN_FIELDS,MODEL_DATABASE_ACCESS,MODEL_ORCHESTRATION,MODEL_CLOCK,MODEL_ASYNC,MODEL_FREE_FUNCTION]);

pub fn register(store: &mut LintStore) {
    store.register_lints(&Models::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<Models>::default()));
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
fn excluded(m: &str) -> bool {
    m.split("::")
        .any(|s| matches!(s, "test" | "tests" | "fixtures" | "cli"))
}
fn model(m: &str) -> Option<&str> {
    if excluded(m) {
        return None;
    }
    let (parent, rest) = m.rsplit_once("::model")?;
    (!parent.is_empty()
        && !parent.ends_with("::http")
        && (rest.is_empty() || rest.starts_with("::")))
    .then_some(parent)
}
fn adt(ty: Ty<'_>) -> Option<DefId> {
    ty.peel_refs().ty_adt_def().map(|d| d.did())
}
fn resolve(tcx: TyCtxt<'_>, id: DefId) -> DefId {
    if tcx.def_kind(id) == DefKind::TyAlias {
        adt(tcx.type_of(id).instantiate_identity().skip_normalization()).unwrap_or(id)
    } else {
        id
    }
}
fn handle(tcx: TyCtxt<'_>, id: DefId) -> bool {
    !id.is_local()
        && matches!(
            path(tcx, id).as_str(),
            "sqlx_postgres::connection::PgConnection"
                | "sqlx_mysql::connection::MySqlConnection"
                | "sqlx_sqlite::connection::SqliteConnection"
                | "sqlx_core::any::connection::AnyConnection"
                | "sqlx_core::transaction::Transaction"
                | "sqlx_core::pool::Pool"
                | "sqlx_core::pool::connection::PoolConnection"
                | "sqlx_core::connection::Connection"
                | "sqlx_core::executor::Executor"
                | "sqlx_core::acquire::Acquire"
        )
}
fn store(tcx: TyCtxt<'_>, id: DefId) -> bool {
    if !id.is_local()
        || tcx.def_kind(id) != DefKind::Struct
        || !module(tcx, id).ends_with("::store")
    {
        return false;
    }
    tcx.adt_def(id).all_fields().any(|f| {
        let ty = tcx
            .type_of(f.did)
            .instantiate_identity()
            .skip_normalization();
        adt(ty).is_some_and(|id| handle(tcx, id))
    })
}
fn orchestration(tcx: TyCtxt<'_>, id: DefId) -> bool {
    if !id.is_local() {
        let p = path(tcx, id);
        return p.starts_with("axum::extract::")
            || p.starts_with("axum_core::extract::")
            || p.starts_with("axum_core::response::")
            || p.starts_with("axum::response::")
            || p.starts_with("sebs_utoipa_axum::response::")
            || matches!(
                p.as_str(),
                "axum::json::Json"
                    | "axum::form::Form"
                    | "sebs_problem::Problem"
                    | "http::response::Response"
                    | "http::request::Request"
                    | "http::status::StatusCode"
            );
    }
    let m = module(tcx, id);
    if m.ends_with("::workflow") && tcx.def_kind(id) == DefKind::Struct {
        return true;
    }
    m.ends_with("::http::handler")
        && tcx.def_kind(id) == DefKind::Fn
        && tcx.asyncness(id).is_async()
        || [
            "::http::model",
            "::http::response",
            "::http::extractor",
            "::http::error",
        ]
        .iter()
        .any(|r| m.ends_with(r))
            && matches!(
                tcx.def_kind(id),
                DefKind::Struct | DefKind::Enum | DefKind::Trait
            )
}
fn clock(tcx: TyCtxt<'_>, id: DefId) -> bool {
    if id.is_local() || tcx.opt_item_name(id).is_none_or(|n| n.as_str() != "now") {
        return false;
    }
    tcx.inherent_impl_of_assoc(id)
        .and_then(|imp| adt(tcx.type_of(imp).instantiate_identity().skip_normalization()))
        .is_some_and(|d| {
            matches!(
                path(tcx, d).as_str(),
                "std::time::SystemTime"
                    | "jiff::timestamp::Timestamp"
                    | "jiff::zoned::Zoned"
                    | "jiff::zoned::ZonedDateTime"
                    | "chrono::offset::utc::Utc"
                    | "chrono::offset::local::Local"
            )
        })
}
fn db(cx: &LateContext<'_>, span: Span) {
    cx.emit_span_lint(
        MODEL_DATABASE_ACCESS,
        span,
        DiagDecorator(|diag| {
            diag.primary_message("domain model depends on database access");
            diag.help(
                "perform this operation in `store.rs` and pass the resulting values to the model",
            );
        }),
    );
}
fn orchestration_diag(cx: &LateContext<'_>, span: Span) {
    cx.emit_span_lint(MODEL_ORCHESTRATION,span,DiagDecorator(|diag| {
        diag.primary_message("domain model depends on a workflow or HTTP adapter");
        diag.help("move coordination to `workflow.rs` and HTTP mapping to `http/`; pass domain values here");
    }));
}
fn asynchronous(cx: &LateContext<'_>, span: Span) {
    cx.emit_span_lint(MODEL_ASYNC,span,DiagDecorator(|diag| {
        diag.primary_message("asynchronous code in a domain model");
        diag.help("consider loading data in the store or coordinating operations in the workflow before invoking synchronous domain logic");
    }));
}
fn integration(cx: &LateContext<'_>, owner: &str, here: &str, role: &str, id: DefId) {
    if here == format!("{owner}::model::{role}") {
        return;
    }
    let lint = match role {
        "serde" => MODEL_SERDE_IMPLEMENTATION,
        "sqlx" => MODEL_SQLX_IMPLEMENTATION,
        _ => MODEL_UTOIPA_IMPLEMENTATION,
    };
    let Some(local) = id.as_local() else { return };
    cx.tcx.emit_node_span_lint(lint,cx.tcx.local_def_id_to_hir_id(local),cx.tcx.def_span(id),DiagDecorator(|diag| {
        diag.primary_message(format!("handwritten {role} integration is outside its model adapter"));
        diag.help(format!("move this code to `src/{}/model/{role}.rs`; leave the type and derives in `model/mod.rs`",owner.trim_start_matches("::").replace("::","/")));
    }));
}
fn hidden(tcx: TyCtxt<'_>, field: DefId) -> bool {
    let Some(id) = field.as_local() else {
        return false;
    };
    tcx.hir_attrs(tcx.local_def_id_to_hir_id(id))
        .iter()
        .any(|a| {
            let Attribute::DeriveHelper(attr) = a else {
                return false;
            };
            let AttrArgs::Delimited(args) = &attr.args else {
                return false;
            };
            attr.path.segments.as_ref() == [Symbol::intern("serde")]
                && MetaItemKind::list_from_tokens(args.tokens.clone()).is_some_and(|items| {
                    items.iter().any(|i| {
                        i.is_word()
                            && (i.has_name(Symbol::intern("skip"))
                                || i.has_name(Symbol::intern("skip_serializing")))
                    })
                })
        })
}
fn callee(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<DefId> {
    match expr.kind {
        ExprKind::Call(f, _) => match cx.typeck_results().expr_ty(f).kind() {
            ty::FnDef(id, _) => Some(id),
            _ => None,
        },
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        _ => None,
    }
}
fn sql_literal(arg: &Expr<'_>) -> Option<Symbol> {
    match arg.peel_blocks().kind {
        ExprKind::Lit(lit) => match lit.node {
            LitKind::Str(value, _) => Some(value),
            _ => None,
        },
        ExprKind::AddrOf(_, _, e) => sql_literal(e),
        _ => None,
    }
}

impl Models {
    fn callback_attributes(&mut self, tcx: TyCtxt<'_>, id: hir::HirId) {
        for attr in tcx.hir_attrs(id) {
            let Attribute::DeriveHelper(attr) = attr else {
                continue;
            };
            let AttrArgs::Delimited(args) = &attr.args else {
                continue;
            };
            let Some(items) = MetaItemKind::list_from_tokens(args.tokens.clone()) else {
                continue;
            };
            for item in items {
                let Some(meta) = item.meta_item() else {
                    continue;
                };
                let Some(name) = meta.ident() else { continue };
                let role = match (attr.path.segments.as_ref(), name.name.as_str()) {
                    (
                        [key],
                        "serialize_with" | "deserialize_with" | "with" | "skip_serializing_if",
                    ) if key.as_str() == "serde" => "serde",
                    ([key], "schema_with") if key.as_str() == "schema" => "utoipa",
                    _ => continue,
                };
                self.callbacks.push((meta.span, role));
            }
        }
    }

    // Follow the *success* type into Json and through public fields of response envelopes.
    fn response<'tcx>(
        &mut self,
        tcx: TyCtxt<'tcx>,
        ty: Ty<'tcx>,
        in_json: bool,
        stack: &mut Vec<DefId>,
    ) {
        let ty = ty.peel_refs();
        match ty.kind() {
            ty::Tuple(tys) => {
                for t in tys.iter() {
                    self.response(tcx, t, in_json, stack)
                }
            }
            ty::Array(t, _) | ty::Slice(t) => self.response(tcx, t, in_json, stack),
            ty::Adt(d, args) => {
                let id = d.did();
                if id.is_local() {
                    if stack.contains(&id) || stack.len() > 24 {
                        return;
                    }
                    if in_json {
                        self.resources.insert(id);
                    } else if !module(tcx, id).ends_with("::http::response") {
                        return;
                    }
                    stack.push(id);
                    for f in d.all_fields().filter(|f| !hidden(tcx, f.did)) {
                        self.response(tcx, f.ty(tcx, args).skip_normalization(), in_json, stack);
                    }
                    stack.pop();
                } else {
                    let p = path(tcx, id);
                    let json = matches!(
                        p.as_str(),
                        "axum::json::Json" | "sebs_utoipa_axum::response::Json"
                    );
                    if (json
                        || matches!(
                            p.as_str(),
                            "core::result::Result"
                                | "core::option::Option"
                                | "alloc::vec::Vec"
                                | "alloc::boxed::Box"
                                | "alloc::sync::Arc"
                        ))
                        && let Some(t) = args.types().next()
                    {
                        self.response(tcx, t, in_json || json, stack);
                    }
                }
            }
            _ => {}
        }
    }

    fn copy_mapping(
        &mut self,
        cx: &LateContext<'_>,
        expr: &Expr<'_>,
        fields: &[hir::ExprField<'_>],
    ) {
        let tcx = cx.tcx;
        let types = cx.typeck_results();
        let Some(dest) = adt(types.expr_ty(expr)) else {
            return;
        };
        if !dest.is_local()
            || tcx.def_kind(dest) != DefKind::Struct
            || fields.is_empty()
            || fields.len() != tcx.adt_def(dest).all_fields().count()
        {
            return;
        }
        let mut source = None;
        let mut names = HashSet::new();
        for field in fields {
            let mut value = field.expr;
            if let Some(id) = callee(cx, value)
                && let Some(tr) = tcx.trait_of_assoc(id)
                && matches!(
                    path(tcx, tr).as_str(),
                    "core::convert::From" | "core::convert::Into"
                )
            {
                let inner = match value.kind {
                    ExprKind::Call(_, [arg]) | ExprKind::MethodCall(_, arg, [], _) => arg,
                    _ => return,
                };
                let (Some(a), Some(b)) = (adt(types.expr_ty(inner)), adt(types.expr_ty(value)))
                else {
                    return;
                };
                if !matches!(
                    (path(tcx, a).as_str(), path(tcx, b).as_str()),
                    (
                        "jiff_sqlx::wrappers::Timestamp",
                        "jiff::timestamp::Timestamp"
                    ) | (
                        "jiff::timestamp::Timestamp",
                        "jiff_sqlx::wrappers::Timestamp"
                    )
                ) {
                    return;
                }
                value = inner;
            }
            let ExprKind::Field(base, name) = value.kind else {
                return;
            };
            let ExprKind::Path(ref q) = base.kind else {
                return;
            };
            let Res::Local(binding) = cx.qpath_res(q, base.hir_id) else {
                return;
            };
            let Some(row) = adt(types.expr_ty(base)) else {
                return;
            };
            if !row.is_local()
                || row == dest
                || tcx.def_kind(row) != DefKind::Struct
                || !names.insert(name.name)
                || source.is_some_and(|s| s != (binding, row))
            {
                return;
            }
            source = Some((binding, row));
        }
        if let Some((_, row)) = source
            && names.len() == tcx.adt_def(row).all_fields().count()
            && tcx
                .adt_def(row)
                .all_fields()
                .all(|f| names.contains(&f.name))
        {
            self.copies.push(CopyMapping {
                source: row,
                destination: dest,
                span: expr.span,
                hir_id: expr.hir_id,
            });
        }
    }

    fn query(&mut self, cx: &LateContext<'_>, expr: &Expr<'_>, id: DefId) {
        let tcx = cx.tcx;
        if id.is_local() || tcx.crate_name(id.krate).as_str() != "sqlx_core" {
            return;
        }
        let ExprKind::Call(_, [first, ..]) = expr.kind else {
            return;
        };
        let span = expr.span.source_callsite();
        let sql = sql_literal(first);
        match path(tcx, id).as_str() {
            "sqlx_core::query_as::query_as" | "sqlx_core::query_as::query_as_with" => {
                if let ty::Adt(_, args) = cx.typeck_results().expr_ty(expr).kind()
                    && let Some(row) = args.types().nth(1).and_then(adt)
                    && row.is_local()
                {
                    self.queries.push(Query {
                        row,
                        span,
                        hir_id: expr.hir_id,
                        sql,
                    });
                }
            }
            "sqlx_core::query::query_with_result" if expr.span.from_expansion() => {
                if let Some(sql) = sql {
                    self.sql.insert(span, sql);
                }
            }
            _ => {}
        }
    }

    fn check_call(&mut self, cx: &LateContext<'_>, expr: &Expr<'_>, id: DefId) {
        let tcx = cx.tcx;
        let span = expr.span.source_callsite();
        if self.reported.contains(&span) {
            return;
        }
        if clock(tcx, id) {
            cx.emit_span_lint(MODEL_CLOCK,span,DiagDecorator(|diag| {
                diag.primary_message("model samples the wall clock");
                diag.help("sample time at the call site (after acquiring any required lock) and pass the instant to the model");
            }));
            return;
        }
        let p = path(tcx, id);
        let recv = if let ExprKind::MethodCall(_, e, ..) = expr.kind {
            adt(cx.typeck_results().expr_ty(e))
        } else {
            None
        };
        let result = adt(cx.typeck_results().expr_ty(expr));
        let imp = tcx
            .impl_of_assoc(id)
            .and_then(|imp| adt(tcx.type_of(imp).instantiate_identity().skip_normalization()));
        if p.starts_with("sqlx_core::query::")
            || p.starts_with("sqlx_core::query_as::")
            || p.starts_with("sqlx_core::query_scalar::")
            || p.starts_with("sqlx_core::raw_sql::")
            || [recv, result, imp, tcx.trait_of_assoc(id)]
                .into_iter()
                .flatten()
                .any(|d| handle(tcx, d) || store(tcx, d))
        {
            db(cx, span);
            self.reported.insert(span);
        } else if orchestration(tcx, id)
            || [recv, imp]
                .into_iter()
                .flatten()
                .any(|d| orchestration(tcx, d))
        {
            orchestration_diag(cx, span);
            self.reported.insert(span);
        }
    }
}

impl<'tcx> LateLintPass<'tcx> for Models {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::Item<'tcx>) {
        if cx.tcx.sess.opts.test || item.span.from_expansion() {
            return;
        }
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        let here = module(tcx, id);
        if excluded(&here) {
            return;
        }
        if model(&here).is_some() && matches!(item.kind, ItemKind::Struct(..) | ItemKind::Enum(..))
        {
            self.callback_attributes(tcx, item.hir_id());
            for field in tcx.adt_def(id).all_fields() {
                if let Some(local) = field.did.as_local() {
                    self.callback_attributes(tcx, tcx.local_def_id_to_hir_id(local));
                }
            }
        }
        if let ItemKind::Impl(imp) = item.kind
            && imp.of_trait.is_some()
        {
            let tr = tcx
                .impl_trait_ref(id)
                .instantiate_identity()
                .skip_normalization();
            if let Some(d) = adt(tr.self_ty())
                && let Some(owner) = model(&module(tcx, d))
                && !tr.def_id.is_local()
            {
                let role = match path(tcx, tr.def_id).as_str() {
                    "serde_core::ser::Serialize"
                    | "serde_core::de::Deserialize"
                    | "serde::ser::Serialize"
                    | "serde::de::Deserialize" => "serde",
                    "sqlx_core::types::Type"
                    | "sqlx_core::encode::Encode"
                    | "sqlx_core::decode::Decode"
                    | "sqlx_core::from_row::FromRow" => "sqlx",
                    "utoipa::ToSchema" | "utoipa::PartialSchema" => "utoipa",
                    _ => return,
                };
                integration(cx, owner, &here, role, id);
            }
        }
        let ItemKind::Fn { sig, ident, .. } = item.kind else {
            return;
        };
        if here.ends_with("::http::handler") && sig.header.is_async() {
            let output = tcx
                .fn_sig(id)
                .instantiate_identity()
                .skip_normalization()
                .skip_binder()
                .output();
            self.response(
                tcx,
                tcx.get_impl_future_output_ty(output).unwrap_or(output),
                false,
                &mut Vec::new(),
            );
        }
        if let Some(owner) = model(&here) {
            if sig.header.is_async() {
                asynchronous(cx, sig.span);
            }
            let internal = matches!(tcx.visibility(id),ty::Visibility::Restricted(scope) if {
                let scope=tcx.def_path(scope.into()).to_string_no_crate_verbose();
                model(&scope)==Some(owner)
            });
            if !internal {
                cx.emit_span_lint(MODEL_FREE_FUNCTION,ident.span,DiagDecorator(|diag| {
                    diag.primary_message("free function is visible outside the model");
                    diag.help("prefer a method or associated function on the domain type, or restrict this helper to the model");
                }));
            }
        }
    }

    fn check_trait_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::TraitItem<'tcx>) {
        if !cx.tcx.sess.opts.test
            && !item.span.from_expansion()
            && let hir::TraitItemKind::Fn(sig, _) = item.kind
            && sig.header.is_async()
            && model(&module(cx.tcx, item.owner_id.to_def_id())).is_some()
        {
            asynchronous(cx, sig.span);
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::ImplItem<'tcx>) {
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        if !tcx.sess.opts.test
            && !item.span.from_expansion()
            && let hir::ImplItemKind::Fn(sig, _) = item.kind
            && sig.header.is_async()
            && model(&module(tcx, id)).is_some()
            && tcx.trait_item_of(id).is_none_or(|i| i.is_local())
        {
            asynchronous(cx, sig.span);
        }
    }

    fn check_path(&mut self, cx: &LateContext<'tcx>, p: &hir::Path<'tcx>, hir_id: hir::HirId) {
        let tcx = cx.tcx;
        if tcx.sess.opts.test
            || p.span.from_expansion()
            || tcx.def_kind(hir_id.owner) == DefKind::Use
            || model(&module(tcx, hir_id.owner.to_def_id())).is_none()
        {
            return;
        }
        let Some(id) = p.res.opt_def_id() else { return };
        let id = resolve(tcx, id);
        if handle(tcx, id) || store(tcx, id) {
            db(cx, p.span);
        } else if orchestration(tcx, id) {
            orchestration_diag(cx, p.span);
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        let tcx = cx.tcx;
        if tcx.sess.opts.test
            || !matches!(
                expr.kind,
                ExprKind::Struct(..)
                    | ExprKind::Call(..)
                    | ExprKind::MethodCall(..)
                    | ExprKind::Closure(..)
            )
        {
            return;
        }
        let here = module(tcx, expr.hir_id.owner.to_def_id());
        if excluded(&here) {
            return;
        }
        if let ExprKind::Struct(_, fields, hir::StructTailExpr::None) = expr.kind {
            if !expr.span.from_expansion() {
                self.copy_mapping(cx, expr, fields);
            } else if expr.span.macro_backtrace().any(|exp| {
                exp.macro_def_id
                    .is_some_and(|d| !d.is_local() && path(tcx, d) == "sqlx_macros::expand_query")
            }) && let Some(row) = adt(cx.typeck_results().expr_ty(expr))
                && row.is_local()
                && !tcx.def_span(row).from_expansion()
            {
                self.queries.push(Query {
                    row,
                    span: expr.span.source_callsite(),
                    hir_id: expr.hir_id,
                    sql: None,
                });
            }
        }
        if let Some(id) = callee(cx, expr) {
            // Derives often place the resolved callback expression at the helper attribute's
            // source span even though the enclosing function belongs to an expansion.
            if id.is_local()
                && matches!(tcx.def_kind(id), DefKind::Fn | DefKind::AssocFn)
                && let Some(owner) = model(&here)
                && let Some((_, role)) = self
                    .callbacks
                    .iter()
                    .find(|(span, _)| span.contains(expr.span))
                && tcx.def_span(expr.hir_id.owner).macro_backtrace().any(|e| {
                    e.macro_def_id.is_some_and(|d| {
                        matches!(
                            tcx.crate_name(d.krate).as_str(),
                            "serde_derive" | "utoipa_gen"
                        )
                    })
                })
                && !tcx.def_span(id).from_expansion()
                && self.reported.insert(tcx.def_span(id))
            {
                integration(cx, owner, &module(tcx, id), role, id);
            }
            self.query(cx, expr, id);
            if model(&here).is_some()
                && (!expr.span.from_expansion()
                    || expr.span.macro_backtrace().any(|exp| {
                        exp.macro_def_id
                            .is_some_and(|d| tcx.crate_name(d.krate).as_str() == "sqlx_macros")
                    }))
            {
                self.check_call(cx, expr, id);
            }
        }
        if let ExprKind::Closure(c) = expr.kind
            && let hir::ClosureKind::Coroutine(hir::CoroutineKind::Desugared(
                hir::CoroutineDesugaring::Async,
                hir::CoroutineSource::Block,
            )) = c.kind
            && !c.fn_decl_span.from_expansion()
            && model(&here).is_some()
        {
            asynchronous(cx, c.fn_decl_span);
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        let mut seen = HashSet::new();
        for query in &self.queries {
            if !self.resources.contains(&query.row) {
                continue;
            }
            if seen.insert(query.row) {
                for field in tcx
                    .adt_def(query.row)
                    .all_fields()
                    .filter(|f| hidden(tcx, f.did))
                {
                    let Some(id) = field.did.as_local() else {
                        continue;
                    };
                    tcx.emit_node_span_lint(MODEL_HIDDEN_FIELDS,tcx.local_def_id_to_hir_id(id),tcx.def_span(id),DiagDecorator(|diag| {
                        diag.primary_message("shared query projection selects a field hidden from serialization");
                        diag.span_note(query.span,"this query supplies a public resource");
                        diag.help("omit the column from the public projection and keep internal data in a separate type; do not expose this field");
                    }));
                }
            }
            if let Some(sql) = query.sql.or_else(|| self.sql.get(&query.span).copied())
                && let Some(offset) = output_wildcard(sql.as_str())
            {
                let before = &sql.as_str()[..offset];
                let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
                let column = before
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .count()
                    + 1;
                tcx.emit_node_span_lint(MODEL_EXPLICIT_PROJECTION,query.hir_id,query.span,DiagDecorator(|diag| {
                    diag.primary_message(format!("shared projection expands `*` at SQL line {line}, column {column}"));
                    diag.help("list only the public output columns so a new database column cannot change this resource");
                }));
            }
        }
        for copy in &self.copies {
            if self.resources.contains(&copy.destination)
                && let Some(query) = self.queries.iter().find(|q| q.row == copy.source)
            {
                tcx.emit_node_span_lint(SPLIT_QUERY_RESPONSE_MODEL,copy.hir_id,copy.span,DiagDecorator(|diag| {
                    diag.primary_message("response duplicates a query projection field for field");
                    diag.span_note(tcx.def_span(copy.source),"SQL projection declared here");
                    diag.span_note(tcx.def_span(copy.destination),"serialized resource declared here");
                    diag.span_note(query.span,"query supplies this row type");
                    diag.help("select only public fields, alias them in SQL, and use one model type for the query, response and schema");
                }));
            }
        }
    }
}
