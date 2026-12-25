//! Names, types and derive-helper options as rustc resolved them, for every pass.
use rustc_ast::{token::TokenKind, tokenstream::TokenTree};
use rustc_attr_ir::{AttrArgs, Attribute};
use rustc_hir::{Expr, ExprKind, HirId};
use rustc_lint::LateContext;
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{Span, Symbol, def_id::DefId};

/// The defining crate and module, never a re-export: `axum::json::Json`.
pub fn path(tcx: TyCtxt<'_>, id: DefId) -> String {
    format!(
        "{}{}",
        tcx.crate_name(id.krate),
        tcx.def_path(id).to_string_no_crate_verbose()
    )
}

/// The module that contains a local item, such as `::notes::http`. Empty for other crates.
pub fn module(tcx: TyCtxt<'_>, id: impl Into<DefId>) -> String {
    let Some(local) = id.into().as_local() else {
        return String::new();
    };
    tcx.def_path(tcx.parent_module_from_def_id(local).to_def_id())
        .to_string_no_crate_verbose()
}

pub fn callee(cx: &LateContext<'_>, expr: &Expr<'_>) -> Option<DefId> {
    match expr.kind {
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        ExprKind::Call(func, _) => match cx.typeck_results().expr_ty(func).kind() {
            ty::FnDef(id, _) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

pub fn adt(ty: Ty<'_>) -> Option<DefId> {
    ty.peel_refs().ty_adt_def().map(|def| def.did())
}

pub fn declared_ty(tcx: TyCtxt<'_>, id: DefId) -> Ty<'_> {
    tcx.type_of(id).instantiate_identity().skip_normalization()
}

pub fn signature(tcx: TyCtxt<'_>, id: DefId) -> ty::FnSig<'_> {
    tcx.fn_sig(id)
        .instantiate_identity()
        .skip_normalization()
        .skip_binder()
}

/// One option of a derive helper: `skip`, `format = Password` or `rename(...)`.
pub struct HelperOption {
    pub key: Symbol,
    /// The identifier or literal after `=`, if that is all there is.
    pub value: Option<Symbol>,
    pub bare: bool,
    pub span: Span,
}

/// The top-level options of `#[helper(...)]`. Read tokens, because options such
/// as `value_type = Vec<String>` are not valid meta items.
pub fn options(tcx: TyCtxt<'_>, id: HirId, helper: &str) -> Vec<HelperOption> {
    let mut options = Vec::new();
    for attr in tcx.hir_attrs(id) {
        let Attribute::DeriveHelper(attr) = attr else {
            continue;
        };
        let AttrArgs::Delimited(args) = &attr.args else {
            continue;
        };
        if attr.path.segments.as_ref() != [Symbol::intern(helper)] {
            continue;
        }
        let tokens: Vec<_> = args.tokens.iter().collect();
        for option in tokens
            .split(|tree| matches!(tree, TokenTree::Token(t, _) if t.kind == TokenKind::Comma))
        {
            let [TokenTree::Token(first, _), rest @ ..] = option else {
                continue;
            };
            let TokenKind::Ident(key, _) = first.kind else {
                continue;
            };
            let value = match rest {
                [TokenTree::Token(eq, _), TokenTree::Token(value, _)]
                    if eq.kind == TokenKind::Eq =>
                {
                    match value.kind {
                        TokenKind::Ident(name, _) => Some(name),
                        TokenKind::Literal(literal) => Some(literal.symbol),
                        _ => None,
                    }
                }
                _ => None,
            };
            options.push(HelperOption {
                key,
                value,
                bare: rest.is_empty(),
                span: rest
                    .last()
                    .map_or(first.span, |last| first.span.to(last.span())),
            });
        }
    }
    options
}
