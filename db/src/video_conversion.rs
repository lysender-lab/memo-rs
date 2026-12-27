use std::sync::Arc;

use memo::file::VideoConversionDto;
use memo::job::NewJobDto;
use snafu::ResultExt;
use turso::{Row, transaction::TransactionBehavior};

use crate::Result;
use crate::db_pool::DbPool;
use crate::error::{DbPrepareSnafu, DbStatementSnafu, DbTransactionSnafu};
use crate::file::finish_transaction;
use crate::job::JobRepo;
use crate::retry::{WRITE_ATTEMPTS, retry_contention};
use crate::turso_decode::{
    FromTursoRow, collect_row, opt_row_integer, opt_row_text, row_integer, row_text,
};
use crate::turso_params::{integer_param, text_param};

impl FromTursoRow for VideoConversionDto {
    fn from_row(row: &Row) -> Result<Self> {
        Ok(Self {
            id: row_text(row, 0)?,
            file_id: row_text(row, 1)?,
            external_job_id: opt_row_text(row, 2)?,
            error_message: opt_row_text(row, 3)?,
            created_at: row_integer(row, 4)?,
            updated_at: row_integer(row, 5)?,
            started_at: opt_row_integer(row, 6)?,
            completed_at: opt_row_integer(row, 7)?,
        })
    }
}

pub struct VideoConversionRepo {
    db_pool: Arc<DbPool>,
}

impl VideoConversionRepo {
    pub(crate) fn new(db_pool: Arc<DbPool>) -> Self {
        Self { db_pool }
    }

    pub async fn get(&self, id: &str) -> Result<Option<VideoConversionDto>> {
        let conn = self.db_pool.acquire().await?;
        let mut stmt = conn
            .prepare(
                "SELECT id, file_id, external_job_id, error_message, created_at, updated_at,
                        started_at, completed_at FROM video_conversions WHERE id = :id",
            )
            .await
            .context(DbPrepareSnafu)?;
        collect_row(stmt.query_row(vec![text_param(":id", id.to_owned())]).await)
    }

    /// Claim a processing video and schedule its check exactly once.
    pub async fn start(
        &self,
        id: &str,
        file_id: &str,
        external_job_id: &str,
        check: NewJobDto,
    ) -> Result<bool> {
        retry_contention(WRITE_ATTEMPTS, || async {
            let mut conn = self.db_pool.acquire().await?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Concurrent)
                .await
                .context(DbTransactionSnafu)?;
            let result = async {
                let now = chrono::Utc::now().timestamp();
                let claimed = tx
                    .execute(
                        "UPDATE files SET updated_at = :now
                         WHERE id = :file_id AND file_type = 'video' AND status = 'processing'
                           AND deleted_at IS NULL AND NOT EXISTS (
                               SELECT 1 FROM video_conversions WHERE file_id = :file_id
                           )",
                        vec![
                            integer_param(":now", now),
                            text_param(":file_id", file_id.to_owned()),
                        ],
                    )
                    .await
                    .context(DbStatementSnafu)?;
                if claimed == 0 {
                    return Ok(false);
                }
                tx.execute(
                    "INSERT INTO video_conversions
                     (id, file_id, external_job_id, created_at, updated_at, started_at)
                     VALUES (:id, :file_id, :external_job_id, :now, :now, :now)",
                    vec![
                        text_param(":id", id.to_owned()),
                        text_param(":file_id", file_id.to_owned()),
                        text_param(":external_job_id", external_job_id.to_owned()),
                        integer_param(":now", now),
                    ],
                )
                .await
                .context(DbStatementSnafu)?;
                JobRepo::enqueue_on(&tx, check.clone()).await?;
                Ok(true)
            }
            .await;
            finish_transaction(tx, result).await
        })
        .await
    }

    pub async fn complete(&self, conversion: &VideoConversionDto) -> Result<bool> {
        retry_contention(WRITE_ATTEMPTS, || async {
            let mut conn = self.db_pool.acquire().await?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Concurrent)
                .await
                .context(DbTransactionSnafu)?;
            let result = async {
                let now = chrono::Utc::now().timestamp();
                let activated = tx
                    .execute(
                        "UPDATE files SET status = 'active', updated_at = :now
                         WHERE id = :file_id AND file_type = 'video' AND status = 'processing'
                           AND deleted_at IS NULL AND EXISTS (
                               SELECT 1 FROM video_conversions
                               WHERE id = :id AND file_id = :file_id AND completed_at IS NULL
                           )",
                        vec![
                            integer_param(":now", now),
                            text_param(":file_id", conversion.file_id.clone()),
                            text_param(":id", conversion.id.clone()),
                        ],
                    )
                    .await
                    .context(DbStatementSnafu)?;
                if activated == 0 {
                    return Ok(false);
                }
                tx.execute(
                    "UPDATE video_conversions SET completed_at = :now, updated_at = :now
                     WHERE id = :id",
                    vec![
                        integer_param(":now", now),
                        text_param(":id", conversion.id.clone()),
                    ],
                )
                .await
                .context(DbStatementSnafu)?;
                Ok(true)
            }
            .await;
            finish_transaction(tx, result).await
        })
        .await
    }
}
