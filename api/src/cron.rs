use std::time::Duration;

use snafu::ResultExt;
use tokio_cron_scheduler::{Job, JobScheduler};
use tracing::{info, warn};

use crate::{Result, error::CronSnafu, state::AppState};

const CLEANUP_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const JOB_RETENTION_SECONDS: i64 = 7 * 24 * 60 * 60;
const FILE_PROCESSING_TIMEOUT_SECONDS: i64 = 4 * 60 * 60;

pub async fn start(state: AppState) -> Result<JobScheduler> {
    let scheduler = JobScheduler::new().await.context(CronSnafu)?;
    let job_cleanup_state = state.clone();
    let file_cleanup_state = state.clone();
    let upload_cleanup_state = state;

    // Cleanup finished jobs
    let cleanup_queue_job = Job::new_repeated_async(CLEANUP_INTERVAL, move |_id, _scheduler| {
        Box::pin(cleanup_finished_jobs_handler(job_cleanup_state.clone()))
    })
    .context(CronSnafu)?;
    scheduler.add(cleanup_queue_job).await.context(CronSnafu)?;

    let cleanup_file_job =
        Job::new_repeated_async(Duration::from_secs(60 * 60), move |_id, _scheduler| {
            Box::pin(cleanup_file_processing_handler(file_cleanup_state.clone()))
        })
        .context(CronSnafu)?;
    scheduler.add(cleanup_file_job).await.context(CronSnafu)?;

    let cleanup_upload_job =
        Job::new_repeated_async(Duration::from_secs(60 * 60), move |_id, _scheduler| {
            Box::pin(cleanup_uploads_handler(upload_cleanup_state.clone()))
        })
        .context(CronSnafu)?;
    scheduler.add(cleanup_upload_job).await.context(CronSnafu)?;

    scheduler.start().await.context(CronSnafu)?;
    Ok(scheduler)
}

pub(crate) fn upload_cleanup_cutoff(now: i64) -> i64 {
    now.saturating_sub(4 * 60 * 60)
}

async fn cleanup_uploads_handler(state: AppState) {
    let cutoff = upload_cleanup_cutoff(chrono::Utc::now().timestamp());
    match state.db.uploads.list_stale_ids(cutoff).await {
        Ok(ids) => {
            for id in ids {
                let job = crate::job::cleanup_upload_job(id.clone());
                if let Err(error) = crate::job::enqueue(&state.db, job).await {
                    warn!(%error, upload_id = %id, "Unable to enqueue upload cleanup");
                }
            }
        }
        Err(error) => warn!(%error, "Unable to find stale uploads"),
    }
}

fn cleanup_cutoff(now: i64) -> i64 {
    now.saturating_sub(JOB_RETENTION_SECONDS)
}

async fn cleanup_finished_jobs_handler(state: AppState) {
    let cutoff = cleanup_cutoff(chrono::Utc::now().timestamp());
    match state.db.jobs.delete_finished_before(cutoff).await {
        Ok(deleted) => info!(deleted, "Finished job cleanup completed"),
        Err(error) => warn!(%error, "Unable to clean up finished jobs"),
    }
}

pub(crate) fn file_processing_cutoff(now: i64) -> i64 {
    now.saturating_sub(FILE_PROCESSING_TIMEOUT_SECONDS)
}

async fn cleanup_file_processing_handler(state: AppState) {
    let cutoff = file_processing_cutoff(chrono::Utc::now().timestamp());
    match state.db.files.list_stale_processing_ids(cutoff).await {
        Ok(ids) => {
            for id in ids {
                if let Err(error) =
                    crate::job::enqueue(&state.db, crate::job::cleanup_file_job(id.clone())).await
                {
                    warn!(%error, file_id = %id, "Unable to enqueue processing file cleanup");
                }
            }
        }
        Err(error) => warn!(%error, "Unable to find stale processing files"),
    }
}

pub async fn shutdown(mut scheduler: JobScheduler) -> Result<()> {
    scheduler.shutdown().await.context(CronSnafu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_processing_cutoff_is_four_hours_before_now() {
        assert_eq!(file_processing_cutoff(1_000_000), 985_600);
    }

    #[test]
    fn upload_cleanup_cutoff_is_four_hours_before_now() {
        assert_eq!(upload_cleanup_cutoff(1_000_000), 985_600);
    }

    #[test]
    fn cleanup_cutoff_is_seven_days_before_now() {
        assert_eq!(cleanup_cutoff(1_000_000), 1_000_000 - 7 * 24 * 60 * 60);
    }
}
