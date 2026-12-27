//! Pure AST, type, and rustdoc predicate helpers for BeautifulRust D0 checks.

use std::collections::BTreeSet;

use syn::{
    Attribute, Expr, Fields, FnArg, GenericArgument, GenericParam, Generics, Meta, Path,
    PathArguments, ReturnType, Signature, Type, TypeParamBound,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use crate::ast::common::{has_expect_attr, push_ast_finding, unwrap_paren};
use crate::strip::StrippedLine;

const DERIVABLE_BOUNDS: &[&str] = &[
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Serialize",
    "Deserialize",
];

const SENSITIVE_FIELD_NAMES: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "api_key",
    "private_key",
    "access_token",
    "refresh_token",
    "auth_token",
    "bearer_token",
    "client_secret",
    "signing_key",
];

const NON_SECRET_FIELD_PREFIXES: &[&str] = &[
    "has_", "is_", "use_", "with_", "require_", "allow_", "enable_", "disable_", "check_",
    "redact_", "mask_",
];

const REDACTED_OR_FLAG_TYPES: &[&str] = &[
    "bool",
    "usize",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "Duration",
    "SecretString",
    "SecretBox",
    "Secret",
    "SecretSlice",
    "SecretVec",
    "Redacted",
];

#[derive(Clone, Copy)]
pub(super) struct StdImports(u8);

impl StdImports {
    const STD_FS: u8 = 1 << 0;
    const STD_ENV: u8 = 1 << 1;
    const STD_ENV_SET_VAR: u8 = 1 << 2;
    const STD_ENV_REMOVE_VAR: u8 = 1 << 3;

    pub(super) fn from_stripped(stripped: &[StrippedLine]) -> Self {
        let mut bits = 0u8;
        for line in stripped.iter().filter(|l| !l.in_test) {
            let code = line.code.as_str();
            if code.contains("use std::fs") {
                bits |= Self::STD_FS;
            }
            if code.contains("use std::env") {
                bits |= Self::STD_ENV;
                if code.contains("set_var") {
                    bits |= Self::STD_ENV_SET_VAR;
                }
                if code.contains("remove_var") {
                    bits |= Self::STD_ENV_REMOVE_VAR;
                }
            }
        }
        Self(bits)
    }

    const fn has_std_fs(self) -> bool {
        (self.0 & Self::STD_FS) != 0
    }

    const fn has_std_env(self) -> bool {
        (self.0 & Self::STD_ENV) != 0
    }

    const fn imports_set_var(self) -> bool {
        (self.0 & Self::STD_ENV_SET_VAR) != 0
    }

    const fn imports_remove_var(self) -> bool {
        (self.0 & Self::STD_ENV_REMOVE_VAR) != 0
    }
}

pub(super) fn self_type_ident(ty: &Type) -> Option<String> {
    let Type::Path(tp) = unwrap_paren(ty) else {
        return None;
    };
    tp.path.segments.last().map(|s| s.ident.to_string())
}

pub(super) fn is_std_into_trait_path(path: &Path) -> bool {
    let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    matches!(
        segs.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["Into"]
            | ["TryInto"]
            | ["convert", "Into"]
            | ["convert", "TryInto"]
            | ["std", "convert", "Into"]
            | ["std", "convert", "TryInto"]
            | ["core", "convert", "Into"]
            | ["core", "convert", "TryInto"]
    )
}

pub(super) fn collect_derives(attrs: &[Attribute]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for attr in attrs {
        if !attr.path().is_ident("derive") {
            continue;
        }
        let Ok(list) = attr.meta.require_list() else {
            continue;
        };
        let tokens = list.tokens.to_string();
        for piece in tokens.split(',') {
            let trimmed = piece.trim();
            if let Some(last) = trimmed.rsplit("::").next() {
                let ident = last.trim();
                if !ident.is_empty() {
                    out.insert(ident.to_string());
                }
            }
        }
    }
    out
}

pub(super) fn has_doc_hidden(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("doc") {
            return false;
        }
        matches!(&attr.meta, Meta::List(list) if list.tokens.to_string().contains("hidden"))
    })
}

pub(super) fn generics_have_derivable_bounds(generics: &Generics) -> bool {
    for param in &generics.params {
        if let GenericParam::Type(tp) = param
            && tp.bounds.iter().any(is_derivable_bound)
        {
            return true;
        }
    }
    if let Some(ref wc) = generics.where_clause {
        for pred in &wc.predicates {
            if let syn::WherePredicate::Type(pt) = pred
                && pt.bounds.iter().any(is_derivable_bound)
            {
                return true;
            }
        }
    }
    false
}

fn is_derivable_bound(bound: &TypeParamBound) -> bool {
    let TypeParamBound::Trait(tb) = bound else {
        return false;
    };
    tb.path
        .segments
        .last()
        .is_some_and(|seg| DERIVABLE_BOUNDS.contains(&seg.ident.to_string().as_str()))
}

pub(super) fn first_param_is_str_ref(sig: &Signature) -> bool {
    let Some(FnArg::Typed(pt)) = sig.inputs.first() else {
        return false;
    };
    let Type::Reference(r) = unwrap_paren(&pt.ty) else {
        return false;
    };
    let Type::Path(tp) = unwrap_paren(&r.elem) else {
        return false;
    };
    tp.path.is_ident("str")
}

pub(super) fn struct_has_unredacted_sensitive_field(fields: &Fields) -> bool {
    let Fields::Named(named) = fields else {
        return false;
    };
    named.named.iter().any(|field| {
        if has_expect_attr(&field.attrs) {
            return false;
        }
        let Some(ref ident) = field.ident else {
            return false;
        };
        is_sensitive_field_name(&ident.to_string()) && !type_is_redacted_or_flag(&field.ty)
    })
}

fn is_sensitive_field_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if NON_SECRET_FIELD_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return false;
    }
    SENSITIVE_FIELD_NAMES.iter().any(|&sensitive| {
        lower == sensitive
            || lower
                .strip_suffix(sensitive)
                .is_some_and(|head| head.ends_with('_'))
    })
}

fn type_is_redacted_or_flag(ty: &Type) -> bool {
    match unwrap_paren(ty) {
        Type::Reference(r) => type_is_redacted_or_flag(&r.elem),
        Type::Path(tp) => {
            let Some(last) = tp.path.segments.last() else {
                return false;
            };
            let ident = last.ident.to_string();
            if REDACTED_OR_FLAG_TYPES.contains(&ident.as_str()) {
                return true;
            }
            if matches!(ident.as_str(), "Option" | "Box" | "Vec" | "Arc" | "Rc")
                && let PathArguments::AngleBracketed(args) = &last.arguments
            {
                return args.args.iter().any(|a| match a {
                    GenericArgument::Type(inner) => type_is_redacted_or_flag(inner),
                    _ => false,
                });
            }
            false
        }
        _ => false,
    }
}

pub(super) fn is_blocking_drop_call(func: &Expr, imports: StdImports) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    let joined = segs.join("::");
    joined.contains("thread::sleep")
        || joined.starts_with("std::fs::")
        || (imports.has_std_fs() && joined.starts_with("fs::"))
        || joined.contains("std::process::Command::new")
        || joined.contains("std::net::TcpStream::connect")
        || joined.contains("reqwest::blocking::")
        || joined.ends_with("::block_on")
        || joined == "block_on"
}

pub(super) fn is_env_mutation_call(func: &Expr, imports: StdImports) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    match segs
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["std", "env", "set_var" | "remove_var"] => true,
        ["env", "set_var" | "remove_var"] => imports.has_std_env(),
        ["set_var"] => imports.imports_set_var(),
        ["remove_var"] => imports.imports_remove_var(),
        _ => false,
    }
}

pub(super) fn sig_has_ref_option_param(sig: &Signature) -> bool {
    sig.inputs.iter().any(|arg| match arg {
        FnArg::Typed(pt) => type_is_immutable_ref_option(&pt.ty),
        FnArg::Receiver(_) => false,
    })
}

fn type_is_immutable_ref_option(ty: &Type) -> bool {
    let Type::Reference(r) = unwrap_paren(ty) else {
        return false;
    };
    if r.mutability.is_some() {
        return false;
    }
    let Type::Path(tp) = unwrap_paren(&r.elem) else {
        return false;
    };
    tp.path.segments.last().is_some_and(|seg| {
        seg.ident == "Option" && matches!(seg.arguments, PathArguments::AngleBracketed(_))
    })
}

pub(super) fn sig_has_mismatched_smart_ptr(sig: &Signature) -> bool {
    let param_hit = sig.inputs.iter().any(|arg| match arg {
        FnArg::Typed(pt) => type_has_mismatched_smart_ptr(&pt.ty),
        FnArg::Receiver(_) => false,
    });
    let ret_hit = match &sig.output {
        ReturnType::Type(_, ty) => type_has_mismatched_smart_ptr(ty),
        ReturnType::Default => false,
    };
    param_hit || ret_hit
}

pub(super) fn type_has_mismatched_smart_ptr(ty: &Type) -> bool {
    match unwrap_paren(ty) {
        Type::Path(tp) => {
            if let Some(last) = tp.path.segments.last()
                && let PathArguments::AngleBracketed(args) = &last.arguments
            {
                let outer = last.ident.to_string();
                let forbidden: Option<&[&str]> = match outer.as_str() {
                    "Arc" => Some(&["RefCell", "Cell"]),
                    "Rc" => Some(&["Mutex", "RwLock"]),
                    _ => None,
                };
                if let Some(bad_inners) = forbidden
                    && args.args.iter().any(|a| match a {
                        GenericArgument::Type(inner) => match unwrap_paren(inner) {
                            Type::Path(inner_tp) => {
                                inner_tp.path.segments.last().is_some_and(|s| {
                                    bad_inners.contains(&s.ident.to_string().as_str())
                                })
                            }
                            _ => false,
                        },
                        _ => false,
                    })
                {
                    return true;
                }
            }
            tp.path.segments.iter().any(|seg| match &seg.arguments {
                PathArguments::AngleBracketed(args) => args.args.iter().any(|a| match a {
                    GenericArgument::Type(inner) => type_has_mismatched_smart_ptr(inner),
                    _ => false,
                }),
                _ => false,
            })
        }
        Type::Reference(r) => type_has_mismatched_smart_ptr(&r.elem),
        Type::Tuple(t) => t.elems.iter().any(type_has_mismatched_smart_ptr),
        Type::Slice(s) => type_has_mismatched_smart_ptr(&s.elem),
        Type::Array(a) => type_has_mismatched_smart_ptr(&a.elem),
        _ => false,
    }
}

pub(super) fn scan_doc_example_unwraps(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    findings: &mut Vec<Finding>,
) {
    let mut in_rust_doc_fence = false;
    let mut skip_fence = false;
    for (idx, &raw) in raw_lines.iter().enumerate() {
        let trimmed = raw.trim_start();
        let doc_body = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//!"));
        let Some(body) = doc_body else {
            in_rust_doc_fence = false;
            skip_fence = false;
            continue;
        };
        let doc_trimmed = body.trim();
        if let Some(info) = doc_trimmed.strip_prefix("```") {
            if in_rust_doc_fence {
                in_rust_doc_fence = false;
                skip_fence = false;
            } else {
                let info_lower = info.trim().to_ascii_lowercase();
                let tokens: Vec<&str> = info_lower
                    .split(|c: char| c == ',' || c.is_ascii_whitespace())
                    .filter(|tok| !tok.is_empty())
                    .collect();
                let is_non_rust = !tokens.is_empty()
                    && !tokens.iter().any(|&tok| {
                        matches!(
                            tok,
                            "rust" | "no_run" | "edition2018" | "edition2021" | "edition2024"
                        )
                    });
                let allows_panic = tokens.iter().any(|&tok| {
                    matches!(
                        tok,
                        "should_panic"
                            | "compile_fail"
                            | "ignore"
                            | "text"
                            | "bash"
                            | "sh"
                            | "toml"
                            | "json"
                            | "yaml"
                    )
                });
                in_rust_doc_fence = true;
                skip_fence = is_non_rust || allows_panic;
            }
            continue;
        }
        if in_rust_doc_fence && !skip_fence {
            let code_line = doc_trimmed
                .strip_prefix("# ")
                .unwrap_or(doc_trimmed)
                .trim_start();
            if !code_line.starts_with("//") && code_line.contains(".unwrap()") {
                push_ast_finding(
                    findings,
                    file,
                    raw_lines,
                    stripped,
                    "RUST_DOC_EXAMPLE_UNWRAP",
                    idx + 1,
                );
            }
        }
    }
}
