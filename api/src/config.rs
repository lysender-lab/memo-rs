use serde::Deserialize;
use snafu::{ResultExt, ensure};
use std::{env, path::PathBuf};

use crate::error::{ConfigSnafu, UploadDirSnafu};
use crate::{Error, Result};

#[derive(Debug, Clone)]
pub struct Config {
    pub jwt_secret: String,
    pub notes_master_key: String,
    pub upload_dir: PathBuf,
    pub cloud: CloudConfig,
    pub server: ServerConfig,
    pub db: DbConfig,
    pub auth: AuthConfig,
    pub job_workers: usize,
}

#[derive(Debug, Clone)]
pub struct CloudConfig {
    pub aws_access_key_id: String,
    pub aws_secret_access_key: String,
    pub aws_region: String,
    pub bucket: String,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub address: String,
}

#[derive(Debug, Clone)]
pub struct DbConfig {
    pub dir: PathBuf,
    pub pool_size: usize,
}

const DEFAULT_DB_POOL_SIZE: usize = 4;

#[derive(Debug, Clone, Deserialize)]
pub struct AuthConfig {
    pub api_url: String,
}

impl Config {
    pub fn build() -> Result<Self> {
        let db_dir = PathBuf::from(required_env("DATABASE_DIR")?);

        ensure!(
            db_dir.exists(),
            ConfigSnafu {
                msg: "Database directory does not exist.".to_string()
            }
        );

        let pool_size = optional_env("DATABASE_POOL_SIZE")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(DEFAULT_DB_POOL_SIZE);

        let job_workers = match optional_env("JOB_WORKERS") {
            Some(value) => value.parse::<usize>().map_err(|_| Error::Config {
                msg: "JOB_WORKERS must be a non-negative integer.".to_string(),
            })?,
            None => 0,
        };

        ensure!(
            job_workers >= 1,
            ConfigSnafu {
                msg: "Job workers must be be at least 1.".to_string()
            }
        );

        let config = Config {
            jwt_secret: required_env("JWT_SECRET")?,
            notes_master_key: required_env("NOTES_MASTER_KEY")?,
            upload_dir: PathBuf::from(required_env("UPLOAD_DIR")?),
            cloud: CloudConfig {
                aws_access_key_id: required_env("AWS_ACCESS_KEY_ID")?,
                aws_secret_access_key: required_env("AWS_SECRET_ACCESS_KEY")?,
                aws_region: required_env("AWS_REGION")?,
                bucket: required_env("AWS_S3_BUCKET")?,
            },
            server: ServerConfig {
                address: required_env("SERVER_ADDRESS")?,
            },
            db: DbConfig {
                dir: db_dir,
                pool_size,
            },
            auth: AuthConfig {
                api_url: required_env("AUTH_API_BASE_URL")?,
            },
            job_workers,
        };

        // Validate config values
        ensure!(
            !config.jwt_secret.is_empty(),
            ConfigSnafu {
                msg: "Jwt secret is required.".to_string()
            }
        );

        ensure!(
            !config.notes_master_key.is_empty(),
            ConfigSnafu {
                msg: "Notes master key is required.".to_string()
            }
        );

        ensure!(
            config.notes_master_key.len() > 20,
            ConfigSnafu {
                msg: "Notes master key is too short.".to_string()
            }
        );

        ensure!(
            !config.cloud.aws_access_key_id.is_empty(),
            ConfigSnafu {
                msg: "AWS access key id is required.".to_string()
            }
        );

        ensure!(
            !config.cloud.aws_secret_access_key.is_empty(),
            ConfigSnafu {
                msg: "AWS secret access key is required.".to_string()
            }
        );

        ensure!(
            !config.cloud.aws_region.is_empty(),
            ConfigSnafu {
                msg: "AWS region is required.".to_string()
            }
        );

        ensure!(
            config.upload_dir.exists(),
            ConfigSnafu {
                msg: "Upload directory does not exist.".to_string()
            }
        );

        let upload_dir = config.upload_dir.clone().join("tmp");
        std::fs::create_dir_all(&upload_dir).context(UploadDirSnafu)?;

        Ok(config)
    }
}

fn required_env(name: &str) -> Result<String> {
    match env::var(name) {
        Ok(val) => Ok(val),
        Err(_) => Err(Error::Config {
            msg: format!("{} is required.", name),
        }),
    }
}

fn optional_env(name: &str) -> Option<String> {
    match env::var(name) {
        Ok(val) if !val.trim().is_empty() => Some(val),
        _ => None,
    }
}
