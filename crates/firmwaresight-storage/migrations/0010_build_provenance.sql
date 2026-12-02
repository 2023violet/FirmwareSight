-- D10b / ADR-0044 D4: which commit a stored build came from, as each source stated it.
--
-- Additive only. No earlier table is touched, renamed or re-keyed and no existing row changes. There is no
-- backfill (DR1): a build stored before this migration has no provenance row and reads as Unknown, never as
-- fresh.
--
-- The key is (build, source, commit), not (build, source) (ADR-0044 correction 2). A build is keyed by its
-- bytes, and a docs-only commit rebuilds byte-identical images, so one build may be declared or observed at
-- several commits. An embedded commit is part of the bytes, so a build has at most one; the storage API
-- writes no second.
--
-- Nothing here is a host path (AGENTS.md §7): a commit id, a configuration name and a hash.
-- `artifact_predates_head` is set on observed rows only: 1 when the image's modification time was earlier
-- than the HEAD commit's time when the build was recorded.
-- Rows follow their build: an edit is refused like every other stored fact, and deleting a build cascades.

CREATE TABLE build_provenance (
    build_id               TEXT    NOT NULL REFERENCES builds(id) ON DELETE CASCADE,
    source                 TEXT    NOT NULL
                                   CHECK (source IN ('embedded','declared-at-build','observed-at-record')),
    commit_id              TEXT    NOT NULL
                                   CHECK (length(commit_id) IN (40, 64) AND commit_id NOT GLOB '*[^0-9a-f]*'),
    dirty                  INTEGER CHECK (dirty IN (0, 1)),
    config_name            TEXT    CHECK (config_name IS NULL OR length(config_name) BETWEEN 1 AND 64),
    toolchain_sha256       TEXT    CHECK (toolchain_sha256 IS NULL OR length(toolchain_sha256) = 64),
    artifact_predates_head INTEGER CHECK (artifact_predates_head IN (0, 1)),
    CHECK (source = 'observed-at-record' OR artifact_predates_head IS NULL),
    PRIMARY KEY (build_id, source, commit_id)
);

CREATE INDEX idx_build_provenance_commit ON build_provenance(commit_id);

CREATE TRIGGER build_provenance_is_immutable
BEFORE UPDATE ON build_provenance
BEGIN
    SELECT RAISE(ABORT, 'build provenance is immutable');
END;
