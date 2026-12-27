use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::state::AppState;
use memo::dir::DirMeta;
use memo::file::{FileDto, FileStatus};
use memo::job::{JobDto, NewJobDto};
use memo::utils::{IdPrefix, generate_prefixed_id};
use snafu::ResultExt;

pub(super) const LOGGER_JOB_TYPE: &str = "logger_job_handler";
pub(super) const CREATE_IMAGE_VERSIONS_JOB_TYPE: &str = "create_image_versions";
pub(super) const DELETE_FILE_JOB_TYPE: &str = "delete_file";
pub(super) const CLEANUP_FILE_JOB_TYPE: &str = "cleanup_file";
const CLEANUP_UPLOAD_JOB_TYPE: &str = "cleanup_upload";
const PROCESS_VIDEO_JOB_TYPE: &str = "process_video";
const CHECK_VIDEO_JOB_TYPE: &str = "check_video";
const VIDEO_CHECK_DELAY_SECONDS: i64 = 30;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CleanupUploadPayload {
    upload_id: String,
}

pub fn cleanup_upload_job(upload_id: String) -> NewJobDto {
    NewJobDto {
        job_type: CLEANUP_UPLOAD_JOB_TYPE.to_string(),
        payload: serde_json::to_string(&CleanupUploadPayload { upload_id })
            .expect("cleanup upload payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp(),
    }
}

async fn cleanup_upload_job_handler(
    uploads: &db::upload::UploadRepo,
    upload_id: &str,
    delete: impl AsyncFnOnce(&str) -> storage::Result<()>,
) -> crate::Result<()> {
    let cutoff = crate::cron::upload_cleanup_cutoff(chrono::Utc::now().timestamp());
    let Some(key) = uploads
        .claim_cleanup(upload_id, cutoff)
        .await
        .context(crate::error::DbSnafu)?
    else {
        return Ok(());
    };
    delete(&key).await.context(crate::error::StorageSnafu)?;
    uploads
        .delete_cleaning(upload_id)
        .await
        .context(crate::error::DbSnafu)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CleanupFilePayload {
    file_id: String,
}

pub fn cleanup_file_job(file_id: String) -> NewJobDto {
    NewJobDto {
        job_type: CLEANUP_FILE_JOB_TYPE.to_string(),
        payload: serde_json::to_string(&CleanupFilePayload { file_id })
            .expect("cleanup file payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp(),
    }
}

async fn cleanup_file_job_handler(state: &AppState, file_id: &str) -> crate::Result<()> {
    let cutoff = crate::cron::file_processing_cutoff(chrono::Utc::now().timestamp());
    let Some(file) = state
        .db
        .files
        .get(file_id)
        .await
        .context(crate::error::DbSnafu)?
    else {
        return Ok(());
    };
    if file.created_at > cutoff {
        return Ok(());
    }
    if file.status == FileStatus::Processing {
        if !state
            .db
            .files
            .claim_processing_cleanup(file_id, cutoff)
            .await
            .context(crate::error::DbSnafu)?
        {
            return Ok(());
        }
        state.file_cache.remove(file_id);
    } else if file.status != FileStatus::Cleaning {
        return Ok(());
    }

    if let Some(dir) = state
        .db
        .dirs
        .get(&file.dir_id)
        .await
        .context(crate::error::DbSnafu)?
    {
        let dir_meta = DirMeta {
            bucket_name: state.config.cloud.bucket.clone(),
            org_id: dir.org_id,
            dir_type: dir.dir_type,
            dir_name: dir.name,
        };
        if let Err(error) = state
            .storage_client
            .delete_processing_file(&dir_meta, &file)
            .await
        {
            warn!(%error, %file_id, "Unable to delete all processing file objects");
        }
    } else {
        warn!(%file_id, "Cannot clean up storage objects: directory not found");
    }
    state
        .db
        .files
        .delete_cleaning(file_id)
        .await
        .context(crate::error::DbSnafu)?;
    state.file_cache.remove(file_id);
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteFilePayload {
    file: FileDto,
    dir: DirMeta,
}

pub fn delete_file_job(file: FileDto, dir: DirMeta) -> NewJobDto {
    NewJobDto {
        job_type: DELETE_FILE_JOB_TYPE.to_string(),
        payload: serde_json::to_string(&DeleteFilePayload { file, dir })
            .expect("delete file payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp(),
    }
}

async fn delete_file_job_handler(
    state: &AppState,
    payload: &DeleteFilePayload,
) -> crate::Result<()> {
    info!("Deleting file: {}", &payload.file.id);
    state
        .db
        .files
        .delete(&payload.file.id)
        .await
        .context(crate::error::DbSnafu)?;
    state.file_cache.remove(&payload.file.id);
    state
        .storage_client
        .delete(&payload.dir, &payload.file)
        .await
        .context(crate::error::StorageSnafu)?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateImageVersionsPayload {
    file_id: String,
}

pub fn create_image_versions_job(file_id: String) -> NewJobDto {
    NewJobDto {
        job_type: CREATE_IMAGE_VERSIONS_JOB_TYPE.to_string(),
        payload: serde_json::to_string(&CreateImageVersionsPayload { file_id })
            .expect("image job payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp(),
    }
}

async fn create_image_versions_job_handler(state: &AppState, file_id: &str) -> crate::Result<()> {
    info!("Creating image versions for file: {}", file_id);
    crate::file::process_image_svc(state, file_id).await
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProcessVideoPayload {
    file_id: String,
}

pub fn process_video_job(file_id: String) -> NewJobDto {
    NewJobDto {
        job_type: PROCESS_VIDEO_JOB_TYPE.into(),
        payload: serde_json::to_string(&ProcessVideoPayload { file_id })
            .expect("process video payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp(),
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckVideoPayload {
    video_conversion_id: String,
}

fn check_video_job(video_conversion_id: String) -> NewJobDto {
    NewJobDto {
        job_type: CHECK_VIDEO_JOB_TYPE.into(),
        payload: serde_json::to_string(&CheckVideoPayload {
            video_conversion_id,
        })
        .expect("check video payload must serialize"),
        max_attempts: 3,
        available_at: chrono::Utc::now().timestamp() + VIDEO_CHECK_DELAY_SECONDS,
    }
}

async fn process_video_job_handler(state: &AppState, file_id: &str) -> crate::Result<()> {
    let id = generate_prefixed_id(IdPrefix::Conversion);
    let external_job_id = format!("dummy_{id}");
    // The repository checks file eligibility and deduplicates retries in the same transaction.
    state
        .db
        .video_conversions
        .start(&id, file_id, &external_job_id, check_video_job(id.clone()))
        .await
        .context(crate::error::DbSnafu)?;
    Ok(())
}

async fn check_video_job_handler(state: &AppState, id: &str) -> crate::Result<()> {
    let conversions = &state.db.video_conversions;
    let Some(conversion) = conversions.get(id).await.context(crate::error::DbSnafu)? else {
        return Ok(());
    };
    if conversion.completed_at.is_some() {
        return Ok(());
    }
    // Placeholder: assume the dummy conversion succeeded on the first check.
    if conversions
        .complete(&conversion)
        .await
        .context(crate::error::DbSnafu)?
    {
        state.file_cache.remove(&conversion.file_id);
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoggerJobPayload {
    pub message: String,
}

async fn logger_job_handler(message: &str) {
    info!("{}", message);
}

pub(super) async fn dispatch(state: &AppState, job: &JobDto) -> std::result::Result<(), String> {
    match job.job_type.as_str() {
        LOGGER_JOB_TYPE => {
            let payload: LoggerJobPayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid logger job payload".to_string())?;
            logger_job_handler(&payload.message).await;
            Ok(())
        }
        CREATE_IMAGE_VERSIONS_JOB_TYPE => {
            let payload: CreateImageVersionsPayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid image job payload".to_string())?;
            create_image_versions_job_handler(state, &payload.file_id)
                .await
                .map_err(|error| error.to_string())
        }
        PROCESS_VIDEO_JOB_TYPE => {
            let payload: ProcessVideoPayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid process video job payload".to_string())?;
            process_video_job_handler(state, &payload.file_id)
                .await
                .map_err(|error| error.to_string())
        }
        CHECK_VIDEO_JOB_TYPE => {
            let payload: CheckVideoPayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid check video job payload".to_string())?;
            check_video_job_handler(state, &payload.video_conversion_id)
                .await
                .map_err(|error| error.to_string())
        }
        DELETE_FILE_JOB_TYPE => {
            let payload: DeleteFilePayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid delete file job payload".to_string())?;
            delete_file_job_handler(state, &payload)
                .await
                .map_err(|error| error.to_string())
        }
        CLEANUP_FILE_JOB_TYPE => {
            let payload: CleanupFilePayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid cleanup file job payload".to_string())?;
            cleanup_file_job_handler(state, &payload.file_id)
                .await
                .map_err(|error| error.to_string())
        }
        CLEANUP_UPLOAD_JOB_TYPE => {
            let payload: CleanupUploadPayload = serde_json::from_str(&job.payload)
                .map_err(|_| "Invalid cleanup upload job payload".to_string())?;
            cleanup_upload_job_handler(&state.db.uploads, &payload.upload_id, async |key| {
                state
                    .storage_client
                    .delete_upload(&state.config.cloud.bucket, key)
                    .await
            })
            .await
            .map_err(|error| error.to_string())
        }
        _ => Err("Unknown job type".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use memo::dir::DirType;
    use memo::file::{FileStatus, FileType};

    #[test]
    fn check_video_is_delayed_and_references_the_conversion() {
        let before = chrono::Utc::now().timestamp();
        let job = check_video_job("con_123".into());
        assert_eq!(job.job_type, "check_video");
        assert!((before + 30..=chrono::Utc::now().timestamp() + 30).contains(&job.available_at));
        let payload: CheckVideoPayload = serde_json::from_str(&job.payload).unwrap();
        assert_eq!(payload.video_conversion_id, "con_123");
    }

    #[test]
    fn upload_cleanup_payload_only_contains_the_reservation_id() {
        let job = cleanup_upload_job("upload-123".into());
        let payload: CleanupUploadPayload = serde_json::from_str(&job.payload).unwrap();
        assert_eq!(job.job_type, "cleanup_upload");
        assert_eq!(payload.upload_id, "upload-123");
        assert_eq!(job.max_attempts, 3);
    }

    #[tokio::test]
    async fn upload_cleanup_retries_storage_failure_and_skips_completed_jobs() {
        use memo::file::{UploadDto, UploadStatus};

        let dir = std::env::temp_dir().join(format!("memo-upload-{}", memo::utils::generate_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("uploads.db");
        let conn = db::db::create_db_pool(&path).await.unwrap();
        for sql in include_str!("../../../db/db/migrations/memo/15-create-uploads.sql").split(';') {
            if !sql.trim().is_empty() {
                conn.execute(sql.trim(), ()).await.unwrap();
            }
        }
        drop(conn);
        let db = db::create_db_mapper(&path, 2).await.unwrap();
        let repo = &db.uploads;
        let upload = UploadDto {
            id: "upload".into(),
            org_id: "org".into(),
            dir_id: "dir".into(),
            original_filename: "photo.jpg".into(),
            filename: "stored.jpg".into(),
            content_type: "image/jpeg".into(),
            size: 10,
            storage_key: "org/photos/album/orig/stored.jpg".into(),
            status: UploadStatus::Pending,
            created_at: 100,
            expires_at: 3700,
        };
        repo.reserve(&upload).await.unwrap();
        let result = cleanup_upload_job_handler(repo, &upload.id, async |key| {
            assert_eq!(key, upload.storage_key);
            Err(storage::Error::Forbidden {
                msg: "access denied".into(),
            })
        })
        .await;
        assert!(matches!(result, Err(crate::Error::Storage { .. })));
        let saved = repo.get(&upload.id).await.unwrap().unwrap();
        assert_eq!(saved.status, UploadStatus::Cleaning);
        cleanup_upload_job_handler(repo, &upload.id, async |key| {
            assert_eq!(key, upload.storage_key);
            Ok(())
        })
        .await
        .unwrap();
        assert!(repo.get(&upload.id).await.unwrap().is_none());
        cleanup_upload_job_handler(repo, &upload.id, async |_| panic!("duplicate deletion"))
            .await
            .unwrap();
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn image_job_has_expected_payload_and_defaults() {
        let job = create_image_versions_job("file-123".to_string());
        let payload: CreateImageVersionsPayload = serde_json::from_str(&job.payload).unwrap();
        assert_eq!(job.job_type, "create_image_versions");
        assert_eq!(payload.file_id, "file-123");
        assert_eq!(job.max_attempts, 3);
    }

    #[test]
    fn cleanup_job_has_expected_payload_and_defaults() {
        let job = cleanup_file_job("file-123".to_string());
        let payload: CleanupFilePayload = serde_json::from_str(&job.payload).unwrap();
        assert_eq!(job.job_type, "cleanup_file");
        assert_eq!(payload.file_id, "file-123");
        assert_eq!(job.max_attempts, 3);
    }

    #[test]
    fn delete_job_preserves_storage_metadata() {
        let file = FileDto {
            id: "file-123".into(),
            org_id: "org-123".into(),
            dir_id: "dir-123".into(),
            file_type: FileType::File,
            status: FileStatus::Inactive,
            name: "example.txt".into(),
            filename: "stored.txt".into(),
            content_type: "text/plain".into(),
            size: 10,
            url: None,
            img_versions: None,
            img_taken_at: None,
            created_at: 1,
            updated_at: 2,
        };
        let dir = DirMeta {
            bucket_name: "bucket".into(),
            org_id: "org-123".into(),
            dir_type: DirType::Documents,
            dir_name: "documents".into(),
        };
        let job = delete_file_job(file, dir);
        let payload: DeleteFilePayload = serde_json::from_str(&job.payload).unwrap();
        assert_eq!(job.job_type, "delete_file");
        assert_eq!(job.max_attempts, 3);
        assert_eq!(payload.file.id, "file-123");
        assert_eq!(payload.file.filename, "stored.txt");
        assert_eq!(payload.dir.bucket_name, "bucket");
        assert_eq!(payload.dir.dir_type, DirType::Documents);
    }
}
