//! AST-backed signature rule (`RUST_BOX_DYN_ERROR_API`) with transparent lexical fallback when parsing fails.

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    File, GenericArgument, ImplItemFn, ItemFn, ItemImpl, ItemMacro, ItemTrait, Macro,
    PathArguments, ReturnType, Signature, TraitItemFn, Type, TypeParamBound,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use super::common::{ApiVisibility, line_is_in_test};
use super::macro_descent::{BoundedMacroVisitor, visit_bounded_macro, visit_item_macro_body};
use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImplKind {
    NoneOrInherent,
    TraitImpl,
}

/// Evaluates signature-level rules on a parsed `syn::File` AST for production code.
pub(crate) fn collect_ast_signature_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    ast_file: &File,
    findings: &mut Vec<Finding>,
) {
    if !file.scope.is_production_code() {
        return;
    }
    let mut visitor = SignatureVisitor {
        file,
        raw_lines,
        stripped,
        trait_vis: ApiVisibility::NonPublic,
        impl_kind: ImplKind::NoneOrInherent,
        macro_depth: 0,
        findings,
    };
    visit::visit_file(&mut visitor, ast_file);
}

struct SignatureVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    trait_vis: ApiVisibility,
    impl_kind: ImplKind,
    macro_depth: u8,
    findings: &'a mut Vec<Finding>,
}

impl SignatureVisitor<'_> {
    fn check_sig(&mut self, sig: &Signature, api_vis: ApiVisibility) {
        let line_no = sig.span().start().line;
        if line_is_in_test(self.stripped, line_no) {
            return;
        }
        let raw_line = self
            .raw_lines
            .get(line_no.saturating_sub(1))
            .copied()
            .unwrap_or("")
            .trim();

        if api_vis == ApiVisibility::Public && sig_returns_box_dyn_error(sig) {
            self.findings.push(make_finding(
                "RUST_BOX_DYN_ERROR_API",
                self.file,
                line_no,
                raw_line,
            ));
        }
    }
}

impl BoundedMacroVisitor for SignatureVisitor<'_> {
    fn macro_depth_mut(&mut self) -> &mut u8 {
        &mut self.macro_depth
    }
}

impl<'ast> Visit<'ast> for SignatureVisitor<'_> {
    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let prev = self.trait_vis;
        self.trait_vis = ApiVisibility::from_syn(&node.vis);
        visit::visit_item_trait(self, node);
        self.trait_vis = prev;
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let prev = self.impl_kind;
        if node.trait_.is_some() {
            self.impl_kind = ImplKind::TraitImpl;
        }
        visit::visit_item_impl(self, node);
        self.impl_kind = prev;
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_sig(&node.sig, ApiVisibility::from_syn(&node.vis));
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check_sig(&node.sig, ApiVisibility::from_syn(&node.vis));
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.check_sig(&node.sig, self.trait_vis);
        visit::visit_trait_item_fn(self, node);
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        visit_item_macro_body(self, node);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit_bounded_macro(self, mac);
    }
}

fn unwrap_type_wrappers(mut ty: &Type) -> &Type {
    loop {
        match ty {
            Type::Paren(p) => ty = &p.elem,
            _ => return ty,
        }
    }
}

fn sig_returns_box_dyn_error(sig: &Signature) -> bool {
    let ReturnType::Type(_, ret_ty) = &sig.output else {
        return false;
    };
    type_contains_box_dyn_error(ret_ty)
}

fn type_contains_box_dyn_error(ty: &Type) -> bool {
    match unwrap_type_wrappers(ty) {
        Type::Path(tp) => {
            if let Some(last) = tp.path.segments.last()
                && last.ident == "Box"
                && let PathArguments::AngleBracketed(args) = &last.arguments
                && args.args.iter().any(|arg| match arg {
                    GenericArgument::Type(inner) => is_dyn_error_trait_object(inner),
                    _ => false,
                })
            {
                return true;
            }
            tp.path.segments.iter().any(|seg| match &seg.arguments {
                PathArguments::AngleBracketed(args) => args.args.iter().any(|arg| match arg {
                    GenericArgument::Type(inner) => type_contains_box_dyn_error(inner),
                    _ => false,
                }),
                PathArguments::Parenthesized(_) | PathArguments::None => false,
            })
        }
        Type::Tuple(t) => t.elems.iter().any(type_contains_box_dyn_error),
        Type::Reference(r) => type_contains_box_dyn_error(&r.elem),
        Type::Slice(s) => type_contains_box_dyn_error(&s.elem),
        Type::Array(a) => type_contains_box_dyn_error(&a.elem),
        _ => false,
    }
}

fn is_dyn_error_trait_object(ty: &Type) -> bool {
    let Type::TraitObject(to) = unwrap_type_wrappers(ty) else {
        return false;
    };
    to.bounds.iter().any(|bound| match bound {
        TypeParamBound::Trait(tb) => tb
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "Error"),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::regions::strip_rust_with_parsed_ast;
    use unsloppy_scan::walker::new_scanned_file;
    use unsloppy_schema::types::{FileScope, Lang};

    fn test_file(src: &str) -> Vec<Finding> {
        let file = new_scanned_file(
            "src/lib.rs".to_string(),
            "src/lib.rs".into(),
            Lang::Rust,
            FileScope::Production,
        );
        let raw_lines: Vec<&str> = src.lines().collect();
        let parsed = syn::parse_file(src).expect("parse Rust file AST");
        let stripped = strip_rust_with_parsed_ast(src, Some(&parsed));
        let mut findings = Vec::new();
        collect_ast_signature_findings(&file, &raw_lines, &stripped, &parsed, &mut findings);
        findings
    }

    #[test]
    fn detects_multiline_signatures_at_signature_start_line() {
        let src = "\
pub fn process<T>(
    a: i32,
    b: u32,
    c: u64,
    d: &str,
    e: &[u8],
    name: &String,
    verbose:
        bool,
    extra: Option<T>,
    flag: &mut Vec<u8>,
) -> std::result::Result<
    Vec<T>,
    Box<dyn std::error::Error + Send + Sync>,
>
where
    T: Clone,
{
    let _ = (a, b, c, d, e, name, verbose, extra, flag);
    Ok(Vec::new())
}

fn private_helper() -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

#[cfg(test)]
mod tests {
    pub fn ignored_in_test(s: &String, b: bool) -> Result<(), Box<dyn std::error::Error>> {
        let _ = (s, b);
        Ok(())
    }
}
";
        assert!(syn::parse_file(src).is_ok());
        let findings = test_file(src);
        let ids_and_lines: Vec<(&str, usize)> = findings
            .iter()
            .map(|f| (f.rule_id.as_str(), f.line))
            .collect();
        assert_eq!(ids_and_lines, vec![("RUST_BOX_DYN_ERROR_API", 1)]);
    }

    #[test]
    fn covers_borrowed_owned_variants_trait_impl_paren_and_compound_error_returns() {
        let src = "\
pub fn vec_ref(v: &Vec<u8>) {}
pub fn box_ref(b: &Box<str>) {}
pub fn paren_bool(f: (bool)) {}
pub fn clean_alias_and_opt(v: &Vec, o: &Option<i32>) -> Box<dyn std::fmt::Display> { todo!() }
pub fn tup() -> (i32, Box<dyn std::error::Error>) { todo!() }
pub fn ref_err() -> &'static Box<dyn std::error::Error> { todo!() }
pub fn slice_err() -> &'static [Box<dyn std::error::Error>] { todo!() }
pub fn arr_err() -> [Box<dyn std::error::Error>; 1] { todo!() }
pub trait PubApi { fn api_m(&self, b: bool) -> Box<dyn std::error::Error>; }
trait PrivApi { fn priv_m(&self) -> Box<dyn std::error::Error>; }
impl PubApi for () { fn api_m(&self, b: bool) -> Box<dyn std::error::Error> { todo!() } }
impl From<&String> for () { fn from(_: &String) -> Self {} }
";
        assert!(syn::parse_file(src).is_ok());
        let findings = test_file(src);
        let summary: Vec<(&str, usize)> = findings
            .iter()
            .map(|f| (f.rule_id.as_str(), f.line))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("RUST_BOX_DYN_ERROR_API", 5),
                ("RUST_BOX_DYN_ERROR_API", 6),
                ("RUST_BOX_DYN_ERROR_API", 7),
                ("RUST_BOX_DYN_ERROR_API", 8),
                ("RUST_BOX_DYN_ERROR_API", 9),
            ]
        );
    }

    #[test]
    fn descends_into_cfg_if_prod_branches_and_skips_cfg_test_branch() {
        let src = "\
cfg_if::cfg_if! {
    if #[cfg(unix)] {
        pub fn unix_api() -> Result<(), Box<dyn std::error::Error>> { Ok(()) }
    } else if #[cfg(test)] {
        pub fn test_only_api() -> Result<(), Box<dyn std::error::Error>> { Ok(()) }
    } else {
        pub fn clean_fallback(s: &str) {}
    }
}
macro_rules! ignore_def { () => { pub fn mac_api() -> Result<(), Box<dyn std::error::Error>> { Ok(()) } } }
";
        let findings = test_file(src);
        let summary: Vec<(&str, usize)> = findings
            .iter()
            .map(|f| (f.rule_id.as_str(), f.line))
            .collect();
        assert_eq!(summary, vec![("RUST_BOX_DYN_ERROR_API", 3)]);

        let siblings = "m1!(fn a() {});\nm2!(fn b() {});\nm3!(fn c() {});\nm4!(fn d() {});\ncfg_if::cfg_if! { if #[cfg(unix)] { pub fn fifth() -> Result<(), Box<dyn std::error::Error>> { Ok(()) } } }\n";
        let sib_hits = test_file(siblings);
        assert_eq!(sib_hits.len(), 1);
        assert_eq!(sib_hits[0].rule_id, "RUST_BOX_DYN_ERROR_API");
        assert_eq!(sib_hits[0].line, 5);
    }
}
