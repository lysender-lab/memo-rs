CREATE TABLE video_conversions (
    id TEXT PRIMARY KEY,
    file_id TEXT NOT NULL,
    external_job_id TEXT NULL DEFAULT NULL,
    error_message TEXT NULL DEFAULT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    started_at INTEGER NULL DEFAULT NULL,
    completed_at INTEGER NULL DEFAULT NULL,
    FOREIGN KEY (file_id) REFERENCES files(id)
) STRICT;

CREATE UNIQUE INDEX idx_video_conversions_file_id
    ON video_conversions(file_id);
