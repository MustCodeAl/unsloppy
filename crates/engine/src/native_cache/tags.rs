//! Per-file cached string-tag extraction backed by Turso `file_scan_cache`.
//!
//! Used by language packs (such as `RustPack` out-of-line `#[cfg(test)] mod` discovery) to avoid
//! re-reading every source file in the repository on warm checks when file metadata stamps match.

use std::collections::BTreeSet;
use std::path::Path;

use rayon::prelude::*;
use unsloppy_scan::walker::ScannedFile;

use crate::native_cache::{CachePolicy, file_metadata_stamp_cached, open_cache_store};

const TAG_CACHE_VERSION: &str = "v1";

/// Resolves the union of per-file extracted string tags across `files`, caching each file's tag
/// list by `(bucket, rel_path)` and metadata stamp in the pooled per-repo Turso store.
#[must_use]
pub fn resolve_cached_file_tags<F>(
    root: &Path,
    bucket: &str,
    files: &[&ScannedFile],
    extract: F,
) -> BTreeSet<String>
where
    F: Fn(&ScannedFile) -> Vec<String> + Sync,
{
    let Some(store) = open_cache_store(root, CachePolicy::Auto) else {
        return extract_all_uncached(files, &extract);
    };

    let cached = store.load_file_scan_cache(bucket).unwrap_or_default();
    let stamps: Vec<String> = files
        .par_iter()
        .map(|file| format!("{TAG_CACHE_VERSION}|{}", file_metadata_stamp_cached(file)))
        .collect();

    let mut result = BTreeSet::new();
    let mut missed: Vec<(&ScannedFile, String)> = Vec::new();

    for (&file, fp) in files.iter().zip(stamps) {
        if let Some((saved_fp, payload)) = cached.get(&file.rel_path)
            && saved_fp == &fp
        {
            if payload == "[]" {
                continue;
            }
            if let Ok(tags) = serde_json::from_str::<Vec<String>>(payload) {
                result.extend(tags);
                continue;
            }
        }
        missed.push((file, fp));
    }

    if !missed.is_empty() {
        let fresh: Vec<(String, String, Vec<String>)> = missed
            .par_iter()
            .map(|(file, fp)| (file.rel_path.clone(), fp.clone(), extract(file)))
            .collect();
        let mut upserts = Vec::with_capacity(fresh.len());
        for (rel_path, fp, tags) in fresh {
            if tags.is_empty() {
                upserts.push((rel_path, fp, "[]".to_owned()));
            } else if let Ok(json) = serde_json::to_string(&tags) {
                upserts.push((rel_path, fp, json));
            }
            result.extend(tags);
        }
        let _ = store.save_file_scan_entries(bucket, &upserts);
    }

    if !cached.is_empty() {
        let keep_refs: BTreeSet<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
        if cached.keys().any(|k| !keep_refs.contains(k.as_str())) {
            let keep: BTreeSet<String> = keep_refs.into_iter().map(str::to_owned).collect();
            let _ = store.prune_file_scan_cache(bucket, &keep);
        }
    }

    result
}

fn extract_all_uncached<F>(files: &[&ScannedFile], extract: &F) -> BTreeSet<String>
where
    F: Fn(&ScannedFile) -> Vec<String> + Sync,
{
    files
        .par_iter()
        .fold(BTreeSet::new, |mut acc, file| {
            acc.extend(extract(file));
            acc
        })
        .reduce(BTreeSet::new, |mut acc, next| {
            acc.extend(next);
            acc
        })
}
