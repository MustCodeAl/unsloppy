//! Leaf AST helpers shared across Rust AST analyzers without creating module cycles.

use syn::meta::ParseNestedMeta;
use syn::{Attribute, Expr, Item, Token, Type, Visibility};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

/// Distinguishes library crates (subject to strict public API rules) from binaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Library,
    Other,
}

/// Public vs. non-public item visibility for API surface checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ApiVisibility {
    Public,
    NonPublic,
}

impl ApiVisibility {
    pub(super) fn from_syn(vis: &Visibility) -> Self {
        if matches!(vis, Visibility::Public(_)) {
            Self::Public
        } else {
            Self::NonPublic
        }
    }
}

/// Returns `true` when 1-indexed `line_no` falls inside a test region.
#[must_use]
pub(super) fn line_is_in_test(stripped: &[StrippedLine], line_no: usize) -> bool {
    stripped
        .get(line_no.saturating_sub(1))
        .is_some_and(|line| line.in_test)
}

/// Emits a static finding for `rule_id` at 1-indexed `line_no` unless inside a test region.
pub(super) fn push_ast_finding(
    findings: &mut Vec<Finding>,
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    rule_id: &str,
    line_no: usize,
) {
    if line_is_in_test(stripped, line_no) {
        return;
    }
    let raw = raw_lines
        .get(line_no.saturating_sub(1))
        .copied()
        .unwrap_or("")
        .trim();
    findings.push(make_finding(rule_id, file, line_no, raw));
}

/// Strips outer parenthesized type wrappers (`((T))` -> `T`).
#[must_use]
pub(super) fn unwrap_paren(mut ty: &Type) -> &Type {
    while let Type::Paren(p) = ty {
        ty = &p.elem;
    }
    ty
}

/// Returns `true` if `attrs` includes an `#[expect(...)]` attribute.
#[must_use]
pub(super) fn has_expect_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("expect"))
}

/// Returns the attribute slice attached to any `syn::Item`.
#[must_use]
pub(crate) fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(i) => &i.attrs,
        Item::Enum(i) => &i.attrs,
        Item::ExternCrate(i) => &i.attrs,
        Item::Fn(i) => &i.attrs,
        Item::ForeignMod(i) => &i.attrs,
        Item::Impl(i) => &i.attrs,
        Item::Macro(i) => &i.attrs,
        Item::Mod(i) => &i.attrs,
        Item::Static(i) => &i.attrs,
        Item::Struct(i) => &i.attrs,
        Item::Trait(i) => &i.attrs,
        Item::TraitAlias(i) => &i.attrs,
        Item::Type(i) => &i.attrs,
        Item::Union(i) => &i.attrs,
        Item::Use(i) => &i.attrs,
        _ => &[],
    }
}

/// Returns a mutable reference to the attribute vector attached to any `syn::Item`.
pub(crate) fn item_attrs_mut(item: &mut Item) -> Option<&mut Vec<Attribute>> {
    match item {
        Item::Const(i) => Some(&mut i.attrs),
        Item::Enum(i) => Some(&mut i.attrs),
        Item::ExternCrate(i) => Some(&mut i.attrs),
        Item::Fn(i) => Some(&mut i.attrs),
        Item::ForeignMod(i) => Some(&mut i.attrs),
        Item::Impl(i) => Some(&mut i.attrs),
        Item::Macro(i) => Some(&mut i.attrs),
        Item::Mod(i) => Some(&mut i.attrs),
        Item::Static(i) => Some(&mut i.attrs),
        Item::Struct(i) => Some(&mut i.attrs),
        Item::Trait(i) => Some(&mut i.attrs),
        Item::TraitAlias(i) => Some(&mut i.attrs),
        Item::Type(i) => Some(&mut i.attrs),
        Item::Union(i) => Some(&mut i.attrs),
        Item::Use(i) => Some(&mut i.attrs),
        _ => None,
    }
}

/// Returns true if attributes mark a test item (`#[test]`, `#[*::test]`, or `#[cfg(..test..)]` outside `not(...)`).
#[must_use]
pub(crate) fn has_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(is_test_attribute)
}

fn is_test_attribute(attr: &Attribute) -> bool {
    let path = attr.path();
    if path.is_ident("test") || path.segments.last().is_some_and(|seg| seg.ident == "test") {
        return true;
    }
    if path.is_ident("cfg") {
        let mut found = false;
        if attr
            .parse_nested_meta(|meta| scan_cfg_meta(meta, &mut found))
            .is_ok()
        {
            return found;
        }
    }
    false
}

fn scan_cfg_meta(meta: ParseNestedMeta<'_>, found: &mut bool) -> syn::Result<()> {
    if meta.path.is_ident("test")
        && !meta.input.peek(Token![=])
        && !meta.input.peek(syn::token::Paren)
    {
        *found = true;
        return Ok(());
    }
    if meta.path.is_ident("not") {
        if meta.input.peek(syn::token::Paren) {
            meta.parse_nested_meta(consume_cfg_nested)?;
        }
        return Ok(());
    }
    if (meta.path.is_ident("all") || meta.path.is_ident("any"))
        && meta.input.peek(syn::token::Paren)
    {
        return meta.parse_nested_meta(|nested| scan_cfg_meta(nested, found));
    }
    consume_cfg_nested(meta)
}

fn consume_cfg_nested(meta: ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(Token![=]) {
        let _expr: Expr = meta.value()?.parse()?;
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(consume_cfg_nested)?;
    }
    Ok(())
}
