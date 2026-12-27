//! AST-backed Rust API ergonomics and contract rules (beyond `rust_idioms`):
//! `RUST_PROCESS_EXIT_IN_LIB`, `RUST_PUB_REF_OWNED_PARAM`, `RUST_PUBLIC_STRING_ERROR`,
//! `RUST_BUILDER_WITH_PREFIX`, `RUST_CATCH_UNWIND_IN_LIB`, `RUST_SILENT_RESULT_OK`,
//! and `RUST_PUBLIC_RESULT_NO_ERRORS_DOC`.

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ExprCall, ExprMethodCall, File, FnArg, GenericArgument, ImplItemFn, ItemFn,
    ItemImpl, ItemMacro, ItemTrait, Lit, Macro, Meta, PathArguments, ReturnType, Signature, Stmt,
    TraitItemFn, Type,
};
use unsloppy_policy::reason::validate_reason;
use unsloppy_scan::rules::extract_reason_attr;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use super::common::{ApiVisibility, TargetKind, line_is_in_test, push_ast_finding, unwrap_paren};
use super::macro_descent::{BoundedMacroVisitor, visit_bounded_macro, visit_item_macro_body};
use crate::strip::StrippedLine;

/// Evaluates Rust API Guidelines (R1–R50 delta) AST rules on a parsed `syn::File` for production code.
pub(crate) fn collect_api_guidelines_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    ast_file: &File,
    target_kind: TargetKind,
    findings: &mut Vec<Finding>,
) {
    if !file.scope.is_production_code() {
        return;
    }
    let mut visitor = ApiGuidelinesVisitor {
        file,
        raw_lines,
        stripped,
        target_kind,
        trait_vis: ApiVisibility::NonPublic,
        trait_impl_depth: 0,
        builder_impl_depth: 0,
        expected_disallowed_depth: 0,
        macro_depth: 0,
        findings,
    };
    visit::visit_file(&mut visitor, ast_file);
}

struct ApiGuidelinesVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    target_kind: TargetKind,
    trait_vis: ApiVisibility,
    trait_impl_depth: usize,
    builder_impl_depth: usize,
    expected_disallowed_depth: usize,
    macro_depth: u8,
    findings: &'a mut Vec<Finding>,
}

impl ApiGuidelinesVisitor<'_> {
    fn in_test_line(&self, line_no: usize) -> bool {
        line_is_in_test(self.stripped, line_no)
    }

    fn push_rule(&mut self, rule_id: &str, line_no: usize) {
        push_ast_finding(
            self.findings,
            self.file,
            self.raw_lines,
            self.stripped,
            rule_id,
            line_no,
        );
    }

    fn check_pub_fn(&mut self, attrs: &[Attribute], sig: &Signature, api_vis: ApiVisibility) {
        let line_no = sig.span().start().line;
        if self.in_test_line(line_no)
            || api_vis != ApiVisibility::Public
            || self.target_kind != TargetKind::Library
            || self.trait_impl_depth > 0
        {
            return;
        }
        if sig_has_pub_ref_owned_param(sig) {
            self.push_rule("RUST_PUB_REF_OWNED_PARAM", line_no);
        }
        if sig_returns_string_error(sig) {
            self.push_rule("RUST_PUBLIC_STRING_ERROR", line_no);
        }
        if self.builder_impl_depth > 0 && sig.ident.to_string().starts_with("with_") {
            self.push_rule("RUST_BUILDER_WITH_PREFIX", line_no);
        }
        if sig_returns_result(sig) && !has_doc_section(attrs, "errors") {
            self.push_rule("RUST_PUBLIC_RESULT_NO_ERRORS_DOC", line_no);
        }
    }
}

impl BoundedMacroVisitor for ApiGuidelinesVisitor<'_> {
    fn macro_depth_mut(&mut self) -> &mut u8 {
        &mut self.macro_depth
    }
}

impl<'ast> Visit<'ast> for ApiGuidelinesVisitor<'_> {
    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let prev = self.trait_vis;
        self.trait_vis = ApiVisibility::from_syn(&node.vis);
        visit::visit_item_trait(self, node);
        self.trait_vis = prev;
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let is_trait_impl = node.trait_.is_some();
        let is_builder = !is_trait_impl && type_is_builder(&node.self_ty);
        if is_trait_impl {
            self.trait_impl_depth += 1;
        }
        if is_builder {
            self.builder_impl_depth += 1;
        }
        visit::visit_item_impl(self, node);
        if is_builder {
            self.builder_impl_depth -= 1;
        }
        if is_trait_impl {
            self.trait_impl_depth -= 1;
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_pub_fn(&node.attrs, &node.sig, ApiVisibility::from_syn(&node.vis));
        let expected = has_justified_expect_disallowed(&node.attrs);
        if expected {
            self.expected_disallowed_depth += 1;
        }
        visit::visit_item_fn(self, node);
        if expected {
            self.expected_disallowed_depth -= 1;
        }
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check_pub_fn(&node.attrs, &node.sig, ApiVisibility::from_syn(&node.vis));
        let expected = has_justified_expect_disallowed(&node.attrs);
        if expected {
            self.expected_disallowed_depth += 1;
        }
        visit::visit_impl_item_fn(self, node);
        if expected {
            self.expected_disallowed_depth -= 1;
        }
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.check_pub_fn(&node.attrs, &node.sig, self.trait_vis);
        visit::visit_trait_item_fn(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if self.target_kind == TargetKind::Library {
            let line_no = node.span().start().line;
            if is_process_exit_call(&node.func) {
                self.push_rule("RUST_PROCESS_EXIT_IN_LIB", line_no);
            } else if is_catch_unwind_call(&node.func) && self.expected_disallowed_depth == 0 {
                self.push_rule("RUST_CATCH_UNWIND_IN_LIB", line_no);
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_stmt(&mut self, node: &'ast Stmt) {
        if let Stmt::Expr(expr, Some(_semi)) = node
            && let Some(mc) = trailing_ok_method_call(expr)
        {
            self.push_rule("RUST_SILENT_RESULT_OK", mc.method.span().start().line);
        }
        visit::visit_stmt(self, node);
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        visit_item_macro_body(self, node);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit_bounded_macro(self, mac);
    }
}

fn has_justified_expect_disallowed(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("expect") {
            return false;
        }
        let Meta::List(list) = &attr.meta else {
            return false;
        };
        let text = list.tokens.to_string();
        text.contains("disallowed_methods")
            && extract_reason_attr(&text).is_some_and(|r| validate_reason(&r).is_ok())
    })
}

fn type_is_builder(ty: &Type) -> bool {
    let Type::Path(tp) = unwrap_paren(ty) else {
        return false;
    };
    tp.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident.to_string().ends_with("Builder"))
}

fn sig_has_pub_ref_owned_param(sig: &Signature) -> bool {
    sig.inputs.iter().any(|arg| match arg {
        FnArg::Typed(pt) => type_is_immutable_ref_owned(&pt.ty),
        FnArg::Receiver(_) => false,
    })
}

fn type_is_immutable_ref_owned(ty: &Type) -> bool {
    let Type::Reference(r) = unwrap_paren(ty) else {
        return false;
    };
    if r.mutability.is_some() {
        return false;
    }
    let Type::Path(tp) = unwrap_paren(&r.elem) else {
        return false;
    };
    let Some(last) = tp.path.segments.last() else {
        return false;
    };
    let name = last.ident.to_string();
    matches!(name.as_str(), "String" | "Vec" | "PathBuf" | "Box")
}

fn sig_returns_result(sig: &Signature) -> bool {
    let ReturnType::Type(_, ty) = &sig.output else {
        return false;
    };
    let Type::Path(tp) = unwrap_paren(ty) else {
        return false;
    };
    tp.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident == "Result")
}

fn sig_returns_string_error(sig: &Signature) -> bool {
    let ReturnType::Type(_, ty) = &sig.output else {
        return false;
    };
    let Type::Path(tp) = unwrap_paren(ty) else {
        return false;
    };
    let Some(last) = tp.path.segments.last() else {
        return false;
    };
    if last.ident != "Result" {
        return false;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    let type_args: Vec<&Type> = args
        .args
        .iter()
        .filter_map(|a| match a {
            GenericArgument::Type(t) => Some(t),
            _ => None,
        })
        .collect();
    if type_args.len() != 2 {
        return false;
    }
    let Type::Path(ep) = unwrap_paren(type_args[1]) else {
        return false;
    };
    ep.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident == "String" && matches!(seg.arguments, PathArguments::None))
}

fn has_doc_section(attrs: &[Attribute], section_name: &str) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let Meta::NameValue(nv) = &attr.meta
            && let Expr::Lit(expr_lit) = &nv.value
            && let Lit::Str(lit_str) = &expr_lit.lit
        {
            for line in lit_str.value().lines() {
                let trimmed = line.trim();
                if trimmed.starts_with('#') {
                    let heading = trimmed.trim_start_matches('#').trim();
                    if heading.eq_ignore_ascii_case(section_name) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn is_process_exit_call(func: &Expr) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segs.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["process", "exit"] | ["std", "process", "exit"]
    )
}

fn is_catch_unwind_call(func: &Expr) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    ep.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident == "catch_unwind")
}

fn trailing_ok_method_call(expr: &Expr) -> Option<&ExprMethodCall> {
    match expr {
        Expr::MethodCall(mc) if mc.method == "ok" && mc.args.is_empty() => Some(mc),
        Expr::Paren(p) => trailing_ok_method_call(&p.expr),
        _ => None,
    }
}
