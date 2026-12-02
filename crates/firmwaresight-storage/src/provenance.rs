//! Build provenance rows (ADR-0044 D4, migration 0010).
//!
//! Rows are records: writing the same row again changes nothing, and a row with the same key but other
//! values keeps the first and says so. Core decides what the rows mean; this module stores and reads them.

use rusqlite::{OptionalExtension, TransactionBehavior, params};

use crate::db::{Database, RecordOutcome, artifact_row_id, write_err};
use crate::error::StorageError;
use firmwaresight_core::domain::build_snapshot::BuildSnapshot;
use firmwaresight_core::domain::provenance::{Peer, ProvenanceRecord, ProvenanceSource};

/// What happened to one provenance record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvenanceWrite {
    /// The record is new and is now stored.
    Stored(ProvenanceRecord),
    /// The same record was already stored; nothing was written.
    AlreadyStored(ProvenanceRecord),
    /// A record with the same build, source and commit but other values was stored earlier. It is kept,
    /// and `ignored` was not written.
    KeptEarlier {
        kept: ProvenanceRecord,
        ignored: ProvenanceRecord,
    },
}

impl Database {
    /// Store a snapshot unless it is already stored, and its provenance records, in one `IMMEDIATE`
    /// transaction (ADR-0042 D3, ADR-0044 D4). Records already stored for the build are kept.
    ///
    /// # Errors
    ///
    /// A storage error for a failed read or write, or an [`StorageError::Invariant`] for a record whose
    /// values the schema refuses; nothing is left half written.
    pub fn record_build(
        &mut self,
        project_id: &str,
        project_name: &str,
        snapshot: &BuildSnapshot,
        provenance: &[ProvenanceRecord],
        toolchain_sha256: Option<&str>,
    ) -> Result<(RecordOutcome, Vec<ProvenanceWrite>), StorageError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|source| StorageError::Write {
                detail: format!("begin: {source}"),
            })?;
        let outcome = crate::db::record_in(&tx, project_id, project_name, snapshot)?;
        let mut writes = Vec::with_capacity(provenance.len());
        for record in provenance {
            writes.push(write_record(
                &tx,
                outcome.build_id(),
                record,
                toolchain_sha256,
            )?);
        }
        tx.commit().map_err(|source| StorageError::Write {
            detail: format!("commit: {source}"),
        })?;
        Ok((outcome, writes))
    }

    /// Every provenance record of one build, strongest source first.
    ///
    /// # Errors
    ///
    /// A storage error for a failed read, or an invariant error for a row the schema should have refused.
    pub fn build_provenance(&self, build_id: &str) -> Result<Vec<ProvenanceRecord>, StorageError> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT source, commit_id, dirty, config_name, artifact_predates_head
                   FROM build_provenance WHERE build_id = ?1 ORDER BY source, commit_id",
            )
            .map_err(write_err)?;
        let rows = statement
            .query_map(params![build_id], read_row)
            .map_err(write_err)?;
        let mut records: Vec<ProvenanceRecord> = rows
            .map(|row| row.map_err(write_err).and_then(into_record))
            .collect::<Result<_, _>>()?;
        // Strongest source first, then by commit: the order ADR-0044 D1 ranks them in.
        records.sort_by(|a, b| (a.source, &a.commit).cmp(&(b.source, &b.commit)));
        Ok(records)
    }

    /// The other stored images that came from `commit` by their own evidence, one per build (ADR-0044 D3):
    /// an embedded or declared record. A workspace observed at `commit` says nothing about which commit an
    /// image was built from, so it makes no peer (review of D10b). `excluding` leaves out the build being
    /// assessed.
    ///
    /// # Errors
    ///
    /// A storage error for a failed read.
    pub fn provenance_peers(
        &self,
        commit: &str,
        excluding: Option<&str>,
    ) -> Result<Vec<Peer>, StorageError> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT DISTINCT build_id FROM build_provenance
                  WHERE commit_id = ?1 AND source IN ('embedded', 'declared-at-build')
                  ORDER BY build_id",
            )
            .map_err(write_err)?;
        let builds: Vec<String> = statement
            .query_map(params![commit], |row| row.get(0))
            .map_err(write_err)?
            .collect::<Result<_, _>>()
            .map_err(write_err)?;

        let mut peers = Vec::new();
        for build_id in builds {
            if excluding == Some(build_id.as_str()) {
                continue;
            }
            let artifact: Option<(String, String)> = self
                .conn
                .query_row(
                    "SELECT sha256, path FROM artifacts WHERE id = ?1",
                    params![artifact_row_id(&build_id, 0)],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(write_err)?;
            let Some((sha256, path)) = artifact else {
                continue;
            };
            let records = self.build_provenance(&build_id)?;
            let config = [
                ProvenanceSource::Embedded,
                ProvenanceSource::DeclaredAtBuild,
            ]
            .into_iter()
            .find_map(|source| {
                records
                    .iter()
                    .filter(|record| record.source == source)
                    .find_map(|record| record.config.clone())
            });
            let toolchain_sha256: Option<String> = self
                .conn
                .query_row(
                    "SELECT toolchain_sha256 FROM build_provenance
                      WHERE build_id = ?1 AND toolchain_sha256 IS NOT NULL
                      ORDER BY source, commit_id LIMIT 1",
                    params![build_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(write_err)?;
            peers.push(Peer {
                sha256,
                config,
                file_name: file_name(&path),
                toolchain_sha256,
            });
        }
        Ok(peers)
    }
}

/// The last component of a stored artifact path. Every reader reduces the path to this (ADR-0042 D4).
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

type Row = (String, String, Option<i64>, Option<String>, Option<i64>);

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

fn into_record(
    (source, commit, dirty, config, predates): Row,
) -> Result<ProvenanceRecord, StorageError> {
    let source = ProvenanceSource::parse(&source).ok_or_else(|| StorageError::Invariant {
        detail: format!("a provenance row names the unknown source `{source}`"),
    })?;
    Ok(ProvenanceRecord {
        source,
        commit,
        dirty: dirty.map(|value| value == 1),
        config,
        artifact_predates_head: predates.map(|value| value == 1),
    })
}

fn write_record(
    tx: &rusqlite::Transaction<'_>,
    build_id: &str,
    record: &ProvenanceRecord,
    toolchain_sha256: Option<&str>,
) -> Result<ProvenanceWrite, StorageError> {
    let existing = tx
        .query_row(
            "SELECT source, commit_id, dirty, config_name, artifact_predates_head
               FROM build_provenance WHERE build_id = ?1 AND source = ?2 AND commit_id = ?3",
            params![build_id, record.source.as_str(), record.commit],
            read_row,
        )
        .optional()
        .map_err(write_err)?;
    if let Some(row) = existing {
        let kept = into_record(row)?;
        return Ok(if kept == *record {
            ProvenanceWrite::AlreadyStored(kept)
        } else {
            ProvenanceWrite::KeptEarlier {
                kept,
                ignored: record.clone(),
            }
        });
    }
    tx.execute(
        "INSERT INTO build_provenance
             (build_id, source, commit_id, dirty, config_name, toolchain_sha256, artifact_predates_head)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            build_id,
            record.source.as_str(),
            record.commit,
            record.dirty.map(i64::from),
            record.config,
            toolchain_sha256,
            record.artifact_predates_head.map(i64::from),
        ],
    )
    .map_err(|source| StorageError::Invariant {
        detail: format!("a provenance record was refused: {source}"),
    })?;
    Ok(ProvenanceWrite::Stored(record.clone()))
}
