//! Tamper-evident audit checkpoints.
//!
//! Each checkpoint hashes the audit rows after the previous checkpoint's last
//! id, seeded by that checkpoint's digest. Verification recomputes the digest
//! of the stored range: a changed row, a deleted row, or a short range fails.
//! Rows newer than the checkpoint are reported as uncheckpointed.

use laravel::model::create;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::{AuditCheckpoint, AuditLog};

const BATCH: u64 = 500;

fn feed(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn feed_optional(hasher: &mut Sha256, value: Option<&str>) {
    feed(hasher, value.unwrap_or("").as_bytes());
}

#[derive(Clone)]
struct DigestRow<'a> {
    id: i64,
    actor: &'a str,
    action: &'a str,
    subject_type: &'a str,
    subject_id: &'a str,
    metadata: Option<&'a str>,
    ip: Option<&'a str>,
    user_agent: Option<&'a str>,
    created_at: String,
}

fn digest_row(hasher: &mut Sha256, row: &DigestRow<'_>) {
    feed(hasher, &row.id.to_be_bytes());
    feed(hasher, row.actor.as_bytes());
    feed(hasher, row.action.as_bytes());
    feed(hasher, row.subject_type.as_bytes());
    feed(hasher, row.subject_id.as_bytes());
    feed_optional(hasher, row.metadata);
    feed_optional(hasher, row.ip);
    feed_optional(hasher, row.user_agent);
    feed(hasher, row.created_at.as_bytes());
}

fn digest_rows(seed: &str, rows: &[DigestRow<'_>]) -> String {
    let mut hasher = Sha256::new();
    feed(&mut hasher, b"stratus-audit-v1");
    feed(&mut hasher, seed.as_bytes());
    for row in rows {
        digest_row(&mut hasher, row);
    }
    hex::encode(hasher.finalize())
}

fn row_digest(seed: &str, rows: &[AuditLog]) -> String {
    let rows = rows
        .iter()
        .map(|row| DigestRow {
            id: row.id,
            actor: &row.actor,
            action: &row.action,
            subject_type: &row.subject_type,
            subject_id: &row.subject_id,
            metadata: row.metadata.as_deref(),
            ip: row.ip.as_deref(),
            user_agent: row.user_agent.as_deref(),
            created_at: row.created_at.to_string(),
        })
        .collect::<Vec<_>>();
    digest_rows(seed, &rows)
}

async fn rows_between(from_id: i64, up_to_id: i64) -> Result<Vec<AuditLog>, String> {
    let mut rows = Vec::new();
    let mut cursor = from_id;

    loop {
        let batch = AuditLog::query()
            .filter(AuditLog::id.gt(cursor))
            .filter(AuditLog::id.le(up_to_id))
            .order_by(AuditLog::id.asc())
            .limit(BATCH)
            .get()
            .await
            .map_err(|error| error.to_string())?;

        let Some(last) = batch.last().map(|row| row.id) else {
            break;
        };
        rows.extend(batch);
        cursor = last;

        if cursor >= up_to_id {
            break;
        }
    }

    Ok(rows)
}

/// Hash and store everything since the newest checkpoint.
pub async fn checkpoint() -> Result<serde_json::Value, String> {
    let previous = AuditCheckpoint::query()
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?;
    let from_id = previous.as_ref().map(|checkpoint| checkpoint.up_to_id).unwrap_or(0);
    let seed = previous
        .as_ref()
        .map(|checkpoint| checkpoint.digest.clone())
        .unwrap_or_else(|| "genesis".to_string());

    let rows = rows_between(from_id, i64::MAX).await?;
    let Some(up_to_id) = rows.last().map(|row| row.id) else {
        return Ok(json!({
            "created": false,
            "from_id": from_id,
            "up_to_id": from_id,
            "rows": 0,
            "digest": seed,
            "message": "no new audit events",
        }));
    };

    let digest = row_digest(&seed, &rows);
    let created = create!(AuditCheckpoint {
        from_id,
        up_to_id,
        row_count: rows.len() as i64,
        digest: digest.clone(),
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(json!({
        "created": true,
        "id": created.id,
        "from_id": from_id,
        "up_to_id": up_to_id,
        "rows": rows.len(),
        "digest": digest,
    }))
}

/// Recompute the newest checkpoint and report whether it still matches.
pub async fn verify() -> Result<serde_json::Value, String> {
    let Some(checkpoint) = AuditCheckpoint::query()
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(json!({
            "ok": false,
            "reason": "no checkpoint has been created",
            "uncheckpointed": count_after(0).await.unwrap_or(0),
        }));
    };

    let previous = AuditCheckpoint::query()
        .filter(AuditCheckpoint::id.lt(checkpoint.id))
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?;
    let seed = previous
        .map(|previous| previous.digest)
        .unwrap_or_else(|| "genesis".to_string());

    let rows = rows_between(checkpoint.from_id, checkpoint.up_to_id).await?;
    let actual = row_digest(&seed, &rows);
    let ok = actual == checkpoint.digest && rows.len() as i64 == checkpoint.row_count;
    let uncheckpointed = count_after(checkpoint.up_to_id).await?;

    Ok(json!({
        "ok": ok,
        "checkpoint_id": checkpoint.id,
        "from_id": checkpoint.from_id,
        "up_to_id": checkpoint.up_to_id,
        "expected_rows": checkpoint.row_count,
        "actual_rows": rows.len(),
        "expected_digest": checkpoint.digest,
        "actual_digest": actual,
        "uncheckpointed": uncheckpointed,
        "checked_at": laravel::now().to_string(),
    }))
}

async fn count_after(id: i64) -> Result<i64, String> {
    AuditLog::query()
        .filter(AuditLog::id.gt(id))
        .count()
        .await
        .map(|count| count as i64)
        .map_err(|error| error.to_string())
}

/// Drop checkpoints whose range starts before the oldest retained audit row,
/// called after retention pruning so verification never reports deleted rows.
pub async fn forget_pruned() -> Result<u64, String> {
    let oldest = AuditLog::query()
        .order_by(AuditLog::id.asc())
        .first()
        .await
        .map_err(|error| error.to_string())?
        .map(|row| row.id)
        .unwrap_or(i64::MAX);

    AuditCheckpoint::query()
        .filter(AuditCheckpoint::from_id.lt(oldest))
        .delete()
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{DigestRow, digest_rows};

    fn row<'a>(id: i64, action: &'a str) -> DigestRow<'a> {
        DigestRow {
            id,
            actor: "api",
            action,
            subject_type: "application",
            subject_id: "siren",
            metadata: Some("{}"),
            ip: Some("203.0.113.9"),
            user_agent: None,
            created_at: "2026-12-11T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn the_same_rows_and_seed_hash_the_same() {
        let rows = vec![row(1, "application.created"), row(2, "application.updated")];
        assert_eq!(digest_rows("genesis", &rows), digest_rows("genesis", &rows));
    }

    #[test]
    fn changing_a_row_changes_the_digest() {
        let base = vec![row(1, "application.created")];
        let mut changed = base.clone();
        changed[0].action = "application.deleted";
        assert_ne!(digest_rows("genesis", &base), digest_rows("genesis", &changed));
    }

    #[test]
    fn dropping_a_row_changes_the_digest() {
        let base = vec![row(1, "a"), row(2, "b")];
        assert_ne!(digest_rows("genesis", &base), digest_rows("genesis", &base[..1]));
    }

    #[test]
    fn changing_the_seed_changes_the_digest() {
        let rows = vec![row(1, "a")];
        assert_ne!(digest_rows("genesis", &rows), digest_rows("abc", &rows));
    }
}
