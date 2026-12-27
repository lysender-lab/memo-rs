use askama::Template;
use axum::extract::Query;
use axum::http::StatusCode;
use axum::{Extension, body::Body, extract::State, response::Response};
use axum::{Form, Json};
use chrono::{DateTime, Utc};
use memo::dir::DirType;
use snafu::ResultExt;
use urlencoding::encode;

use crate::models::ListFilesParams;
use crate::models::tokens::TokenFormData;
use crate::services::files::{
    CommitUploadPayload, Photo, PrepareUploadPayload, add_file_svc, delete_file_svc,
    list_files_svc, list_photos_svc, prepare_upload_svc,
};
use crate::{
    Error, Result,
    ctx::Ctx,
    error::{ErrorInfo, ResponseBuilderSnafu, TemplateSnafu},
    models::{Pref, TemplateData},
    run::AppState,
    services::token::create_csrf_token,
    web::{Action, Resource, enforce_policy},
};
use memo::dir::DirDto;
use memo::file::{FileDto, SignedFileUploadDto, is_allowed_video, video_extensions};
use memo::pagination::PaginatedMeta;

use super::document_whitelist::document_allowed_exts_attr;
use super::handle_error_message;

#[derive(Template)]
#[template(path = "widgets/photo_grid.html")]
struct PhotoGridTemnplate {
    theme: String,
    dir: DirDto,
    photos: Vec<Photo>,
    meta: Option<PaginatedMeta>,
    error_message: Option<String>,
    next_page: Option<i64>,
    last_item: String,
}

#[derive(Clone)]
struct FileRowView {
    id: String,
    name: String,
    size_text: String,
    uploaded_at_text: String,
    icon_class: String,
    url: Option<String>,
}

#[derive(Template)]
#[template(path = "widgets/file_table.html")]
struct FileListingTemplate {
    dir: DirDto,
    files: Vec<FileRowView>,
    has_files: bool,
    meta: Option<PaginatedMeta>,
    error_message: Option<String>,
    next_page: Option<i64>,
    keyword_query: String,
    last_item: String,
}

fn format_file_size(size: i64) -> String {
    if size < 1024 {
        return format!("{} B", size);
    }

    let kb = size as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }

    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{mb:.1} MB");
    }

    let gb = mb / 1024.0;
    format!("{gb:.1} GB")
}

fn format_uploaded_at(ts: i64) -> String {
    let Some(dt) = DateTime::from_timestamp(ts, 0) else {
        return "-".to_string();
    };

    dt.with_timezone(&Utc)
        .format("%Y-%m-%d %H:%M UTC")
        .to_string()
}

fn file_icon_class(file: &FileDto) -> &'static str {
    let lower = file.name.to_lowercase();
    let content_type = file.content_type.as_str();

    if content_type == "application/pdf" || lower.ends_with(".pdf") {
        return "fa-file-pdf";
    }

    if content_type.contains("word") || lower.ends_with(".doc") || lower.ends_with(".docx") {
        return "fa-file-word";
    }

    if content_type.contains("sheet") || lower.ends_with(".xls") || lower.ends_with(".xlsx") {
        return "fa-file-excel";
    }

    if content_type.contains("presentation") || lower.ends_with(".ppt") || lower.ends_with(".pptx")
    {
        return "fa-file-powerpoint";
    }

    if content_type.starts_with("text/") || lower.ends_with(".txt") || lower.ends_with(".md") {
        return "fa-file-lines";
    }

    if content_type.contains("zip")
        || lower.ends_with(".zip")
        || lower.ends_with(".rar")
        || lower.ends_with(".7z")
        || lower.ends_with(".tar")
        || lower.ends_with(".gz")
    {
        return "fa-file-zipper";
    }

    if content_type.starts_with("audio/") {
        return "fa-file-audio";
    }

    if file.is_video() || content_type.starts_with("video/") {
        return "fa-file-video";
    }

    if content_type.starts_with("image/") {
        return "fa-file-image";
    }

    "fa-file"
}

pub async fn file_listing_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    Query(query): Query<ListFilesParams>,
    State(state): State<AppState>,
) -> Result<Response<Body>> {
    let actor = ctx.actor();
    enforce_policy(actor, Resource::File, Action::Read)?;

    let dir_id = dir.id.clone();
    let dir_type = dir.dir_type.clone();

    let mut tpl = FileListingTemplate {
        dir,
        files: Vec::new(),
        has_files: false,
        meta: None,
        error_message: None,
        next_page: None,
        keyword_query: encode(query.keyword.as_deref().unwrap_or("")).into_owned(),
        last_item: "".to_string(),
    };

    let auth_token = ctx.token().expect("token is required");
    let result = list_files_svc(&state, auth_token, &dir_type, &dir_id, &query).await;

    match result {
        Ok(listing) => {
            tpl.files = listing
                .data
                .iter()
                .map(|file| FileRowView {
                    id: file.id.clone(),
                    name: file.name.clone(),
                    size_text: format_file_size(file.size),
                    uploaded_at_text: format_uploaded_at(file.created_at),
                    icon_class: file_icon_class(file).to_string(),
                    url: file.url.clone(),
                })
                .collect();
            tpl.has_files = !tpl.files.is_empty();

            if listing.meta.total_pages > listing.meta.page as i64 {
                tpl.next_page = Some(listing.meta.page as i64 + 1);
            }

            if let Some(file) = tpl.files.last() {
                tpl.last_item = file.id.clone();
            }
            tpl.meta = Some(listing.meta);

            Ok(Response::builder()
                .status(200)
                .body(Body::from(tpl.render().context(TemplateSnafu)?))
                .context(ResponseBuilderSnafu)?)
        }
        Err(err) => {
            let error_info = ErrorInfo::from(&err);
            tpl.error_message = Some(error_info.message);

            Ok(Response::builder()
                .status(error_info.status_code)
                .body(Body::from(tpl.render().context(TemplateSnafu)?))
                .context(ResponseBuilderSnafu)?)
        }
    }
}

pub async fn photo_listing_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(pref): Extension<Pref>,
    Extension(dir): Extension<DirDto>,
    Query(query): Query<ListFilesParams>,
    State(state): State<AppState>,
) -> Result<Response<Body>> {
    let actor = ctx.actor();
    enforce_policy(actor, Resource::File, Action::Read)?;

    let dir_id = dir.id.clone();
    let dir_type = dir.dir_type.clone();

    let mut tpl = PhotoGridTemnplate {
        theme: pref.theme,
        dir: dir,
        photos: Vec::new(),
        meta: None,
        error_message: None,
        next_page: None,
        last_item: "".to_string(),
    };

    let auth_token = ctx.token().expect("token is required");
    let result = list_photos_svc(&state, auth_token, &dir_type, &dir_id, &query).await;

    match result {
        Ok(listing) => {
            tpl.photos = listing.data;

            if listing.meta.total_pages > listing.meta.page as i64 {
                tpl.next_page = Some(listing.meta.page as i64 + 1);
            }

            // Get the last item
            if let Some(photo) = tpl.photos.last() {
                tpl.last_item = photo.id.clone();
            }
            tpl.meta = Some(listing.meta);

            Ok(Response::builder()
                .status(200)
                .body(Body::from(tpl.render().context(TemplateSnafu)?))
                .context(ResponseBuilderSnafu)?)
        }
        Err(err) => {
            let error_info = ErrorInfo::from(&err);
            tpl.error_message = Some(error_info.message);

            Ok(Response::builder()
                .status(error_info.status_code)
                .body(Body::from(tpl.render().context(TemplateSnafu)?))
                .context(ResponseBuilderSnafu)?)
        }
    }
}

#[derive(Template)]
#[template(path = "pages/upload_photos.html")]
struct UploadPhotosPageTemplate {
    t: TemplateData,
    dir: DirDto,
    token: String,
}

#[derive(Template)]
#[template(path = "pages/upload_files.html")]
struct UploadFilesPageTemplate {
    t: TemplateData,
    dir: DirDto,
    token: String,
    item_label: &'static str,
    allowed_exts_attr: String,
}

#[derive(Template)]
#[template(path = "widgets/uploaded_file_item.html")]
struct UploadedFileTemplate {
    name: String,
    icon_class: String,
    url: Option<String>,
}

impl From<FileDto> for UploadedFileTemplate {
    fn from(file: FileDto) -> Self {
        let icon_class = file_icon_class(&file).to_string();
        Self {
            name: file.name,
            icon_class,
            url: file.url,
        }
    }
}

pub async fn upload_page_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(pref): Extension<Pref>,
    Extension(dir): Extension<DirDto>,
    State(state): State<AppState>,
) -> Result<Response<Body>> {
    let config = state.config.clone();

    let actor = ctx.actor();
    enforce_policy(actor, Resource::File, Action::Create)?;

    let token = create_csrf_token(&dir.id, &config.jwt_secret)?;
    let t = TemplateData::new(&state, actor, &pref);
    let body = render_upload_page(t, dir, token)?;
    Response::builder()
        .status(200)
        .body(Body::from(body))
        .context(ResponseBuilderSnafu)
}

fn render_upload_page(mut t: TemplateData, dir: DirDto, token: String) -> Result<String> {
    let (item_label, allowed_exts_attr) = match dir.dir_type {
        DirType::Photos => {
            t.title = format!("Photos - {} - Upload Photos", &dir.label);
            let tpl = UploadPhotosPageTemplate { t, dir, token };
            return tpl.render().context(TemplateSnafu);
        }
        DirType::Documents => {
            t.title = format!("Documents - {} - Upload Files", dir.label);
            ("Files", document_allowed_exts_attr())
        }
        DirType::Videos => {
            t.title = format!("Videos - {} - Upload Videos", dir.label);
            ("Videos", video_extensions().collect::<Vec<_>>().join(","))
        }
        DirType::Notes => {
            return Err(Error::Validation {
                msg: "File uploads are not allowed in notes".into(),
            });
        }
    };
    UploadFilesPageTemplate {
        t,
        dir,
        token,
        item_label,
        allowed_exts_attr,
    }
    .render()
    .context(TemplateSnafu)
}

pub async fn generate_upload_url_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    State(state): State<AppState>,
    payload: Json<PrepareUploadPayload>,
) -> Result<(StatusCode, Json<SignedFileUploadDto>)> {
    let actor = ctx.actor();
    enforce_policy(actor, Resource::File, Action::Create)?;

    if dir.dir_type == DirType::Videos
        && !is_allowed_video(&payload.filename, &payload.content_type)
    {
        return Err(Error::Validation {
            msg: "Only supported video files are allowed".into(),
        });
    }
    let auth_token = ctx.token().expect("token is required");
    let dto = prepare_upload_svc(&state, auth_token, &dir.dir_type, &dir.id, payload.0).await?;

    Ok((StatusCode::OK, Json(dto)))
}

pub async fn add_file_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    State(state): State<AppState>,
    payload: Form<CommitUploadPayload>,
) -> Result<Response<Body>> {
    let config = state.config.clone();
    let actor = ctx.actor();
    enforce_policy(actor, Resource::File, Action::Create)?;

    let token = create_csrf_token(&dir.id, &config.jwt_secret)?;

    let auth_token = ctx.token().expect("token is required");
    let result = add_file_svc(&state, auth_token, &dir.dir_type, &dir.id, payload.0).await;

    match result {
        Ok(file) => {
            let tpl = UploadedFileTemplate::from(file);
            let html = tpl.render().context(TemplateSnafu)?;

            Ok(Response::builder()
                .status(201)
                .header("X-Next-Token", token)
                .body(Body::from(html))
                .context(ResponseBuilderSnafu)?)
        }
        Err(err) => Ok(handle_error_message(&err)),
    }
}

#[cfg(test)]
mod upload_result_tests {
    use super::*;
    use memo::file::{FileStatus, FileType};

    fn file(file_type: FileType, status: FileStatus, url: Option<String>) -> FileDto {
        FileDto {
            id: "file-id".into(),
            org_id: "org-id".into(),
            dir_id: "dir-id".into(),
            file_type,
            status,
            name: "example.png".into(),
            filename: "stored.png".into(),
            content_type: "image/png".into(),
            size: 10,
            url,
            img_versions: None,
            img_taken_at: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn video_form_limits_selection_to_video_extensions() {
        let t = TemplateData {
            theme: "light".into(),
            title: String::new(),
            assets: crate::config::AssetManifest {
                main_js: String::new(),
                main_css: String::new(),
            },
            styles: Vec::new(),
            scripts: Vec::new(),
            async_scripts: Vec::new(),
            script_vars: Vec::new(),
            ga_tag_id: None,
            actor: None,
        };
        let mut dir = DirDto {
            id: "album".into(),
            org_id: "org".into(),
            dir_type: DirType::Videos,
            name: "trip".into(),
            label: "Trip".into(),
            created_at: 0,
            updated_at: 0,
        };
        let html = render_upload_page(t.clone(), dir.clone(), "token".into()).unwrap();
        let extensions = video_extensions().collect::<Vec<_>>().join(",");
        assert!(html.contains("Upload Videos"));
        assert!(html.contains("/videos/album/upload-url"));
        assert!(html.contains(&format!("accept=\"{extensions}\"")));
        assert!(html.contains(&format!("data-allowed-exts=\"{extensions}\"")));
        assert!(!html.contains(".pdf"));

        dir.dir_type = DirType::Documents;
        let html = render_upload_page(t, dir, "token".into()).unwrap();
        assert!(html.contains("Upload Documents"));
        assert!(html.contains(".pdf"));
        assert!(video_extensions().all(|ext| html.contains(ext)));
    }

    #[test]
    fn processing_video_has_no_download_link() {
        let mut video = file(FileType::Video, FileStatus::Processing, None);
        video.name = "clip.mp4".into();
        video.content_type = "video/mp4".into();
        let html = UploadedFileTemplate::from(video).render().unwrap();
        assert!(html.contains("fa-file-video"));
        assert!(html.contains("file-link-disabled"));
        assert!(!html.contains("href="));
    }

    #[test]
    fn video_result_preserves_icon_and_original_link_for_generic_mime() {
        let mut video = file(
            FileType::Video,
            FileStatus::Active,
            Some("https://example.com/clip".into()),
        );
        video.name = "clip.mkv".into();
        video.content_type = "application/octet-stream".into();
        let html = UploadedFileTemplate::from(video).render().unwrap();
        assert!(html.contains("fa-file-video"));
        assert!(html.contains("https://example.com/clip"));
    }

    #[test]
    fn processing_image_renders_without_versions_or_url() {
        let html = UploadedFileTemplate::from(file(FileType::Image, FileStatus::Processing, None))
            .render()
            .unwrap();
        assert!(html.contains("example.png"));
        assert!(html.contains("file-link-disabled"));
    }

    #[test]
    fn document_result_preserves_link() {
        let html = UploadedFileTemplate::from(file(
            FileType::File,
            FileStatus::Active,
            Some("https://example.com/file".into()),
        ))
        .render()
        .unwrap();
        assert!(html.contains("https://example.com/file"));
        assert!(html.contains("example.png"));
    }
}

#[derive(Template)]
#[template(path = "widgets/file_actions.html")]
struct FileActionsFileTemplate {
    dir: DirDto,
    file: FileDto,
}

#[derive(Template)]
#[template(path = "widgets/photo_actions.html")]
struct FileActionsPhotoTemplate {
    dir: DirDto,
    file: FileDto,
}

#[derive(Template)]
#[template(path = "widgets/confirm_delete_photo_form.html")]
struct ConfirmDeletePhotoTemplate {
    dir: DirDto,
    file: FileDto,
    payload: TokenFormData,
    error_message: Option<String>,
}

#[derive(Template)]
#[template(path = "widgets/confirm_delete_file_form.html")]
struct ConfirmDeleteFileTemplate {
    dir: DirDto,
    file: FileDto,
    payload: TokenFormData,
    error_message: Option<String>,
}

/// Shows pre-delete form controls
pub async fn file_actions_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    Extension(file): Extension<FileDto>,
) -> Result<Response<Body>> {
    let actor = ctx.actor();

    if let Err(err) = enforce_policy(actor, Resource::File, Action::Delete) {
        return Ok(handle_error_message(&err));
    }

    // Just render the form on first load or on error
    let content = if dir.dir_type == DirType::Photos {
        let tpl = FileActionsPhotoTemplate { dir, file };
        tpl.render().context(TemplateSnafu)?
    } else {
        let tpl = FileActionsFileTemplate { dir: dir, file };
        tpl.render().context(TemplateSnafu)?
    };

    Response::builder()
        .status(200)
        .body(Body::from(content))
        .context(ResponseBuilderSnafu)
}

/// Shows delete/cancel form controls
pub async fn confirm_delete_file_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    Extension(file): Extension<FileDto>,
    State(state): State<AppState>,
) -> Result<Response<Body>> {
    let config = state.config.clone();
    let actor = ctx.actor();

    if let Err(err) = enforce_policy(actor, Resource::File, Action::Delete) {
        return Ok(handle_error_message(&err));
    }

    let Ok(token) = create_csrf_token(&file.id, &config.jwt_secret) else {
        let error = Error::Whatever {
            msg: "Failed to initialize delete file form.".to_string(),
        };
        return Ok(handle_error_message(&error));
    };

    let content = if dir.dir_type == DirType::Photos {
        let tpl = ConfirmDeletePhotoTemplate {
            dir,
            file,
            payload: TokenFormData { token },
            error_message: None,
        };
        tpl.render().context(TemplateSnafu)?
    } else {
        let tpl = ConfirmDeleteFileTemplate {
            dir,
            file,
            payload: TokenFormData { token },
            error_message: None,
        };
        tpl.render().context(TemplateSnafu)?
    };

    Response::builder()
        .status(200)
        .body(Body::from(content))
        .context(ResponseBuilderSnafu)
}

pub async fn exec_delete_file_handler(
    Extension(ctx): Extension<Ctx>,
    Extension(dir): Extension<DirDto>,
    Extension(file): Extension<FileDto>,
    State(state): State<AppState>,
    payload: Form<TokenFormData>,
) -> Result<Response<Body>> {
    let config = state.config.clone();
    let actor = ctx.actor();
    let dir_id = dir.id.clone();
    let dir_type = dir.dir_type.clone();

    if let Err(err) = enforce_policy(actor, Resource::File, Action::Delete) {
        return Ok(handle_error_message(&err));
    }

    let Ok(token) = create_csrf_token(&file.id, &config.jwt_secret) else {
        return Ok(handle_error_message(&Error::Whatever {
            msg: "Failed to initialize delete photo form.".to_string(),
        }));
    };

    let auth_token = ctx.token().expect("token is required");
    let result = delete_file_svc(
        &state,
        auth_token,
        &dir_type,
        &dir_id,
        &file.id,
        &payload.token,
    )
    .await;

    match result {
        Ok(_) => {
            let event = if dir_type == DirType::Photos {
                "PhotoDeletedEvent"
            } else {
                "FileDeletedEvent"
            };
            Response::builder()
                .status(204)
                .header("HX-Trigger", event)
                .body(Body::from("".to_string()))
                .context(ResponseBuilderSnafu)
        }
        Err(err) => {
            let error_info = ErrorInfo::from(&err);

            // Re-render the form with a new token
            // We may need to render an error message somewhere in the page
            let content = if dir.dir_type == DirType::Photos {
                let tpl = ConfirmDeletePhotoTemplate {
                    dir,
                    file,
                    payload: TokenFormData { token },
                    error_message: Some(error_info.message),
                };
                tpl.render().context(TemplateSnafu)?
            } else {
                let tpl = ConfirmDeleteFileTemplate {
                    dir,
                    file,
                    payload: TokenFormData { token },
                    error_message: Some(error_info.message),
                };
                tpl.render().context(TemplateSnafu)?
            };

            Ok(Response::builder()
                .status(error_info.status_code)
                .body(Body::from(content))
                .context(ResponseBuilderSnafu)?)
        }
    }
}
