use serde::{Deserialize, Serialize};
use std::{path::PathBuf, str::FromStr};
use validator::Validate;

pub const ORIGINAL_PATH: &str = "orig";
pub const ALLOWED_IMAGE_TYPES: [&str; 6] = [
    "image/jpeg",
    "image/pjpeg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/avif",
];

// Browser-provided metadata only; this does not inspect the uploaded bytes.
const VIDEO_FORMATS: &[(&str, &[&str])] = &[
    (".mp4", &["video/mp4", "video/x-m4v"]),
    (".mov", &["video/quicktime", "video/mov"]),
    (".m4v", &["video/x-m4v", "video/mp4"]),
    (".avi", &["video/x-msvideo", "video/avi", "video/msvideo"]),
    (".mkv", &["video/x-matroska", "video/matroska"]),
    (".webm", &["video/webm"]),
    (".mpeg", &["video/mpeg"]),
    (".mpg", &["video/mpeg"]),
    (".3gp", &["video/3gpp", "video/3gp"]),
    (".3g2", &["video/3gpp2", "video/3g2"]),
    (".wmv", &["video/x-ms-wmv"]),
    (".flv", &["video/x-flv", "video/flv"]),
    (".m2ts", &["video/mp2t", "video/vnd.dlna.mpeg-tts"]),
    (".mts", &["video/mp2t", "video/vnd.dlna.mpeg-tts"]),
];

pub fn video_extensions() -> impl Iterator<Item = &'static str> {
    VIDEO_FORMATS.iter().map(|&(extension, _)| extension)
}

pub fn is_allowed_video(filename: &str, content_type: &str) -> bool {
    let Some((stem, extension)) = filename.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && VIDEO_FORMATS.iter().any(|(suffix, types)| {
            suffix[1..].eq_ignore_ascii_case(extension)
                && (content_type.eq_ignore_ascii_case("application/octet-stream")
                    || types
                        .iter()
                        .any(|mime| mime.eq_ignore_ascii_case(content_type)))
        })
}

/// Maximum image dimension before creating a preview version
pub const MAX_DIMENSION: u32 = 1000;
pub const MAX_PREVIEW_DIMENSION: u32 = 2000;
pub const MAX_THUMB_DIMENSION: u32 = 200;

pub const MAX_FILE_SIZE: i64 = 2147483648; // 2GB

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
pub enum FileType {
    File,
    Image,
    Video,
    Note,
}

impl TryFrom<&str> for FileType {
    type Error = String;

    fn try_from(value: &str) -> core::result::Result<Self, Self::Error> {
        match value {
            "file" => Ok(Self::File),
            "image" => Ok(Self::Image),
            "video" => Ok(Self::Video),
            "note" => Ok(Self::Note),
            _ => Err(format!("Invalid file type: {value}")),
        }
    }
}

impl core::fmt::Display for FileType {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            Self::File => write!(f, "{}", "file"),
            Self::Image => write!(f, "{}", "image"),
            Self::Video => write!(f, "{}", "video"),
            Self::Note => write!(f, "{}", "note"),
        }
    }
}

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
pub enum FileStatus {
    Active,
    Uploading,
    Processing,
    Cleaning,
    Inactive,
}

impl TryFrom<&str> for FileStatus {
    type Error = String;

    fn try_from(value: &str) -> core::result::Result<Self, Self::Error> {
        match value {
            "active" => Ok(Self::Active),
            "uploading" => Ok(Self::Uploading),
            "processing" => Ok(Self::Processing),
            "cleaning" => Ok(Self::Cleaning),
            "inactive" => Ok(Self::Inactive),
            _ => Err(format!("Invalid file status: {value}")),
        }
    }
}

impl core::fmt::Display for FileStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        f.write_str(match self {
            Self::Active => "active",
            Self::Uploading => "uploading",
            Self::Processing => "processing",
            Self::Cleaning => "cleaning",
            Self::Inactive => "inactive",
        })
    }
}

#[cfg(test)]
mod video_tests {
    use super::*;

    #[test]
    fn accepts_video_aliases_and_unknown_browser_types() {
        assert!(is_allowed_video("IMG_1234.MOV", "video/quicktime"));
        assert!(is_allowed_video("clip.m4v", "video/mp4"));
        for extension in video_extensions() {
            assert!(is_allowed_video(
                &format!("trip.2026{extension}"),
                "application/octet-stream"
            ));
        }
    }

    #[test]
    fn requires_matching_video_metadata() {
        for (name, mime) in [
            ("movie.mp4.exe", "video/mp4"),
            ("photo.jpg", "image/jpeg"),
            ("movie.mp4", "image/jpeg"),
            ("movie.mp4", "video/webm"),
            ("movie", "video/mp4"),
            (".mp4", "video/mp4"),
        ] {
            assert!(!is_allowed_video(name, mime));
        }
    }
}

#[cfg(test)]
mod file_status_tests {
    use super::FileStatus;

    #[test]
    fn database_values_round_trip() {
        for (status, value) in [
            (FileStatus::Active, "active"),
            (FileStatus::Uploading, "uploading"),
            (FileStatus::Processing, "processing"),
            (FileStatus::Cleaning, "cleaning"),
            (FileStatus::Inactive, "inactive"),
        ] {
            assert_eq!(status.to_string(), value);
            assert_eq!(FileStatus::try_from(value), Ok(status));
        }
        assert!(FileStatus::try_from("unknown").is_err());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoConversionDto {
    pub id: String,
    pub file_id: String,
    pub external_job_id: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDto {
    pub id: String,
    pub org_id: String,
    pub dir_id: String,
    pub file_type: FileType,
    pub status: FileStatus,
    pub name: String,
    pub filename: String,
    pub content_type: String,
    pub size: i64,

    // Only available on non-image files
    pub url: Option<String>,

    // Only available for image files, main url is in orig version
    pub img_versions: Option<Vec<ImgVersionDto>>,
    pub img_taken_at: Option<i64>,

    pub created_at: i64,
    pub updated_at: i64,
}

impl FileDto {
    pub fn is_regular_file(&self) -> bool {
        self.file_type == FileType::Image
    }

    pub fn is_image(&self) -> bool {
        self.file_type == FileType::Image
    }

    pub fn is_video(&self) -> bool {
        self.file_type == FileType::Video
    }

    pub fn is_note(&self) -> bool {
        self.file_type == FileType::Note
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadDto {
    pub id: String,
    pub org_id: String,
    pub dir_id: String,
    pub original_filename: String,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub storage_key: String,
    pub status: UploadStatus,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
pub enum UploadStatus {
    Pending,
    Cleaning,
}

impl TryFrom<&str> for UploadStatus {
    type Error = String;

    fn try_from(value: &str) -> core::result::Result<Self, Self::Error> {
        match value {
            "pending" => Ok(Self::Pending),
            "cleaning" => Ok(Self::Cleaning),
            _ => Err(format!("Invalid file type: {value}")),
        }
    }
}

impl core::fmt::Display for UploadStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            Self::Pending => write!(f, "{}", "pending"),
            Self::Cleaning => write!(f, "{}", "cleaning"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImgDimension {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ImgVersion {
    #[serde(rename = "orig")]
    Original,

    #[serde(rename = "prev")]
    Preview,

    #[serde(rename = "thumb")]
    Thumbnail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImgVersionDto {
    pub version: ImgVersion,
    pub dimension: ImgDimension,
    pub url: Option<String>,
}

impl ImgVersionDto {
    pub fn to_path(&self, prefix: &PathBuf, filename: &str) -> PathBuf {
        prefix.clone().join(self.version.to_string()).join(filename)
    }
}

/// Convert ImgVersionDto to String
impl core::fmt::Display for ImgVersionDto {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(
            f,
            "{}:{}x{}",
            self.version, self.dimension.width, self.dimension.height
        )
    }
}

/// Convert a string into ImgVersionDto
impl FromStr for ImgVersionDto {
    type Err = String;

    /// Parse string like "orig:200x400" into ImgVersionDto without the url part
    fn from_str(s: &str) -> core::result::Result<Self, Self::Err> {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 2 {
            return Err("Invalid image version dto".to_string());
        }

        let version = ImgVersion::try_from(parts[0])?;
        let dimension = parts[1]
            .split('x')
            .filter_map(|s| s.parse::<u32>().ok())
            .collect::<Vec<u32>>();

        if dimension.len() != 2 {
            return Err("Invalid image dimension".to_string());
        }

        Ok(Self {
            version,
            dimension: ImgDimension {
                width: dimension[0],
                height: dimension[1],
            },
            url: None,
        })
    }
}

/// Convert ImgVersion to String
impl core::fmt::Display for ImgVersion {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            Self::Original => write!(f, "{}", "orig"),
            Self::Preview => write!(f, "{}", "prev"),
            Self::Thumbnail => write!(f, "{}", "thumb"),
        }
    }
}

/// Convert from &str to ImgVersion
impl TryFrom<&str> for ImgVersion {
    type Error = String;

    fn try_from(value: &str) -> core::result::Result<Self, Self::Error> {
        match value {
            "orig" => Ok(Self::Original),
            "prev" => Ok(Self::Preview),
            "thumb" => Ok(Self::Thumbnail),
            _ => Err(format!("Invalid image version: {}", value)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct RemoteUploadDto {
    #[validate(length(min = 1))]
    pub filename: String,

    #[validate(length(min = 1))]
    pub content_type: String,

    #[validate(range(min = 1, max = MAX_FILE_SIZE))]
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct SignedRemoteUploadDto {
    #[validate(length(min = 1))]
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedFileUploadDto {
    pub upload_id: String,
    pub orig_filename: String,
    pub new_filename: String,
    pub content_type: String,
    pub size: i64,
    pub url: String,
    pub token: String,
}
