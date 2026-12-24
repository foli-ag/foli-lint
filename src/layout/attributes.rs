//! Inspect authored attributes, not inherited lint levels. Only parse built-in
//! lint attributes and cfg_attr; unrelated macro arguments are opaque.
use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{Attribute, Expr, Lit, Meta, spanned::Spanned};

pub(crate) struct Suppression {
    pub(crate) rule: String,
    pub(crate) span: Span,
    pub(crate) invalid: Option<&'static str>,
}

impl Suppression {
    pub(crate) fn read(attribute: &Attribute) -> Vec<Self> {
        let mut result = Vec::new();
        Self::collect(&attribute.meta, true, &mut result);
        result
    }

    fn collect(meta: &Meta, guarded: bool, result: &mut Vec<Self>) {
        let Meta::List(list) = meta else { return };
        let cfg = list.path.is_ident("cfg_attr");
        if !cfg && !list.path.is_ident("allow") && !list.path.is_ident("expect") {
            return;
        }
        // Recover other arguments even if (for example) `reason =` is malformed.
        let mut tokens = TokenStream::new();
        let mut args = Vec::new();
        for tree in list.tokens.clone() {
            if matches!(&tree, TokenTree::Punct(p) if p.as_char() == ',') {
                args.push(syn::parse2::<Meta>(std::mem::take(&mut tokens)).ok());
            } else {
                tokens.extend([tree]);
            }
        }
        if !tokens.is_empty() {
            args.push(syn::parse2::<Meta>(tokens).ok());
        }
        if cfg {
            let mut args = args.iter();
            let enabled =
                matches!(args.next(), Some(Some(Meta::Path(p))) if p.is_ident("foli_lint"));
            for attr in args.flatten() {
                Self::collect(attr, guarded && enabled, result);
            }
            return;
        }
        let reason = matches!(args.last(), Some(Some(Meta::NameValue(value))) if value.path.is_ident("reason")
            && matches!(&value.value, Expr::Lit(expr) if matches!(&expr.lit, Lit::Str(text) if !text.value().trim().is_empty())));
        let invalid = if !list.path.is_ident("allow") {
            Some("use allow, not expect, for a workflow exception")
        } else if !guarded {
            Some("use the exact cfg_attr(foli_lint, allow(...)) guard")
        } else if !reason
            || args
                .iter()
                .rev()
                .skip(1)
                .any(|arg| !matches!(arg, Some(Meta::Path(_))))
        {
            Some("end the allow list with one nonblank reason string")
        } else {
            None
        };
        for arg in args.iter().flatten() {
            let path = arg.path();
            if path.leading_colon.is_none()
                && path.segments.len() == 2
                && path.segments[0].ident == "foli"
            {
                result.push(Self {
                    rule: path.segments[1].ident.to_string(),
                    span: path.span(),
                    invalid,
                });
            }
        }
    }
}
