//! Per-file D0 scan cache, provenance tool-probe cache, and per-run finding queries for [`UnsloppyStore`].

use std::collections::{BTreeMap, BTreeSet};

use turso::Value;
use turso::transaction::TransactionBehavior;
use unsloppy_schema::types::Finding;

use crate::schema::{col_text, now_utc_iso8601, usize_to_i64};
use crate::store::decode_finding_row;
use crate::{StoreError, UnsloppyStore};

impl UnsloppyStore {
    /// Returns up to `limit` stored [`Finding`] rows belonging to a specific `run_id`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or decoding finding rows fails.
    pub async fn findings_for_run(
        &self,
        run_id: i64,
        limit: usize,
    ) -> Result<Vec<Finding>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT rule_id, lang, layer, severity, file, line, what, why, fix, snippet \
                 FROM findings WHERE run_id = ?1 ORDER BY id ASC LIMIT ?2",
                vec![Value::Integer(run_id), Value::Integer(usize_to_i64(limit))],
            )
            .await?;
        let mut findings = Vec::new();
        while let Some(row) = rows.next().await? {
            findings.push(decode_finding_row(&row)?);
        }
        Ok(findings)
    }

    /// Loads all cached per-file scan entries for `bucket` as `rel_path -> (fingerprint, payload_json)`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying the `file_scan_cache` table fails.
    pub async fn load_file_scan_cache(
        &self,
        bucket: &str,
    ) -> Result<BTreeMap<String, (String, String)>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT rel_path, fingerprint, payload_json \
                 FROM file_scan_cache WHERE bucket = ?1 ORDER BY rel_path ASC",
                [bucket],
            )
            .await?;
        let mut out = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let rel_path = col_text(&row, 0)?;
            let fingerprint = col_text(&row, 1)?;
            let payload_json = col_text(&row, 2)?;
            out.insert(rel_path, (fingerprint, payload_json));
        }
        Ok(out)
    }

    /// Atomically upserts a batch of `(rel_path, fingerprint, payload_json)` rows for `bucket`
    /// inside a single immediate transaction.
    ///
    /// # Errors
    /// Returns [`StoreError`] if starting, executing, or committing the SQL transaction fails.
    pub async fn save_file_scan_entries(
        &self,
        bucket: &str,
        entries: &[(String, String, String)],
    ) -> Result<(), StoreError> {
        if entries.is_empty() {
            return Ok(());
        }
        let updated_at = now_utc_iso8601();
        let mut conn = self.connect_configured().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for (rel_path, fingerprint, payload_json) in entries {
            tx.execute(
                "INSERT INTO file_scan_cache (bucket, rel_path, fingerprint, payload_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(bucket, rel_path) DO UPDATE SET
                     fingerprint = excluded.fingerprint,
                     payload_json = excluded.payload_json,
                     updated_at = excluded.updated_at",
                [
                    bucket,
                    rel_path.as_str(),
                    fingerprint.as_str(),
                    payload_json.as_str(),
                    updated_at.as_str(),
                ],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Removes cached entries in `bucket` whose `rel_path` is not present in `keep_paths`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or deleting stale `file_scan_cache` rows fails.
    pub async fn prune_file_scan_cache(
        &self,
        bucket: &str,
        keep_paths: &BTreeSet<String>,
    ) -> Result<(), StoreError> {
        let mut conn = self.connect_configured().await?;
        let mut rows = conn
            .query(
                "SELECT rel_path FROM file_scan_cache WHERE bucket = ?1",
                [bucket],
            )
            .await?;
        let mut stale = Vec::new();
        while let Some(row) = rows.next().await? {
            let rel_path = col_text(&row, 0)?;
            if !keep_paths.contains(&rel_path) {
                stale.push(rel_path);
            }
        }
        drop(rows);
        if stale.is_empty() {
            return Ok(());
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for rel_path in stale {
            tx.execute(
                "DELETE FROM file_scan_cache WHERE bucket = ?1 AND rel_path = ?2",
                vec![Value::Text(bucket.to_owned()), Value::Text(rel_path)],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Loads all cached external tool provenance probes as `tool -> (binary_fingerprint, version_text)`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying the `tool_probe_cache` table fails.
    pub async fn load_tool_probe_cache(
        &self,
    ) -> Result<BTreeMap<String, (String, String)>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT tool, binary_fingerprint, version_text FROM tool_probe_cache ORDER BY tool ASC",
                (),
            )
            .await?;
        let mut out = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let tool = col_text(&row, 0)?;
            let fingerprint = col_text(&row, 1)?;
            let version_text = col_text(&row, 2)?;
            out.insert(tool, (fingerprint, version_text));
        }
        Ok(out)
    }

    /// Atomically upserts a batch of `(tool, binary_fingerprint, version_text)` entries inside
    /// a single immediate transaction.
    ///
    /// # Errors
    /// Returns [`StoreError`] if starting, executing, or committing the SQL transaction fails.
    pub async fn save_tool_probe_entries(
        &self,
        entries: &[(String, String, String)],
    ) -> Result<(), StoreError> {
        if entries.is_empty() {
            return Ok(());
        }
        let updated_at = now_utc_iso8601();
        let mut conn = self.connect_configured().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for (tool, binary_fingerprint, version_text) in entries {
            tx.execute(
                "INSERT INTO tool_probe_cache (tool, binary_fingerprint, version_text, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tool) DO UPDATE SET
                     binary_fingerprint = excluded.binary_fingerprint,
                     version_text = excluded.version_text,
                     updated_at = excluded.updated_at",
                [
                    tool.as_str(),
                    binary_fingerprint.as_str(),
                    version_text.as_str(),
                    updated_at.as_str(),
                ],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Atomically upserts multiple companion tool cache entries inside a single immediate transaction.
    ///
    /// # Errors
    /// Returns [`StoreError`] if serializing findings or executing/committing the SQL transaction fails.
    pub async fn upsert_companion_entries(
        &self,
        entries: &[(&str, &str, &[Finding])],
    ) -> Result<(), StoreError> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut serialized = Vec::with_capacity(entries.len());
        for &(tool, fingerprint, findings) in entries {
            serialized.push((tool, fingerprint, serde_json::to_string(findings)?));
        }
        let updated_at = now_utc_iso8601();
        let mut conn = self.connect_configured().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for (tool, fingerprint, findings_json) in serialized {
            tx.execute(
                "INSERT INTO companion_cache (tool, fingerprint, findings_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tool) DO UPDATE SET
                     fingerprint = excluded.fingerprint,
                     findings_json = excluded.findings_json,
                     updated_at = excluded.updated_at",
                vec![
                    Value::Text(tool.to_owned()),
                    Value::Text(fingerprint.to_owned()),
                    Value::Text(findings_json),
                    Value::Text(updated_at.clone()),
                ],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
