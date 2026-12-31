//! Per-file cached string-tag extraction backed by Turso `file_scan_cache`.
//!
//! Used by language packs (such as `RustPack` out-of-line `#[cfg(test)] mod` discovery) to avoid
//! re-reading every source file in the repository on warm checks when file metadata stamps match.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rayon::prelude::*;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_store::SyncStore;

use super::core::{
    CachePolicy, file_metadata_stamp_cached, open_cache_store, prune_stale_cache_entries,
};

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
    let (mut result, missed) = partition_tag_cache(files, &cached);
    if !missed.is_empty() {
        persist_tag_misses(&store, bucket, &missed, &extract, &mut result);
    }
    prune_stale_cache_entries(&store, bucket, &cached, files);
    result
}

fn partition_tag_cache<'a>(
    files: &[&'a ScannedFile],
    cached: &BTreeMap<String, (String, String)>,
) -> (BTreeSet<String>, Vec<(&'a ScannedFile, String)>) {
    let stamps: Vec<String> = files
        .par_iter()
        .map(|file| format!("{TAG_CACHE_VERSION}|{}", file_metadata_stamp_cached(file)))
        .collect();
    let mut result = BTreeSet::new();
    let mut missed = Vec::new();
    for (&file, fp) in files.iter().zip(stamps) {
        if let Some(tags) = decode_cached_tags(cached.get(&file.rel_path), &fp) {
            result.extend(tags);
        } else {
            missed.push((file, fp));
        }
    }
    (result, missed)
}

fn decode_cached_tags(entry: Option<&(String, String)>, fp: &str) -> Option<Vec<String>> {
    let (saved_fp, payload) = entry?;
    if saved_fp != fp {
        return None;
    }
    if payload == "[]" {
        return Some(Vec::new());
    }
    serde_json::from_str::<Vec<String>>(payload).ok()
}

fn persist_tag_misses<F>(
    store: &SyncStore,
    bucket: &str,
    missed: &[(&ScannedFile, String)],
    extract: &F,
    result: &mut BTreeSet<String>,
) where
    F: Fn(&ScannedFile) -> Vec<String> + Sync,
{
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
