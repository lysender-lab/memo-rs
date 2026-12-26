use std::path::Path;
use std::time::SystemTime;

use memo::dir::DirMeta;
use memo::file::FileDto;

use crate::Result;
use crate::providers::AwsStorageProvider;

#[derive(Debug, Clone)]
pub struct DownloadedFile {
    pub upload_dir: std::path::PathBuf,
    pub name: String,
    pub filename: String,
    pub content_type: String,
    pub path: std::path::PathBuf,
    pub size: i64,
}

pub struct DownloadRequest<'a> {
    pub bucket_name: &'a str,
    pub org_id: &'a str,
    pub dir_type: &'a str,
    pub dir_name: &'a str,
    pub version: &'a str,
    pub orig_filename: &'a str,
    pub new_filename: &'a str,
    pub content_type: &'a str,
    pub upload_dir: &'a Path,
}

pub struct UploadUrlRequest<'a> {
    pub bucket_name: &'a str,
    pub storage_key: &'a str,
    pub content_type: &'a str,
    pub deadline: SystemTime,
}

pub enum ProviderClient {
    Aws(AwsStorageProvider),
}

impl ProviderClient {
    pub async fn upload(&self, dir: &DirMeta, source_dir: &Path, file: &FileDto) -> Result<()> {
        match self {
            Self::Aws(provider) => provider.upload(dir, source_dir, file).await,
        }
    }

    pub async fn reupload_original(
        &self,
        dir: &DirMeta,
        filename: &str,
        local_path: &Path,
        verified_content_type: &str,
    ) -> Result<()> {
        match self {
            Self::Aws(provider) => {
                provider
                    .reupload_original(dir, filename, local_path, verified_content_type)
                    .await
            }
        }
    }

    pub async fn download(&self, req: DownloadRequest<'_>) -> Result<DownloadedFile> {
        match self {
            Self::Aws(provider) => provider.download(req).await,
        }
    }

    pub async fn delete_upload(&self, bucket: &str, key: &str) -> Result<()> {
        match self {
            Self::Aws(provider) => provider.delete_object_by_path(bucket, key).await,
        }
    }

    pub async fn delete(&self, dir: &DirMeta, file: &FileDto) -> Result<()> {
        match self {
            Self::Aws(provider) => provider.delete(dir, file).await,
        }
    }

    pub async fn delete_processing_file(&self, dir: &DirMeta, file: &FileDto) -> Result<()> {
        match self {
            Self::Aws(provider) => provider.delete_processing_file(dir, file).await,
        }
    }

    pub async fn attach_urls(&self, dir: &DirMeta, files: Vec<FileDto>) -> Result<Vec<FileDto>> {
        match self {
            Self::Aws(provider) => provider.attach_urls(dir, files).await,
        }
    }

    pub async fn attach_url(&self, dir: &DirMeta, file: FileDto) -> Result<FileDto> {
        match self {
            Self::Aws(provider) => provider.attach_url(dir, file).await,
        }
    }

    pub async fn generate_download_url(
        &self,
        bucket_name: &str,
        storage_key: &str,
    ) -> Result<String> {
        match self {
            Self::Aws(provider) => {
                provider
                    .generate_download_url(bucket_name, storage_key)
                    .await
            }
        }
    }

    pub async fn generate_upload_url(&self, req: UploadUrlRequest<'_>) -> Result<String> {
        match self {
            Self::Aws(provider) => provider.generate_upload_url(req).await,
        }
    }
}
