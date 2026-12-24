use std::collections::{HashMap, HashSet};

use rustc_ast::{token::TokenKind, tokenstream::TokenTree};
use rustc_attr_ir::{AttrArgs, Attribute, AttributeKind, lint::LintCheckKind};
use rustc_errors::DiagDecorator;
use rustc_hir::{ExprKind, HirId, ItemKind, def::DefKind};
use rustc_lint::declare_tool_lint;
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::{
    Span,
    def_id::{DefId, LocalDefId},
};

use super::handler::{AXUM_JSON, JSON, Operation, adt_path, feature, path};

declare_tool_lint! { pub foli::HTTP_MODEL_LOCATION, Deny, "HTTP payload declared outside the model module" }
declare_tool_lint! { pub foli::HTTP_TYPED_INPUT, Deny, "request without a typed input contract" }
declare_tool_lint! { pub foli::HTTP_TYPED_OUTPUT, Deny, "unstructured JSON operation result" }
declare_tool_lint! { pub foli::HTTP_WRITE_ONLY_INPUT, Deny, "password input lacks write-only schema or reaches a response" }
declare_tool_lint! { pub foli::HTTP_UNKNOWN_FIELDS, Deny, "application JSON input accepts unknown fields" }
declare_tool_lint! { pub foli::HTTP_UNTAGGED_OUTCOME, Deny, "competing response objects lack a discriminator" }

const VALUE: &str = "serde_json::value::Value";
const PATH: &str = "axum::extract::path::Path";
const QUERY: &str = "axum::extract::query::Query";

// Collect both roles before inspecting declarations: one type may occur in multiple operations.
#[derive(Default)]
pub(super) struct Models {
    inputs: HashSet<LocalDefId>,
    // Only types reached via an uninterrupted chain of ordinary serde derives
    // are evidence for an actual write-only serialization leak.
    derived: HashSet<LocalDefId>,
    serialized: HashSet<LocalDefId>,
    outputs: HashSet<LocalDefId>,
    parameters: HashSet<LocalDefId>,
    responses: HashMap<DefId, LocalDefId>,
}

// Resolve public trait definitions through the dependency, independent of how
// the application imported the trait and whether its impl was derived.
fn capability(tcx: TyCtxt<'_>, krate: &str, segments: &[&str]) -> Option<DefId> {
    let mut id = tcx
        .crates(())
        .iter()
        .find(|&&k| tcx.crate_name(k).as_str() == krate)?
        .as_def_id();
    for segment in segments {
        if tcx.def_kind(id) != DefKind::Mod {
            return None;
        }
        id = tcx.module_children(id).iter().find_map(|child| {
            let id = child.res.opt_def_id()?;
            (child.ident.name.as_str() == *segment
                && matches!(tcx.def_kind(id), DefKind::Mod | DefKind::Trait))
            .then_some(id)
        })?;
    }
    (tcx.def_kind(id) == DefKind::Trait && tcx.generics_of(id).count() == 1).then_some(id)
}

#[derive(Copy, Clone)]
enum Role {
    Input,
    Output { proven: bool },
}

impl Models {
    pub fn new(tcx: TyCtxt<'_>) -> Self {
        let mut models = Self::default();
        for item in tcx.hir_free_items() {
            let id = item.owner_id.to_def_id();
            let ItemKind::Impl(imp) = tcx.hir_item(item).kind else {
                continue;
            };
            if imp.of_trait.is_none() {
                continue;
            }
            let trait_ref = tcx
                .impl_trait_ref(id)
                .instantiate_identity()
                .skip_norm_wip();
            let Some(local) = trait_ref
                .self_ty()
                .ty_adt_def()
                .and_then(|d| d.did().as_local())
            else {
                continue;
            };
            match path(tcx, trait_ref.def_id).as_str() {
                "serde_core::ser::Serialize" if tcx.is_automatically_derived(id) => {
                    models.derived.insert(local);
                }
                "axum_core::response::into_response::IntoResponse"
                    if tcx.generics_of(id).count() == 0 =>
                {
                    if let Some(method) = imp
                        .items
                        .iter()
                        .map(|i| tcx.hir_impl_item(*i))
                        .find(|method| method.ident.name.as_str() == "into_response")
                    {
                        models
                            .responses
                            .insert(local.to_def_id(), method.owner_id.def_id);
                    }
                }
                _ => {}
            }
        }
        models
    }

    pub fn input<'tcx>(&mut self, op: &Operation<'tcx>, span: Span, ty: Ty<'tcx>) {
        let tcx = op.tcx;
        let ty::Adt(def, args) = ty.kind() else {
            return;
        };
        let api = path(tcx, def.did());
        match api.as_str() {
            JSON | AXUM_JSON | QUERY | PATH => {}
            "axum::extract::state::State" => return,
            "core::result::Result" | "foli_axum_rate_limit::extractor::RateLimited" => {
                if let Some(inner) = args.types().next() {
                    self.input(op, span, inner);
                }
                return;
            }
            _ => {
                for inner in args.types() {
                    self.input(op, span, inner);
                }
                return;
            }
        }
        let Some(payload) = args.types().next() else {
            return;
        };
        let json = matches!(api.as_str(), JSON | AXUM_JSON);
        let schema = if json { "ToSchema" } else { "IntoParams" };
        let opaque = match api.as_str() {
            QUERY => matches!(
                adt_path(tcx, payload).as_deref(),
                Some(
                    "std::collections::hash::map::HashMap"
                        | "alloc::collections::btree::map::BTreeMap"
                        | "serde_json::map::Map"
                )
            ),
            PATH => matches!(payload.kind(), ty::Tuple(fields) if fields.len() > 1),
            _ => adt_path(tcx, payload).as_deref() == Some(VALUE),
        };
        let missing = if opaque {
            Some("a named input type")
        } else if capability(tcx, "serde_core", &["de", "DeserializeOwned"])
            .is_some_and(|id| op.missing(id, payload))
        {
            Some("DeserializeOwned")
        } else if capability(tcx, "utoipa", &[schema]).is_some_and(|id| op.missing(id, payload)) {
            Some(schema)
        } else {
            None
        };
        if let Some(requirement) = missing {
            tcx.emit_node_span_lint(HTTP_TYPED_INPUT, op.hir, span, DiagDecorator(|diag| {
                diag.primary_message(format!("`{payload}` lacks {requirement} at the request boundary"));
                diag.help(format!("use a typed, deserializable request with `utoipa::{schema}` in `http/model.rs`"));
            }));
        }
        if json {
            self.payload(tcx, payload, Role::Input, &mut HashSet::new());
        } else if let Some(id) = payload.ty_adt_def().and_then(|d| d.did().as_local()) {
            self.parameters.insert(id);
        }
    }

    pub fn output<'tcx>(&mut self, op: &Operation<'tcx>, ty: Ty<'tcx>) {
        if self.response(op.tcx, ty, &mut HashSet::new()) {
            op.tcx.emit_node_span_lint(HTTP_TYPED_OUTPUT, op.hir, op.output, DiagDecorator(|diag| {
                diag.primary_message("operation returns an opaque `serde_json::Value` resource");
                diag.help("expose the typed resource or query projection directly, for example `Json<Vec<AccountSummary>>`");
            }));
        }
    }

    // A wrapper can build Json at the last moment. Only follow the actual
    // tail conversion; an intermediate JSON value is not a response.
    fn delegated<'tcx>(&self, tcx: TyCtxt<'tcx>, id: DefId) -> Option<Ty<'tcx>> {
        let method = *self.responses.get(&id)?;
        let tail = tcx.hir_body_owned_by(method).value.peel_blocks();
        let ExprKind::MethodCall(_, receiver, _, _) = tail.kind else {
            return None;
        };
        let results = tcx.typeck(method);
        let callee = results.type_dependent_def_id(tail.hir_id)?;
        let api = tcx.trait_of_assoc(tcx.trait_item_of(callee).unwrap_or(callee))?;
        (path(tcx, api) == "axum_core::response::into_response::IntoResponse")
            .then(|| results.expr_ty(receiver))
    }

    // Follow success wrappers to Json, not every local used in into_response.
    fn response<'tcx>(
        &mut self,
        tcx: TyCtxt<'tcx>,
        ty: Ty<'tcx>,
        stack: &mut HashSet<DefId>,
    ) -> bool {
        if let ty::Tuple(types) = ty.kind() {
            return types.last().is_some_and(|t| self.response(tcx, *t, stack));
        }
        let ty::Adt(def, args) = ty.kind() else {
            return false;
        };
        if !stack.insert(def.did()) {
            return false;
        }
        let mut opaque = false;
        match path(tcx, def.did()).as_str() {
            JSON | AXUM_JSON => {
                if let Some(body) = args.types().next() {
                    opaque = self.payload(
                        tcx,
                        body,
                        Role::Output { proven: true },
                        &mut HashSet::new(),
                    );
                }
            }
            "sebs_utoipa_axum::response::Created"
            | "sebs_utoipa_axum::response::Accepted"
            | "core::option::Option" => {
                if let Some(inner) = args.types().next() {
                    opaque = adt_path(tcx, inner).as_deref() == Some(VALUE)
                        || self.response(tcx, inner, stack);
                }
            }
            _ if def.did().is_local() => {
                if let Some(body) = self.delegated(tcx, def.did()) {
                    // A private rendering DTO is owned by the wrapper, not
                    // part of the handler's public model declarations.
                    opaque = Self::default().response(tcx, body, stack);
                } else {
                    for field in def.all_fields() {
                        opaque |= self.response(tcx, field.ty(tcx, args).skip_norm_wip(), stack);
                    }
                }
            }
            _ => {}
        }
        stack.remove(&def.did());
        opaque
    }

    // Return true for a Value resource through a transparent container. A Value
    // *field* in a typed object is not proof of an unstructured resource.
    fn payload<'tcx>(
        &mut self,
        tcx: TyCtxt<'tcx>,
        ty: Ty<'tcx>,
        role: Role,
        stack: &mut HashSet<DefId>,
    ) -> bool {
        let ty = ty.peel_refs();
        match ty.kind() {
            ty::Array(t, _) | ty::Slice(t) => return self.payload(tcx, t, role, stack),
            ty::Tuple(types) => {
                let mut opaque = false;
                for t in types.iter() {
                    opaque |= self.payload(tcx, t, role, stack);
                }
                return opaque;
            }
            _ => {}
        }
        let ty::Adt(def, args) = ty.kind() else {
            return false;
        };
        if let Some(id) = def.did().as_local() {
            if !stack.insert(def.did()) {
                return false;
            }
            let role = match role {
                Role::Input => {
                    self.inputs.insert(id);
                    Role::Input
                }
                Role::Output { proven } => {
                    self.outputs.insert(id);
                    let proven = proven
                        && self.derived.contains(&id)
                        && !flag(tcx, tcx.local_def_id_to_hir_id(id), "serde", "into");
                    if proven {
                        self.serialized.insert(id);
                    }
                    Role::Output { proven }
                }
            };
            for variant in def.variants() {
                let variant_hir = tcx.local_def_id_to_hir_id(variant.def_id.expect_local());
                if !role.reachable(tcx, variant_hir) {
                    continue;
                }
                for field in &variant.fields {
                    let fh = tcx.local_def_id_to_hir_id(field.did.expect_local());
                    if role.reachable(tcx, fh) {
                        self.payload(tcx, field.ty(tcx, args).skip_norm_wip(), role, stack);
                    }
                }
            }
            stack.remove(&def.did());
            return false;
        }
        let index = match path(tcx, def.did()).as_str() {
            VALUE => return true,
            "alloc::vec::Vec"
            | "alloc::boxed::Box"
            | "alloc::sync::Arc"
            | "alloc::rc::Rc"
            | "core::option::Option"
            | "alloc::collections::vec_deque::VecDeque"
            | "std::collections::hash::set::HashSet"
            | "alloc::collections::btree::set::BTreeSet" => 0,
            "std::collections::hash::map::HashMap" | "alloc::collections::btree::map::BTreeMap" => {
                1
            }
            _ => return false,
        };
        args.types()
            .nth(index)
            .is_some_and(|t| self.payload(tcx, t, role, stack))
    }

    pub fn finish(self, tcx: TyCtxt<'_>) {
        exceptions(tcx, rustc_hir::CRATE_HIR_ID, false);
        for item in tcx.hir_free_items().map(|id| tcx.hir_item(id)) {
            let local = item.owner_id.def_id;
            let id = local.to_def_id();
            let input = self.inputs.contains(&local);
            let output = self.outputs.contains(&local);
            let hir = item.hir_id();
            if !input && !output && !self.parameters.contains(&local) {
                if !item.span.from_expansion() {
                    exceptions(tcx, hir, false);
                }
                continue;
            }
            let module = path(tcx, tcx.parent(id));
            if feature(&module).is_some() && !module.ends_with("::http::model") {
                tcx.emit_node_span_lint(HTTP_MODEL_LOCATION, hir, tcx.def_span(id), DiagDecorator(|diag| {
                    diag.primary_message(format!("HTTP payload `{}` is defined outside its model module", tcx.item_name(id)));
                    diag.help("move the payload to `http/model.rs` or reuse a shared projection from `model/mod.rs`");
                }));
            }
            let adt = tcx.adt_def(id);
            let object =
                adt.variants().iter().any(|v| v.ctor.is_none()) || flag(tcx, hir, "serde", "tag");
            let open = input
                && object
                && !flag(tcx, hir, "serde", "transparent")
                && !flag(tcx, hir, "serde", "deny_unknown_fields");
            exceptions(tcx, hir, open);
            if open {
                tcx.emit_node_span_lint(HTTP_UNKNOWN_FIELDS, hir, tcx.def_span(id), DiagDecorator(|diag| {
                    diag.primary_message(format!("JSON request `{}` does not reject unknown fields", tcx.item_name(id)));
                    diag.help("add `#[serde(deny_unknown_fields)]`; for an intentionally open protocol or custom deserializer verify behavior and document a type-level exception with a reason");
                }));
            }
            if output
                && adt.is_enum()
                && flag(tcx, hir, "serde", "untagged")
                && adt
                    .variants()
                    .iter()
                    .filter(|v| {
                        let hir = tcx.local_def_id_to_hir_id(v.def_id.expect_local());
                        if !(Role::Output { proven: false }).reachable(tcx, hir) {
                            return false;
                        }
                        if v.ctor.is_none() {
                            return true;
                        }
                        let [field] = v.fields.raw.as_slice() else {
                            return false;
                        };
                        let ty = tcx
                            .type_of(field.did)
                            .instantiate_identity()
                            .skip_norm_wip();
                        ty.ty_adt_def().is_some_and(|d| {
                            d.is_struct()
                                && d.non_enum_variant().ctor.is_none()
                                && d.did().as_local().is_some_and(|id| {
                                    self.derived.contains(&id)
                                        && !flag(
                                            tcx,
                                            tcx.local_def_id_to_hir_id(id),
                                            "serde",
                                            "transparent",
                                        )
                                })
                        })
                    })
                    .count()
                    >= 2
            {
                tcx.emit_node_span_lint(HTTP_UNTAGGED_OUTCOME, hir, tcx.def_span(id), DiagDecorator(|diag| {
                    diag.primary_message("untagged response variants have competing object shapes");
                    diag.help("give clients a discriminator, for example `#[serde(tag = \"action\", rename_all = \"snake_case\")]`");
                }));
            }
            for variant in adt.variants() {
                let vh = tcx.local_def_id_to_hir_id(variant.def_id.expect_local());
                let response = Role::Output { proven: true };
                let serialized = self.serialized.contains(&local) && response.reachable(tcx, vh);
                for field in &variant.fields {
                    let fh = tcx.local_def_id_to_hir_id(field.did.expect_local());
                    let password = option(tcx, fh, "schema", "format", Some("Password"));
                    let write_only = flag(tcx, fh, "schema", "write_only")
                        && !option(tcx, fh, "schema", "write_only", Some("false"));
                    let receives =
                        input && Role::Input.reachable(tcx, vh) && Role::Input.reachable(tcx, fh);
                    if (write_only || (receives && password))
                        && serialized
                        && response.reachable(tcx, fh)
                    {
                        tcx.emit_node_span_lint(HTTP_WRITE_ONLY_INPUT, fh, tcx.def_span(field.did), DiagDecorator(|diag| {
                            diag.primary_message("derived response serialization exposes an input-only field");
                            diag.help("omit this field from the resource or use `#[serde(skip_serializing)]`; `write_only` does not change serialization");
                        }));
                    }
                    if receives && password && !write_only {
                        tcx.emit_node_span_lint(
                            HTTP_WRITE_ONLY_INPUT,
                            fh,
                            tcx.def_span(field.did),
                            DiagDecorator(|diag| {
                                diag.primary_message(
                                    "password input is not marked write-only in its schema",
                                );
                                diag.help(
                                    "add `write_only` to the field's `#[schema(...)]` declaration",
                                );
                            }),
                        );
                    }
                }
            }
        }
    }
}

impl Role {
    fn reachable(self, tcx: TyCtxt<'_>, hir: HirId) -> bool {
        let excluded: &[&str] = match self {
            Self::Input => &["skip", "skip_deserializing", "with", "deserialize_with"],
            Self::Output { .. } => &[
                "skip",
                "skip_serializing",
                "skip_serializing_if",
                "with",
                "serialize_with",
            ],
        };
        !excluded.iter().any(|key| flag(tcx, hir, "serde", key))
    }
}

// Read top-level derive-helper tokens; neither comments nor values inside
// other options (e.g. a description) can grant a serde/schema capability.
fn option(tcx: TyCtxt<'_>, hir: HirId, attr: &str, key: &str, value: Option<&str>) -> bool {
    tcx.hir_attrs(hir).iter().any(|a| {
        let Attribute::DeriveHelper(item) = a else {
            return false;
        };
        if item.path.segments.len() != 1 || item.path.segments[0].as_str() != attr {
            return false;
        }
        let AttrArgs::Delimited(args) = &item.args else {
            return false;
        };
        let tokens: Vec<_> = args.tokens.iter().collect();
        tokens
            .split(|tree| matches!(tree, TokenTree::Token(t, _) if t.kind == TokenKind::Comma))
            .any(|group| {
                let Some(TokenTree::Token(first, _)) = group.first() else {
                    return false;
                };
                if !matches!(first.kind, TokenKind::Ident(name, _) if name.as_str() == key) {
                    return false;
                }
                let Some(value) = value else { return true };
                let [_, TokenTree::Token(eq, _), TokenTree::Token(t, _)] = group else {
                    return false;
                };
                eq.kind == TokenKind::Eq
                    && matches!(t.kind, TokenKind::Ident(name, _) if name.as_str() == value)
            })
    })
}

fn flag(tcx: TyCtxt<'_>, hir: HirId, attr: &str, key: &str) -> bool {
    option(tcx, hir, attr, key, None)
}

// Emit invalid exception diagnostics independently of the level being suppressed.
fn exceptions(tcx: TyCtxt<'_>, hir: HirId, needed: bool) {
    let mut used = false;
    for attr in tcx.hir_attrs(hir) {
        let Attribute::Parsed(AttributeKind::LintCheck(checks)) = attr else {
            continue;
        };
        for check in checks {
            if matches!(check.kind, LintCheckKind::Allow | LintCheckKind::Expect)
                && check.lint_name_normalized.to_string() == "foli::http_unknown_fields"
            {
                if used || !needed || !check.reason.is_some_and(|r| !r.as_str().trim().is_empty()) {
                    tcx.dcx().struct_span_err(check.attr_span, "invalid or unused `foli::http_unknown_fields` exception")
                        .with_help("allow this only on an open JSON input type, with a nonblank protocol reason").emit();
                }
                used = true;
            }
        }
    }
}
