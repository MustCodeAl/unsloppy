//! Lightweight `syn` AST context helper for [`super::fixes`] code-action generation.

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{ImplItemFn, ItemFn, ReturnType, Type};

#[derive(Debug, Default)]
pub(crate) struct RustAstFixContext {
    fallible_fn_spans: Vec<(usize, usize)>,
    arc_names: Vec<String>,
    rc_names: Vec<String>,
}

impl RustAstFixContext {
    pub(crate) fn parse(source: &str) -> Self {
        let Ok(file) = syn::parse_file(source) else {
            return Self::default();
        };
        let mut visitor = Self::default();
        visitor.visit_file(&file);
        visitor
    }

    pub(crate) fn returns_fallible_at(&self, line: usize) -> bool {
        self.fallible_fn_spans
            .iter()
            .any(|&(start, end)| line >= start && line <= end)
    }

    pub(crate) fn ref_ptr_kind(&self, receiver: &str) -> Option<&'static str> {
        let tail = receiver.rsplit('.').next().unwrap_or(receiver);
        if self.arc_names.iter().any(|n| n == tail) {
            Some("Arc")
        } else if self.rc_names.iter().any(|n| n == tail) {
            Some("Rc")
        } else {
            None
        }
    }

    fn record_fn_span(&mut self, output: &ReturnType, span: proc_macro2::Span) {
        if return_type_is_fallible(output) {
            self.fallible_fn_spans
                .push((span.start().line, span.end().line));
        }
    }
}

impl<'ast> Visit<'ast> for RustAstFixContext {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.record_fn_span(&node.sig.output, node.span());
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.record_fn_span(&node.sig.output, node.span());
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        let pat_str = match &node.pat {
            syn::Pat::Ident(id) => Some(id.ident.to_string()),
            syn::Pat::Type(pt) => match pt.pat.as_ref() {
                syn::Pat::Ident(id) => Some(id.ident.to_string()),
                _ => None,
            },
            _ => None,
        };
        if let Some(name) = pat_str {
            let mut is_arc = false;
            let mut is_rc = false;
            if let syn::Pat::Type(pt) = &node.pat {
                let ty_str = quote_type_name(&pt.ty);
                is_arc |= ty_str == "Arc";
                is_rc |= ty_str == "Rc";
            }
            if let Some(init) = &node.init
                && let syn::Expr::Call(call) = init.expr.as_ref()
                && let syn::Expr::Path(path) = call.func.as_ref()
            {
                let segs: Vec<String> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                is_arc |= segs.iter().any(|s| s == "Arc");
                is_rc |= segs.iter().any(|s| s == "Rc");
            }
            if is_arc {
                self.arc_names.push(name);
            } else if is_rc {
                self.rc_names.push(name);
            }
        }
        visit::visit_local(self, node);
    }
}

fn return_type_is_fallible(ret: &ReturnType) -> bool {
    let ReturnType::Type(_, ty) = ret else {
        return false;
    };
    matches!(quote_type_name(ty).as_str(), "Result" | "Option")
}

fn quote_type_name(ty: &Type) -> String {
    match ty {
        Type::Path(tp) => tp
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}
