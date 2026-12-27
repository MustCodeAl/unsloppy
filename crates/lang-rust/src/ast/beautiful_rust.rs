//! Native AST-backed BeautifulRust D0 rules not covered by default Clippy, `deslop-please`,
//! or `cargo-deslopfy`:
//! - `RUST_DERIVABLE_STRUCT_BOUNDS`: derivable trait bounds on `struct`/`enum` type params
//! - `RUST_CUSTOM_ORD_DERIVED_EQ`: `#[derive(PartialEq|Hash)]` paired with manual `impl Ord|PartialOrd`
//! - `RUST_PUBLIC_MISSING_DEBUG`: `pub struct`/`pub enum` in library without `Debug`
//! - `RUST_ERROR_ENUM_NO_ERROR_IMPL`: `pub enum *Error` in library without `Error`/`Display`
//! - `RUST_DOC_EXAMPLE_UNWRAP`: rustdoc fenced code example calling `.unwrap()` instead of `?`
//! - `RUST_PUB_STD_INTO_IMPL`: manual `impl Into<T>`/`TryInto<T>` instead of `From`/`TryFrom`
//! - `RUST_AD_HOC_FROM_STR`: public inherent `pub fn from_str(&str)` instead of `std::str::FromStr`
//! - `RUST_DROP_BLOCKING`: `impl Drop` calling blocking I/O, `Command`, or `thread::sleep`
//! - `RUST_SENSITIVE_FIELD_DEBUG`: `#[derive(Debug)]` on a struct containing credential/secret fields
//! - `RUST_ENV_MUTATION_IN_PROD`: `std::env::set_var`/`remove_var` in production code
//! - `RUST_PUB_REF_OPTION_PARAM`: public library `fn` accepting `&Option<T>` instead of `Option<&T>`
//! - `RUST_MISMATCHED_SMART_PTR`: `Arc<RefCell<T>>`/`Arc<Cell<T>>`/`Rc<Mutex<T>>`/`Rc<RwLock<T>>`

mod predicates;

use std::collections::{BTreeMap, BTreeSet};

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprCall, ExprMethodCall, Fields, File, Generics, ImplItemFn, Item, ItemEnum,
    ItemFn, ItemImpl, ItemStatic, ItemStruct, ItemTrait, ItemType, Signature, TraitItemFn,
    Visibility,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use self::predicates::{
    StdImports, collect_derives, first_param_is_str_ref, generics_have_derivable_bounds,
    has_doc_hidden, is_blocking_drop_call, is_env_mutation_call, is_std_into_trait_path,
    scan_doc_example_unwraps, self_type_ident, sig_has_mismatched_smart_ptr,
    sig_has_ref_option_param, struct_has_unredacted_sensitive_field, type_has_mismatched_smart_ptr,
};
use super::common::{
    ApiVisibility, TargetKind, has_expect_attr, has_test_attr, item_attrs, push_ast_finding,
};
use crate::strip::StrippedLine;

/// Evaluates native BeautifulRust D0 rules on a parsed `syn::File` and its raw rustdoc lines.
pub(crate) fn collect_beautiful_rust_findings(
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

    let mut index = FileTypeIndex::new(target_kind, StdImports::from_stripped(stripped));
    visit::visit_file(&mut index, ast_file);

    let mut emit = |rule_id: &str, line_no: usize| {
        push_ast_finding(findings, file, raw_lines, stripped, rule_id, line_no);
    };
    index.emit_findings(target_kind, &mut emit);
    if target_kind == TargetKind::Library {
        scan_doc_example_unwraps(file, raw_lines, stripped, findings);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TypeKind {
    Struct,
    Enum,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemExposure {
    Private,
    PublicHidden,
    PublicVisible,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DerivableBounds {
    Absent,
    Present,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LintSuppression {
    None,
    Active,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocVisibility {
    Visible,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DebugDerive {
    Absent,
    Derived,
}

struct TypeDeclInfo {
    line: usize,
    kind: TypeKind,
    exposure: ItemExposure,
    derivable_bounds: DerivableBounds,
    suppressed: LintSuppression,
    derives: BTreeSet<String>,
}

struct FileTypeIndex {
    target_kind: TargetKind,
    std_imports: StdImports,
    types: BTreeMap<String, TypeDeclInfo>,
    manual_debug_types: BTreeSet<String>,
    manual_ord_types: BTreeSet<String>,
    manual_eq_types: BTreeSet<String>,
    manual_hash_types: BTreeSet<String>,
    manual_error_types: BTreeSet<String>,
    manual_display_types: BTreeSet<String>,
    into_impl_lines: BTreeSet<usize>,
    ad_hoc_from_str_lines: BTreeSet<usize>,
    drop_blocking_lines: BTreeSet<usize>,
    sensitive_debug_lines: BTreeSet<usize>,
    env_mutation_lines: BTreeSet<usize>,
    ref_option_param_lines: BTreeSet<usize>,
    mismatched_ptr_lines: BTreeSet<usize>,
    trait_vis: ApiVisibility,
    trait_doc: DocVisibility,
    trait_impl_depth: usize,
    in_drop_impl: usize,
    expect_depth: usize,
}

impl FileTypeIndex {
    fn emit_findings(self, target_kind: TargetKind, emit: &mut impl FnMut(&str, usize)) {
        for (name, info) in &self.types {
            if info.suppressed == LintSuppression::Active {
                continue;
            }
            if info.derivable_bounds == DerivableBounds::Present {
                emit("RUST_DERIVABLE_STRUCT_BOUNDS", info.line);
            }
            let derives_partial_eq = info.derives.contains("PartialEq");
            let derives_hash = info.derives.contains("Hash");
            if (derives_partial_eq || derives_hash)
                && self.manual_ord_types.contains(name)
                && !(self.manual_eq_types.contains(name)
                    && (!derives_hash || self.manual_hash_types.contains(name)))
            {
                emit("RUST_CUSTOM_ORD_DERIVED_EQ", info.line);
            }
            if target_kind == TargetKind::Library && info.exposure == ItemExposure::PublicVisible {
                if !info.derives.contains("Debug") && !self.manual_debug_types.contains(name) {
                    emit("RUST_PUBLIC_MISSING_DEBUG", info.line);
                }
                if info.kind == TypeKind::Enum
                    && name.ends_with("Error")
                    && !info.derives.contains("Error")
                    && !self.manual_error_types.contains(name)
                    && !self.manual_display_types.contains(name)
                {
                    emit("RUST_ERROR_ENUM_NO_ERROR_IMPL", info.line);
                }
            }
        }
        let always_rules: [(&str, BTreeSet<usize>); 5] = [
            ("RUST_PUB_STD_INTO_IMPL", self.into_impl_lines),
            ("RUST_DROP_BLOCKING", self.drop_blocking_lines),
            ("RUST_SENSITIVE_FIELD_DEBUG", self.sensitive_debug_lines),
            ("RUST_ENV_MUTATION_IN_PROD", self.env_mutation_lines),
            ("RUST_MISMATCHED_SMART_PTR", self.mismatched_ptr_lines),
        ];
        for (rule_id, lines) in always_rules {
            for line in lines {
                emit(rule_id, line);
            }
        }
        if target_kind == TargetKind::Library {
            let lib_rules: [(&str, BTreeSet<usize>); 2] = [
                ("RUST_AD_HOC_FROM_STR", self.ad_hoc_from_str_lines),
                ("RUST_PUB_REF_OPTION_PARAM", self.ref_option_param_lines),
            ];
            for (rule_id, lines) in lib_rules {
                for line in lines {
                    emit(rule_id, line);
                }
            }
        }
    }

    fn new(target_kind: TargetKind, std_imports: StdImports) -> Self {
        Self {
            target_kind,
            std_imports,
            types: BTreeMap::new(),
            manual_debug_types: BTreeSet::new(),
            manual_ord_types: BTreeSet::new(),
            manual_eq_types: BTreeSet::new(),
            manual_hash_types: BTreeSet::new(),
            manual_error_types: BTreeSet::new(),
            manual_display_types: BTreeSet::new(),
            into_impl_lines: BTreeSet::new(),
            ad_hoc_from_str_lines: BTreeSet::new(),
            drop_blocking_lines: BTreeSet::new(),
            sensitive_debug_lines: BTreeSet::new(),
            env_mutation_lines: BTreeSet::new(),
            ref_option_param_lines: BTreeSet::new(),
            mismatched_ptr_lines: BTreeSet::new(),
            trait_vis: ApiVisibility::NonPublic,
            trait_doc: DocVisibility::Visible,
            trait_impl_depth: 0,
            in_drop_impl: 0,
            expect_depth: 0,
        }
    }

    fn is_suppressed(&self, attrs: &[Attribute]) -> bool {
        self.expect_depth > 0 || has_expect_attr(attrs)
    }

    fn record_type(
        &mut self,
        name: String,
        line: usize,
        vis: &Visibility,
        attrs: &[Attribute],
        generics: &Generics,
        kind: TypeKind,
    ) -> DebugDerive {
        let exposure = if !matches!(vis, Visibility::Public(_)) {
            ItemExposure::Private
        } else if has_doc_hidden(attrs) {
            ItemExposure::PublicHidden
        } else {
            ItemExposure::PublicVisible
        };
        let derivable_bounds = if generics_have_derivable_bounds(generics) {
            DerivableBounds::Present
        } else {
            DerivableBounds::Absent
        };
        let suppressed = if self.is_suppressed(attrs) {
            LintSuppression::Active
        } else {
            LintSuppression::None
        };
        let derives = collect_derives(attrs);
        let debug_derive = if derives.contains("Debug") {
            DebugDerive::Derived
        } else {
            DebugDerive::Absent
        };
        let info = TypeDeclInfo {
            line,
            kind,
            exposure,
            derivable_bounds,
            suppressed,
            derives,
        };
        self.types.entry(name).or_insert(info);
        debug_derive
    }

    fn check_fields_for_mismatched_ptr(&mut self, fields: &Fields, suppressed: LintSuppression) {
        if suppressed == LintSuppression::Active {
            return;
        }
        for field in fields {
            if !has_expect_attr(&field.attrs) && type_has_mismatched_smart_ptr(&field.ty) {
                self.mismatched_ptr_lines
                    .insert(field.ty.span().start().line);
            }
        }
    }

    fn check_fn_sig(
        &mut self,
        attrs: &[Attribute],
        sig: &Signature,
        vis: ApiVisibility,
        doc_vis: DocVisibility,
    ) {
        if self.is_suppressed(attrs) {
            return;
        }
        let line = sig.ident.span().start().line;
        if self.target_kind == TargetKind::Library
            && vis == ApiVisibility::Public
            && doc_vis == DocVisibility::Visible
            && !has_doc_hidden(attrs)
            && self.trait_impl_depth == 0
            && sig_has_ref_option_param(sig)
        {
            self.ref_option_param_lines.insert(line);
        }
        if sig_has_mismatched_smart_ptr(sig) {
            self.mismatched_ptr_lines.insert(line);
        }
    }
}

impl<'ast> Visit<'ast> for FileTypeIndex {
    fn visit_item(&mut self, item: &'ast Item) {
        if has_test_attr(item_attrs(item)) {
            return;
        }
        let expected = has_expect_attr(item_attrs(item));
        if expected {
            self.expect_depth += 1;
        }
        visit::visit_item(self, item);
        if expected {
            self.expect_depth -= 1;
        }
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        let line = node.ident.span().start().line;
        let debug_derive = self.record_type(
            node.ident.to_string(),
            line,
            &node.vis,
            &node.attrs,
            &node.generics,
            TypeKind::Struct,
        );
        let suppressed = if self.is_suppressed(&node.attrs) {
            LintSuppression::Active
        } else {
            LintSuppression::None
        };
        if suppressed == LintSuppression::None
            && debug_derive == DebugDerive::Derived
            && struct_has_unredacted_sensitive_field(&node.fields)
        {
            self.sensitive_debug_lines.insert(line);
        }
        self.check_fields_for_mismatched_ptr(&node.fields, suppressed);
        visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast ItemEnum) {
        let _ = self.record_type(
            node.ident.to_string(),
            node.ident.span().start().line,
            &node.vis,
            &node.attrs,
            &node.generics,
            TypeKind::Enum,
        );
        let item_suppressed = self.is_suppressed(&node.attrs);
        for variant in &node.variants {
            let v_suppressed = if item_suppressed || has_expect_attr(&variant.attrs) {
                LintSuppression::Active
            } else {
                LintSuppression::None
            };
            self.check_fields_for_mismatched_ptr(&variant.fields, v_suppressed);
        }
        visit::visit_item_enum(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast ItemType) {
        if !self.is_suppressed(&node.attrs) && type_has_mismatched_smart_ptr(&node.ty) {
            self.mismatched_ptr_lines
                .insert(node.ident.span().start().line);
        }
        visit::visit_item_type(self, node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if !self.is_suppressed(&node.attrs) && type_has_mismatched_smart_ptr(&node.ty) {
            self.mismatched_ptr_lines
                .insert(node.ident.span().start().line);
        }
        visit::visit_item_static(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let prev_vis = self.trait_vis;
        let prev_doc = self.trait_doc;
        self.trait_vis = ApiVisibility::from_syn(&node.vis);
        self.trait_doc = if has_doc_hidden(&node.attrs) {
            DocVisibility::Hidden
        } else {
            DocVisibility::Visible
        };
        visit::visit_item_trait(self, node);
        self.trait_vis = prev_vis;
        self.trait_doc = prev_doc;
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_fn_sig(
            &node.attrs,
            &node.sig,
            ApiVisibility::from_syn(&node.vis),
            DocVisibility::Visible,
        );
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let expected = has_expect_attr(&node.attrs);
        if expected {
            self.expect_depth += 1;
        }
        self.check_fn_sig(
            &node.attrs,
            &node.sig,
            ApiVisibility::from_syn(&node.vis),
            DocVisibility::Visible,
        );
        visit::visit_impl_item_fn(self, node);
        if expected {
            self.expect_depth -= 1;
        }
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let expected = has_expect_attr(&node.attrs);
        if expected {
            self.expect_depth += 1;
        }
        self.check_fn_sig(&node.attrs, &node.sig, self.trait_vis, self.trait_doc);
        visit::visit_trait_item_fn(self, node);
        if expected {
            self.expect_depth -= 1;
        }
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let self_name = self_type_ident(&node.self_ty);
        let is_trait_impl = node.trait_.is_some();
        let mut entered_drop = false;

        if is_trait_impl {
            self.trait_impl_depth += 1;
        }
        if let Some((ref trait_path, _)) = node.trait_ {
            let trait_ident = trait_path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            if let Some(ty_name) = self_name {
                match trait_ident.as_str() {
                    "Debug" => {
                        self.manual_debug_types.insert(ty_name);
                    }
                    "Ord" | "PartialOrd" => {
                        self.manual_ord_types.insert(ty_name);
                    }
                    "PartialEq" | "Eq" => {
                        self.manual_eq_types.insert(ty_name);
                    }
                    "Hash" => {
                        self.manual_hash_types.insert(ty_name);
                    }
                    "Error" => {
                        self.manual_error_types.insert(ty_name);
                    }
                    "Display" => {
                        self.manual_display_types.insert(ty_name);
                    }
                    _ => {}
                }
            }
            if !self.is_suppressed(&node.attrs) && is_std_into_trait_path(trait_path) {
                self.into_impl_lines.insert(trait_path.span().start().line);
            }
            if trait_ident == "Drop" {
                self.in_drop_impl += 1;
                entered_drop = true;
            }
        } else {
            for item in &node.items {
                if let syn::ImplItem::Fn(method) = item
                    && !self.is_suppressed(&method.attrs)
                    && !has_doc_hidden(&method.attrs)
                    && method.sig.constness.is_none()
                    && matches!(method.vis, Visibility::Public(_))
                    && method.sig.ident == "from_str"
                    && method.sig.inputs.len() == 1
                    && first_param_is_str_ref(&method.sig)
                {
                    self.ad_hoc_from_str_lines
                        .insert(method.sig.ident.span().start().line);
                }
            }
        }

        visit::visit_item_impl(self, node);
        if entered_drop {
            self.in_drop_impl -= 1;
        }
        if is_trait_impl {
            self.trait_impl_depth -= 1;
        }
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if self.expect_depth == 0 {
            if self.in_drop_impl > 0 && is_blocking_drop_call(&node.func, self.std_imports) {
                self.drop_blocking_lines.insert(node.span().start().line);
            }
            if is_env_mutation_call(&node.func, self.std_imports) {
                self.env_mutation_lines.insert(node.span().start().line);
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if self.expect_depth == 0 && self.in_drop_impl > 0 && node.method == "block_on" {
            self.drop_blocking_lines
                .insert(node.method.span().start().line);
        }
        visit::visit_expr_method_call(self, node);
    }
}

#[cfg(test)]
mod tests;
