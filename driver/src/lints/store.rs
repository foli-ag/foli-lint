//! Store ownership follows the module rooted at `src/<feature>/store.rs`.
//! Use defining IDs for handles, accessor edges, calls, macros and projections.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rustc_ast::{LitKind, token, tokenstream::TokenTree};
use rustc_attr_ir::{Attribute, AttributeKind, lint::LintCheckKind};
use rustc_errors::DiagDecorator;
use rustc_hir::{self as hir, Expr, ExprKind, HirId, ItemKind, Node};
use rustc_lint::{LateContext, LateLintPass, Lint, LintStore, declare_tool_lint, impl_lint_pass};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{
    FileName, Span,
    def_id::{DefId, LocalDefId},
};

declare_tool_lint! { pub foli::STORE_BORROWED_DB, Deny, "a store must borrow only a database handle" }
declare_tool_lint! { pub foli::STORE_TRANSACTION_BOUNDARY, Deny, "the caller owns the database transaction" }
declare_tool_lint! { pub foli::STORE_QUERY_FILE, Deny, "store SQL belongs in a feature-local file" }
declare_tool_lint! { pub foli::STORE_QUERY_MODEL, Deny, "store queries must project into feature models or return at most one scalar column" }
declare_tool_lint! { pub foli::STORE_ACCESSOR, Deny, "store access must follow the feature path" }
declare_tool_lint! { pub foli::STORE_METHOD, Warn, "persistence operations belong on the mutable store" }

pub fn register(store: &mut LintStore) {
    store.register_lints(&Stores::lint_vec());
    store.register_late_lint_pass(Box::new(|_| Box::<Stores>::default()));
}

#[derive(Default)]
struct Stores {
    // Keyed by module, not file: operations in child modules have the same owner.
    features: HashMap<DefId, Feature>,
    owners: HashMap<DefId, DefId>,
    access: HashMap<DefId, Vec<Edge>>,
    calls: HashMap<(DefId, DefId, DefId), (HirId, Span)>,
    specializations: HashSet<(DefId, usize)>,
    stale_exceptions: Vec<Span>,
    queries: HashSet<Span>,
    free_functions: HashSet<DefId>,
}

impl_lint_pass!(Stores => [STORE_BORROWED_DB, STORE_TRANSACTION_BOUNDARY, STORE_QUERY_FILE,
    STORE_QUERY_MODEL, STORE_ACCESSOR, STORE_METHOD]);

struct Feature {
    directory: PathBuf,
    segments: Vec<String>,
    name: String,
    store: Option<DefId>,
    extension: Option<DefId>,
    legacy_projection: Option<LocalDefId>,
}

// One edge per impl, even when the implementation uses the default method.
struct Edge {
    method: DefId,
    implementation: DefId,
    receiver: Option<DefId>,
}

// SQLx 0.9 selects the final constructor from Describe::columns(). Only
// inspect the macro's result, never a constructor inside a bind argument.
fn scalar_output_proven<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    callee(cx, expr.peel_blocks()).is_some_and(|id| {
        !id.is_local()
            && matches!(
                definition(cx.tcx, id).as_str(),
                "sqlx_core::query::query_with_result"
                    | "sqlx_core::query_scalar::query_scalar_with_result"
            )
    })
}

fn report(
    tcx: TyCtxt<'_>,
    lint: &'static Lint,
    id: HirId,
    span: Span,
    message: impl Into<String>,
    help: impl Into<String>,
) {
    tcx.emit_node_span_lint(
        lint,
        id,
        span,
        DiagDecorator(|diag| {
            diag.primary_message(message.into());
            diag.help(help.into());
        }),
    );
}

fn definition(tcx: TyCtxt<'_>, id: DefId) -> String {
    format!(
        "{}{}",
        tcx.crate_name(id.krate),
        tcx.def_path(id).to_string_no_crate_verbose()
    )
}

fn source(tcx: TyCtxt<'_>, span: Span) -> Option<PathBuf> {
    let FileName::Real(file) = tcx.sess.source_map().span_to_filename(span) else {
        return None;
    };
    file.local_path()?.canonicalize().ok()
}

fn handle(tcx: TyCtxt<'_>, id: DefId) -> bool {
    !id.is_local()
        && matches!(
            definition(tcx, id).as_str(),
            "sqlx_postgres::connection::PgConnection"
                | "sqlx_sqlite::connection::SqliteConnection"
                | "sqlx_mysql::connection::MySqlConnection"
                | "sqlx_core::any::connection::AnyConnection"
                | "sqlx_core::transaction::Transaction"
                | "sqlx_core::pool::connection::PoolConnection"
        )
}

// A proof may deliberately be defined in a store, next to its only constructor.
// Require a resolved database field, including one supplied by a generic accessor.
pub(super) fn database_handle<'tcx>(tcx: TyCtxt<'tcx>, ty: Ty<'tcx>) -> bool {
    let ty::Adt(def, args) = ty.peel_refs().kind() else {
        return false;
    };
    let id = def.did();
    let sqlx = |id: DefId| {
        handle(tcx, id) || (!id.is_local() && definition(tcx, id) == "sqlx_core::pool::Pool")
    };
    if !id.is_local() {
        return sqlx(id);
    }
    def.is_struct()
        && definition(tcx, id).contains("::store::")
        && def.all_fields().any(|field| {
            let concrete = field.ty(tcx, args).skip_normalization().peel_refs();
            concrete.ty_adt_def().is_some_and(|adt| sqlx(adt.did()))
                || database_type(tcx, id, declared_ty(tcx, field.did).peel_refs())
        })
}

fn declared_ty(tcx: TyCtxt<'_>, id: DefId) -> Ty<'_> {
    tcx.type_of(id).instantiate_identity().skip_normalization()
}

fn signature(tcx: TyCtxt<'_>, id: DefId) -> ty::FnSig<'_> {
    tcx.fn_sig(id)
        .instantiate_identity()
        .skip_normalization()
        .skip_binder()
}

fn mutable_method(tcx: TyCtxt<'_>, id: DefId) -> bool {
    tcx.associated_item(id).is_method()
        && signature(tcx, id)
            .inputs()
            .first()
            .is_some_and(|ty| matches!(ty.kind(), ty::Ref(_, _, hir::Mutability::Mut)))
}

// Instantiate the trait signature for each impl. In `Store<'_, Self>` the
// parameter of interest is Self *after* substitution, not the field's spelling.
impl Edge {
    fn output<'tcx>(&self, tcx: TyCtxt<'tcx>) -> Ty<'tcx> {
        if tcx.impl_is_of_trait(self.implementation) {
            let args = tcx
                .impl_trait_ref(self.implementation)
                .instantiate_identity()
                .skip_normalization()
                .args
                .extend_to(tcx, self.method, |param, _| tcx.mk_param_from_def(param));
            tcx.fn_sig(self.method)
                .instantiate(tcx, args)
                .skip_normalization()
                .skip_binder()
                .output()
        } else {
            signature(tcx, self.method).output()
        }
    }
}

fn database_type<'tcx>(tcx: TyCtxt<'tcx>, owner: DefId, ty: Ty<'tcx>) -> bool {
    if let Some(def) = ty.ty_adt_def() {
        return handle(tcx, def.did());
    }
    if !matches!(ty.kind(), ty::Param(_)) {
        return false;
    }
    tcx.clauses_of(owner).clauses.iter().any(|(clause, _)| {
        let Some(bound) = clause.as_trait_clause() else {
            return false;
        };
        let bound = bound.skip_binder();
        if bound.self_ty() != ty || bound.polarity != ty::ClausePolarity::Positive {
            return false;
        }
        match definition(tcx, bound.def_id()).as_str() {
            "sqlx_core::connection::Connection" => true,
            "core::convert::AsMut" => bound
                .trait_ref
                .args
                .type_at(1)
                .ty_adt_def()
                .is_some_and(|d| handle(tcx, d.did())),
            _ => false,
        }
    })
}

impl Feature {
    fn discover(tcx: TyCtxt<'_>, root: &Path, module: &hir::Mod<'_>) -> Option<Self> {
        let file = source(tcx, module.spans.inner_span)?;
        if file.file_name()? != "store.rs" {
            return None;
        }
        let directory = file.parent()?.to_owned();
        let segments: Vec<_> = directory
            .strip_prefix(root)
            .ok()?
            .iter()
            .map(|part| part.to_str().map(str::to_owned))
            .collect::<Option<_>>()?;
        let name: String = segments
            .last()?
            .split('_')
            .filter_map(|word| {
                let mut chars = word.chars();
                Some(format!(
                    "{}{}",
                    chars.next()?.to_uppercase(),
                    chars.as_str()
                ))
            })
            .collect();
        let expected = format!("{name}Store");
        let ext = format!("{name}Ext");
        let mut feature = Self {
            directory,
            segments,
            name,
            store: None,
            extension: None,
            legacy_projection: None,
        };
        for &id in module.item_ids {
            let item = tcx.hir_item(id);
            if item.span.from_expansion() {
                continue;
            }
            match item.kind {
                ItemKind::Struct(ident, ..) if ident.as_str() == expected => {
                    feature.store = Some(id.owner_id.to_def_id())
                }
                ItemKind::Trait { ident, .. } if ident.as_str() == ext => {
                    feature.extension = Some(id.owner_id.to_def_id())
                }
                _ => {}
            }
        }
        Some(feature)
    }

    fn access_path(&self) -> String {
        format!("tx.{}()", self.segments.join("()."))
    }

    fn check(&self, tcx: TyCtxt<'_>, module: DefId, stores: &Stores) {
        if let Some(model) = self.legacy_projection {
            let dir = self.segments.join("/");
            report(
                tcx,
                STORE_QUERY_MODEL,
                tcx.local_def_id_to_hir_id(model),
                tcx.def_span(model),
                "this feature's SQL projections are defined in `model.rs` instead of `model/mod.rs`",
                format!("move `src/{dir}/model.rs` to `src/{dir}/model/mod.rs`"),
            );
        }
        let id = tcx.local_def_id_to_hir_id(module.expect_local());
        let method = self.segments.last().unwrap();
        let path = self.access_path();
        let (Some(store), Some(ext)) = (self.store, self.extension) else {
            report(
                tcx,
                STORE_ACCESSOR,
                id,
                tcx.def_span(module),
                format!("missing store or matching extension trait for `{path}`"),
                format!(
                    "define one `{0}Store` and a `{0}Ext` trait with `fn {method}(&mut self) -> {0}Store<…>` in store.rs",
                    self.name
                ),
            );
            return;
        };
        let methods: Vec<_> = tcx
            .associated_items(ext)
            .in_definition_order()
            .filter(|item| item.is_fn())
            .collect();
        let edges = stores.access.get(&store).map_or(&[][..], Vec::as_slice);
        if !matches!(methods.as_slice(), [item] if item.name().as_str() == method
            && mutable_method(tcx, item.def_id) && signature(tcx, item.def_id).inputs().len() == 1
            && edges.iter().any(|edge| edge.method == item.def_id))
        {
            report(
                tcx,
                STORE_ACCESSOR,
                tcx.local_def_id_to_hir_id(ext.expect_local()),
                tcx.def_span(ext),
                format!(
                    "`{}` must expose one implemented accessor for `{}`",
                    tcx.item_name(ext),
                    tcx.item_name(store)
                ),
                format!(
                    "implement `fn {method}(&mut self) -> {}<…>` for `{path}`",
                    tcx.item_name(store)
                ),
            );
        }
        for edge in edges {
            // Reborrowing the same store is not a new entry point.
            if edge.receiver == Some(store) && tcx.trait_of_assoc(edge.method) != Some(ext) {
                continue;
            }
            if tcx.trait_of_assoc(edge.method) != Some(ext)
                || !stores.valid_parent(tcx, &self.segments, edge)
            {
                let imp = edge.implementation.expect_local();
                let (node, span) = edge
                    .receiver
                    .and_then(|receiver| stores.calls.get(&(edge.method, receiver, store)))
                    .copied()
                    .unwrap_or_else(|| (tcx.local_def_id_to_hir_id(imp), tcx.def_span(imp)));
                report(
                    tcx,
                    STORE_ACCESSOR,
                    node,
                    span,
                    format!(
                        "accessor for `{}` bypasses its feature path",
                        tcx.item_name(store)
                    ),
                    format!(
                        "expose `{method}()` through the matching parent handle and use `{path}`"
                    ),
                );
            }
        }
    }
}

impl Stores {
    fn owner(&self, tcx: TyCtxt<'_>, mut id: DefId) -> Option<DefId> {
        loop {
            if self.features.contains_key(&id) {
                return Some(id);
            }
            id = tcx.opt_parent(id)?;
        }
    }

    fn index_impl(&mut self, tcx: TyCtxt<'_>, implementation: DefId) {
        let container = tcx
            .impl_opt_trait_id(implementation)
            .unwrap_or(implementation);
        if !container.is_local() {
            return;
        }
        let self_ty = declared_ty(tcx, implementation).peel_refs();
        let receiver = self_ty.ty_adt_def().map(|def| def.did());
        if container == implementation
            && let ty::Adt(def, args) = self_ty.kind()
            && self.owners.contains_key(&def.did())
        {
            for (index, arg) in args.iter().enumerate() {
                if arg
                    .as_type()
                    .is_some_and(|ty| database_type(tcx, implementation, ty))
                {
                    self.specializations.insert((def.did(), index));
                }
            }
        }
        for item in tcx
            .associated_items(container)
            .in_definition_order()
            .filter(|item| item.is_method())
        {
            if tcx.def_span(item.def_id).from_expansion() {
                continue;
            }
            if let ty::Adt(output, _) = signature(tcx, item.def_id).output().kind()
                && output.did().is_local()
            {
                self.access.entry(output.did()).or_default().push(Edge {
                    method: item.def_id,
                    implementation,
                    receiver,
                });
            }
        }
    }

    // Follow typed edges backwards. A namespace need not have its own store.rs.
    fn valid_parent(&self, tcx: TyCtxt<'_>, segments: &[String], edge: &Edge) -> bool {
        let prefix = &segments[..segments.len() - 1];
        let Some(parent) = prefix.last() else {
            return database_type(
                tcx,
                edge.implementation,
                declared_ty(tcx, edge.implementation).peel_refs(),
            );
        };
        let Some(receiver) = edge.receiver else {
            return false;
        };
        if let Some(feature) = self.features.values().find(|f| f.segments == prefix) {
            return feature.store == Some(receiver);
        }
        self.access.get(&receiver).is_some_and(|edges| {
            edges.iter().any(|edge| {
                tcx.item_name(edge.method).as_str() == parent
                    && mutable_method(tcx, edge.method)
                    && signature(tcx, edge.method).inputs().len() == 1
                    && self.valid_parent(tcx, prefix, edge)
            })
        })
    }

    fn generic_borrow(&self, tcx: TyCtxt<'_>, store: DefId, index: usize) -> bool {
        let specialized = self.specializations.contains(&(store, index));
        let Some(edges) = self.access.get(&store) else {
            return specialized;
        };
        let mut incoming = edges
            .iter()
            .filter(|edge| edge.receiver != Some(store))
            .peekable();
        if incoming.peek().is_none() {
            return specialized;
        }
        incoming.all(|edge| {
            let ty::Adt(_, args) = edge.output(tcx).kind() else { return false };
            let arg = args.type_at(index);
            if database_type(tcx, edge.implementation, arg) { return true; }
            if !matches!(arg.kind(), ty::Param(_)) { return false; }
            if specialized { return true; }
            // A child may forward the exact generic borrow from its parent.
            // Check the instantiated field type, not just a shared parameter name.
            let ty::Adt(parent, parent_args) = declared_ty(tcx, edge.implementation).kind() else { return false };
            if !self.owners.contains_key(&parent.did()) || parent.did() == store { return false; }
            let mut fields = parent.non_enum_variant().fields.iter();
            let (Some(field), None) = (fields.next(), fields.next()) else { return false };
            matches!(field.ty(tcx, parent_args).skip_normalization().kind(), ty::Ref(_, inner, hir::Mutability::Mut) if inner == arg)
        })
    }

    fn check_fields(&self, tcx: TyCtxt<'_>, store: DefId, fields: &[hir::FieldDef<'_>]) {
        let valid = if let [field] = fields
            && tcx.visibility(field.def_id)
                == ty::Visibility::Restricted(
                    tcx.parent_module_from_def_id(store.expect_local()).into(),
                )
            && let ty::Ref(_, inner, hir::Mutability::Mut) =
                declared_ty(tcx, field.def_id.to_def_id()).kind()
        {
            match inner.kind() {
                ty::Adt(def, _) => handle(tcx, def.did()),
                ty::Param(param) => {
                    database_type(tcx, store, inner)
                        || self.generic_borrow(tcx, store, param.index as usize)
                }
                _ => false,
            }
        } else {
            false
        };
        if !valid {
            report(
                tcx,
                STORE_BORROWED_DB,
                tcx.local_def_id_to_hir_id(store.expect_local()),
                tcx.def_span(store),
                "a store must hold only a private mutable borrow of a database connection or transaction",
                "borrow the caller's handle as `&mut C` with database-backed implementations; pass settings to each operation instead",
            );
        }
    }
}

fn callee<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<DefId> {
    match expr.kind {
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        ExprKind::Call(func, _) => match cx.typeck_results().expr_ty(func).kind() {
            ty::FnDef(id, _) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

fn api_owner(tcx: TyCtxt<'_>, id: DefId) -> Option<String> {
    if let Some(trait_id) = tcx.trait_of_assoc(id) {
        return Some(definition(tcx, trait_id));
    }
    let imp = tcx.inherent_impl_of_assoc(id)?;
    Some(definition(tcx, declared_ty(tcx, imp).ty_adt_def()?.did()))
}

fn boundary(tcx: TyCtxt<'_>, id: DefId) -> bool {
    let Some(owner) = api_owner(tcx, id) else {
        return false;
    };
    matches!(
        (owner.as_str(), tcx.item_name(id).as_str()),
        ("sqlx_core::acquire::Acquire", "acquire" | "begin")
            | (
                "sqlx_core::connection::Connection",
                "connect" | "connect_with" | "begin" | "begin_with" | "transaction"
            )
            | ("sqlx_core::connection::ConnectOptions", "connect")
            | (
                "sqlx_core::pool::Pool",
                "connect"
                    | "connect_with"
                    | "acquire"
                    | "try_acquire"
                    | "begin"
                    | "try_begin"
                    | "begin_with"
                    | "try_begin_with"
            )
            | (
                "sqlx_core::pool::options::PoolOptions",
                "connect" | "connect_with"
            )
            | (
                "sqlx_core::transaction::Transaction"
                    | "sqlx_core::transaction::TransactionManager",
                "begin" | "commit" | "rollback" | "start_rollback"
            )
    )
}

fn inline_query<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>, id: DefId) -> bool {
    let tcx = cx.tcx;
    if matches!(
        api_owner(tcx, id).as_deref(),
        Some("sqlx_core::executor::Executor")
    ) {
        let sql = match expr.kind {
            ExprKind::MethodCall(_, _, args, _) => args.first(),
            ExprKind::Call(_, args) => args.get(1),
            _ => None,
        };
        return sql.is_some_and(|arg| {
            let ty = cx.typeck_results().expr_ty(arg).peel_refs();
            ty.is_str()
                || ty
                    .ty_adt_def()
                    .is_some_and(|def| definition(tcx, def.did()) == "sqlx_core::sql_str::SqlStr")
        });
    }
    matches!(
        definition(tcx, id).as_str(),
        "sqlx_core::query::query"
            | "sqlx_core::query::query_with"
            | "sqlx_core::query::query_with_result"
            | "sqlx_core::query_as::query_as"
            | "sqlx_core::query_as::query_as_with"
            | "sqlx_core::query_as::query_as_with_result"
            | "sqlx_core::query_scalar::query_scalar"
            | "sqlx_core::query_scalar::query_scalar_with"
            | "sqlx_core::query_scalar::query_scalar_with_result"
            | "sqlx_core::raw_sql::raw_sql"
    )
}

fn executes_query(tcx: TyCtxt<'_>, id: DefId) -> bool {
    matches!(
        tcx.item_name(id).as_str(),
        "execute"
            | "execute_many"
            | "fetch"
            | "fetch_many"
            | "fetch_one"
            | "fetch_optional"
            | "fetch_all"
    ) && matches!(
        api_owner(tcx, id).as_deref(),
        Some(
            "sqlx_core::executor::Executor"
                | "sqlx_core::query::Query"
                | "sqlx_core::query::Map"
                | "sqlx_core::query_as::QueryAs"
                | "sqlx_core::query_scalar::QueryScalar"
                | "sqlx_core::raw_sql::RawSql"
        )
    )
}

// Keep the outer SQLx identity even through aliases. Never classify generated calls
// to the query constructors as authored inline SQL.
fn query_macro(tcx: TyCtxt<'_>, span: Span) -> Option<(String, Span)> {
    span.macro_backtrace().find_map(|expansion| {
        let id = expansion.macro_def_id?;
        if id.is_local()
            || tcx.crate_name(id.krate).as_str() != "sqlx"
            || expansion.call_site.from_expansion()
        {
            return None;
        }
        let name = tcx.item_name(id);
        matches!(
            name.as_str(),
            "query"
                | "query_as"
                | "query_scalar"
                | "query_file"
                | "query_file_as"
                | "query_file_scalar"
                | "query_unchecked"
                | "query_as_unchecked"
                | "query_scalar_unchecked"
                | "query_file_unchecked"
                | "query_file_as_unchecked"
                | "query_file_scalar_unchecked"
        )
        .then(|| (name.to_string(), expansion.call_site))
    })
}

// Both accepted macros require a literal file argument. Token trees preserve
// comments, raw/escaped strings and nested delimiters without splitting on commas.
fn query_path(tcx: TyCtxt<'_>, span: Span, projected: bool) -> Option<PathBuf> {
    let text = tcx.sess.source_map().span_to_snippet(span).ok()?;
    let stream = rustc_parse::source_str_to_stream(
        &tcx.sess.psess,
        FileName::anon_source_code(&text),
        text,
        Some(span),
    )
    .map_err(|errors| {
        for error in errors {
            error.cancel();
        }
    })
    .ok()?;
    let TokenTree::Delimited(_, _, _, args) = stream.iter().last()? else {
        return None;
    };
    let mut args = args.iter();
    if projected {
        args.find(|tree| matches!(tree, TokenTree::Token(t, _) if t.kind == token::Comma))?;
    }
    // A generic output path may itself have commas. The file is the first
    // top-level string literal, before any bind expressions.
    args.find_map(|tree| {
        let TokenTree::Token(t, _) = tree else {
            return None;
        };
        let LitKind::Str(value, _) = LitKind::from_token_lit(token::Lit::from_token(t)?).ok()?
        else {
            return None;
        };
        Some(PathBuf::from(value.as_str()))
    })
}

impl Stores {
    fn check_free_function(&mut self, tcx: TyCtxt<'_>, id: HirId) {
        for (_, node) in tcx.hir_parent_iter(id) {
            match node {
                Node::ImplItem(_) | Node::TraitItem(_) => return,
                Node::Item(item) => {
                    let function = item.owner_id.to_def_id();
                    if matches!(item.kind, ItemKind::Fn { .. })
                        && !item.span.from_expansion()
                        && tcx.visibility(function)
                            != ty::Visibility::Restricted(tcx.parent_module(item.hir_id()).into())
                        && self.free_functions.insert(function)
                    {
                        report(
                            tcx,
                            STORE_METHOD,
                            item.hir_id(),
                            tcx.def_span(function),
                            "visible free function runs a persistence query",
                            "move this operation onto the store as an `&mut self` method, or make the helper private",
                        );
                    }
                    return;
                }
                _ => {}
            }
        }
    }

    fn file_error(&self, tcx: TyCtxt<'_>, module: DefId, id: HirId, site: Span, message: &str) {
        let dir = self.features[&module].segments.join("/");
        report(
            tcx,
            STORE_QUERY_FILE,
            id,
            site,
            message,
            format!(
                "put SQL in `src/{dir}/sql/` and use `sqlx::query_file_as!` for a model or `sqlx::query_file_scalar!` for zero or one output column"
            ),
        );
    }

    fn macro_query<'tcx>(
        &mut self,
        cx: &LateContext<'tcx>,
        module: DefId,
        expr: &'tcx Expr<'tcx>,
        name: &str,
        site: Span,
    ) {
        let tcx = cx.tcx;
        let id = expr.hir_id;
        let projected = name == "query_file_as";
        let scalar = name == "query_file_scalar";
        if self.queries.insert(site) {
            self.check_free_function(tcx, id);
            if !projected && !scalar {
                self.file_error(
                    tcx,
                    module,
                    id,
                    site,
                    "store queries must use a checked SQLx file query with an explicit projection",
                );
                return;
            }
            if let Some(path) = query_path(tcx, site, projected)
                && let Some(root) = std::env::var_os("CARGO_MANIFEST_DIR")
            {
                let sql = self.features[&module].directory.join("sql");
                if path.is_absolute()
                    || !PathBuf::from(root)
                        .join(path)
                        .canonicalize()
                        .is_ok_and(|p| p.starts_with(sql))
                {
                    self.file_error(
                        tcx,
                        module,
                        id,
                        site,
                        "SQL file is outside the owning feature's `sql/` directory",
                    );
                }
            }
            if scalar && !scalar_output_proven(cx, expr) {
                report(
                    tcx,
                    STORE_QUERY_MODEL,
                    id,
                    site,
                    "SQLx did not establish zero or one output column for this scalar query",
                    "use `query_file_as!` with a feature model for a multi-column result",
                );
            }
        }
        // The mapper constructs the requested struct. Its inferred ADT is the
        // definition behind any alias or re-export, not the source spelling.
        if projected
            && matches!(expr.kind, ExprKind::Struct(..))
            && let Some(model) = cx.typeck_results().expr_ty(expr).ty_adt_def()
        {
            let feature = self.features.get_mut(&module).unwrap();
            if model.is_struct()
                && let Some(local) = model.did().as_local()
                && let Some(file) = source(tcx, tcx.def_span(local))
            {
                if file == feature.directory.join("model/mod.rs") {
                    return;
                }
                if file == feature.directory.join("model.rs") {
                    feature.legacy_projection.get_or_insert(local);
                    return;
                }
            }
            report(
                tcx,
                STORE_QUERY_MODEL,
                id,
                site,
                format!(
                    "`{}` is not a projection from this feature's model",
                    tcx.item_name(model.did())
                ),
                format!(
                    "move the projection struct to `src/{}/model/mod.rs`",
                    feature.segments.join("/")
                ),
            );
        }
    }
}

impl<'tcx> LateLintPass<'tcx> for Stores {
    fn check_crate(&mut self, cx: &LateContext<'tcx>) {
        let tcx = cx.tcx;
        if tcx.sess.opts.test {
            return;
        }
        let Some(root) = std::env::var_os("CARGO_MANIFEST_DIR")
            // source() resolves symlinks, so the prefix must too.
            .and_then(|p| PathBuf::from(p).join("src").canonicalize().ok())
        else {
            return;
        };
        let items = tcx.hir_crate_items(());
        for id in items.free_items() {
            let item = tcx.hir_item(id);
            if !item.span.from_expansion()
                && let ItemKind::Mod(_, module) = item.kind
                && !item.span.contains(module.spans.inner_span)
                && let Some(feature) = Feature::discover(tcx, &root, module)
            {
                let module = id.owner_id.to_def_id();
                if let Some(store) = feature.store {
                    self.owners.insert(store, module);
                }
                self.features.insert(module, feature);
            }
        }
        if self.features.is_empty() {
            return;
        }
        for id in items.free_items() {
            let item = tcx.hir_item(id);
            if !item.span.from_expansion() && matches!(item.kind, ItemKind::Impl(..)) {
                self.index_impl(tcx, id.owner_id.to_def_id());
            }
        }
    }

    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::Item<'tcx>) {
        if item.span.from_expansion() || self.features.is_empty() {
            return;
        }
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        if let ItemKind::Struct(ident, _, data) = &item.kind
            && let Some(module) = self.owner(tcx, id)
        {
            if self.owners.contains_key(&id) {
                self.check_fields(tcx, id, data.fields());
            } else if ident.as_str().ends_with("Store")
                && self.features[&module].store.is_some()
                && (self.access.contains_key(&id)
                    || data.fields().iter().any(|field| {
                        let ty = declared_ty(tcx, field.def_id.to_def_id()).peel_refs();
                        database_type(tcx, id, ty)
                            || ty.ty_adt_def().is_some_and(|def| {
                                definition(tcx, def.did()) == "sqlx_core::pool::Pool"
                            })
                    }))
            {
                report(
                    tcx,
                    STORE_ACCESSOR,
                    item.hir_id(),
                    ident.span,
                    "a feature has more than one store",
                    "use the existing store or split this entity into a subfeature with its own store.rs",
                );
            }
        }
    }

    fn check_attribute(&mut self, cx: &LateContext<'tcx>, attr: &'tcx Attribute) {
        if self.features.is_empty() {
            return;
        }
        let Attribute::Parsed(AttributeKind::LintCheck(checks)) = attr else {
            return;
        };
        let id = cx.last_node_with_lint_attrs;
        for check in checks {
            if !matches!(check.kind, LintCheckKind::Allow | LintCheckKind::Expect)
                || check.lint_name_normalized.to_string() != "foli::store_query_model"
            {
                continue;
            }
            // rustc also visits the enclosing Stmt with the same attributes.
            if matches!(cx.tcx.hir_node(id), Node::Stmt(stmt) if matches!(stmt.kind, hir::StmtKind::Let(_)))
            {
                continue;
            }
            self.stale_exceptions.push(check.lint_span);
        }
    }

    fn check_crate_post(&mut self, cx: &LateContext<'tcx>) {
        if cx.tcx.dcx().has_errors_excluding_lint_errors().is_some() {
            return;
        }
        let mut features: Vec<_> = self.features.iter().collect();
        features.sort_by_key(|(_, feature)| &feature.directory);
        for (&module, feature) in features {
            feature.check(cx.tcx, module, self);
        }
        // A lint emitted at the statement would be silenced by the very
        // attribute being rejected, so this is a hard error.
        for &span in &self.stale_exceptions {
            cx.tcx.dcx()
                .struct_span_err(span, "foli::store_query_model: obsolete query projection exception")
                .with_help("remove this exception; `query_file_scalar!` needs none for zero or one output column, and `query_file_as!` requires a feature model")
                .emit();
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if self.features.is_empty() {
            return;
        }
        let tcx = cx.tcx;
        // Match a call by the resolved method, adjusted receiver and returned
        // ADT. Temporaries, aliases, UFCS and named parent bindings are alike.
        if !expr.span.from_expansion()
            && matches!(expr.kind, ExprKind::MethodCall(..) | ExprKind::Call(..))
            && let Some(result) = cx.typeck_results().expr_ty(expr).ty_adt_def()
            && self.owners.contains_key(&result.did())
            && let Some(method) = callee(cx, expr)
            && let Some(item) = tcx.opt_associated_item(method)
            && item.is_method()
        {
            let receiver = match expr.kind {
                ExprKind::MethodCall(_, receiver, ..) => Some(receiver),
                ExprKind::Call(_, args) => args.first(),
                _ => None,
            };
            if let Some(receiver) = receiver.and_then(|e| {
                cx.typeck_results()
                    .expr_ty_adjusted(e)
                    .peel_refs()
                    .ty_adt_def()
            }) {
                self.calls
                    .entry((
                        item.trait_item_def_id().unwrap_or(method),
                        receiver.did(),
                        result.did(),
                    ))
                    .or_insert((expr.hir_id, expr.span));
            }
        }
        let Some(module) = self.owner(tcx, expr.hir_id.owner.to_def_id()) else {
            return;
        };
        if expr.span.from_expansion() {
            if let Some((name, site)) = query_macro(tcx, expr.span) {
                self.macro_query(cx, module, expr, &name, site);
            }
            return;
        }
        let Some(id) = callee(cx, expr) else { return };
        let id = tcx.trait_item_of(id).unwrap_or(id);
        if id.is_local()
            || tcx.crate_name(id.krate).as_str() != "sqlx_core"
            || tcx.opt_item_name(id).is_none()
        {
            return;
        }
        if boundary(tcx, id) {
            report(
                tcx,
                STORE_TRANSACTION_BOUNDARY,
                expr.hir_id,
                expr.span,
                format!(
                    "SQLx `{}` crosses the store transaction boundary",
                    tcx.item_name(id)
                ),
                "move acquisition and transaction control to the workflow or CLI, then call the store through the borrowed handle",
            );
        } else if inline_query(cx, expr, id) {
            self.check_free_function(tcx, expr.hir_id);
            self.file_error(
                tcx,
                module,
                expr.hir_id,
                expr.span,
                "inline SQLx query in a store",
            );
        } else if executes_query(tcx, id) {
            self.check_free_function(tcx, expr.hir_id);
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx hir::ImplItem<'tcx>) {
        let tcx = cx.tcx;
        let id = item.owner_id.to_def_id();
        if let hir::ImplItemKind::Fn(sig, _) = item.kind
            && sig.header.is_async()
            && !item.span.from_expansion()
            && let Some(imp) = tcx.inherent_impl_of_assoc(id)
            && !tcx.def_span(imp).from_expansion()
            && let Some(adt) = declared_ty(tcx, imp).ty_adt_def()
            && self.owners.contains_key(&adt.did())
            && !mutable_method(tcx, id)
        {
            report(
                tcx,
                STORE_METHOD,
                item.hir_id(),
                sig.span,
                "async store operation does not take `&mut self`",
                "take `&mut self` and use the store's borrowed database handle",
            );
        }
    }
}
