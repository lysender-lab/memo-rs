# memo-api: Make Memories

`memo-api` is a simple file storage service and is the backend service for `memo-website`.

It is designed for personal use and not indended for large number of concurrent users.
The goal of the service is to provide an economical way to store and retrieve
files in the cloud.

Uses cases:
- Store personal files and documents
- Online photo album

## Features 

- [x] JSON API endpoints to manage files
- [x] Multi-tenant
- [x] AWS S3
- [x] Turso database
- [x] JWT with Role-based authorization

## Routes

- GET / - API metadata
- GET /health/liveness - liveness health check
- GET /health/readiness - readiness health check
- All routes under `/{dir_type}` require authentication. Valid directory types are photos, videos, documents, and notes.
- GET /{dir_type} - list directories
- POST /{dir_type} - create a directory
- GET /{dir_type}/{dir_id} - get a directory
- PATCH /{dir_type}/{dir_id} - update a directory
- DELETE /{dir_type}/{dir_id} - delete a directory
- POST /{dir_type}/{dir_id}/upload-url - create a pre-signed file upload URL
- GET /{dir_type}/{dir_id}/files - list files
- POST /{dir_type}/{dir_id}/files - create a file record
- GET /{dir_type}/{dir_id}/files/{file_id} - get a file
- DELETE /{dir_type}/{dir_id}/files/{file_id} - delete a file
- GET /{dir_type}/{dir_id}/entries - list note entries
- POST /{dir_type}/{dir_id}/entries - create a note entry
- GET /{dir_type}/{dir_id}/entries/{file_id} - get a note file metadata
- DELETE /{dir_type}/{dir_id}/entries/{file_id} - delete a note entry
- GET /{dir_type}/{dir_id}/entries/{file_id}/revisions - list note revisions metadata
- GET /{dir_type}/{dir_id}/entries/{file_id}/content - get a note content
- GET /{dir_type}/{dir_id}/entries/{file_id}/content?revision=xxx - get a note content from a revision
- PUT /{dir_type}/{dir_id}/entries/{file_id}/content - updates a note content

## Workflow

- Organizations and users a managed by YAAS - https://github.com/lysender-lab/yaas
- Each organizations will have their directory in a unified bucket
- Users will share access to files/notes within the organization
- Files are categorized as photos, documents and videos
- Notes are backed by database but will be treated as files as well
- Files are organized by directories (like albums for photos)
- Each directory have the following sub-directories for image files:
    - orig - original image
    - preview - web optimized image preview
    - thumb - web optimized image thumbnail
- File metadata is collected
  - Content type
  - Size
  - Image dimension for each version
  - Date picture is taken

## Notes

Notes are treated as files although they are actually stored in the database.
Every time you modify a note, a new revision is created.

- Create note: creates a file and a note record
- Read note: returns the latest note revision
- Update note: creates a new note record and updates the file record with updated_at
- Delete note: deletes both the note revisions and the file entry

## Job Queue

The queue uses the `jobs` table in the main database. Producers enqueue a job
with a type, JSON payload, maximum attempts, and availability time. A single
dispatcher polls for eligible jobs and conditionally claims them before
passing them to available workers. Workers execute handlers concurrently.

Workers are disabled by default. Set `JOB_WORKERS=2` to allow two concurrent
jobs in the API process. The dispatcher recovers expired leases; workers renew
leases while running and record completion or failure. Failed attempts are
retried after a delay until the maximum is reached. Jobs may execute more than
once, so handlers must tolerate retries. Every six hours the scheduler removes
completed and failed jobs older than seven days.

The initial `logger_job_handler` accepts a JSON payload such as
`{"message":"Hello"}` and logs the message at info level. Creating a note
enqueues a log job on a best-effort basis: an enqueue failure is logged but
does not undo note creation.

Image uploads create a file record with status `processing` and enqueue a
`create_image_versions` job. The response is returned before image versions
are available. A worker downloads the original, generates and uploads versions,
and marks the file `active`. Failed jobs are retried by the queue. Every hour
the scheduler queues `cleanup_file` for files still in `processing` or `cleaning`
at least one hour after creation. The worker attempts to remove the original
and image versions before removing the file record. If enqueueing the initial
image job fails, file creation rolls
back and the upload reservation remains available. Workers must be enabled for
images to be processed.

Deleting a non-note file marks an active file `inactive` and queues a
`delete_file` job. The worker deletes the record and then its storage objects.
Only active files can be deleted. If enqueueing fails, the file remains inactive
without a job; storage failures are retried using the metadata in the job.

## Uploads

The API persists a pending reservation before
returning a direct S3 upload URL and a token, both with a one-hour deadline.
The upload-URL response and signed token both include the required `upload_id`.
Deploy the updated API before the updated website. Tokens issued before this
change cannot finalize, so let in-flight uploads finish before the API cutover.
Apply migration `15-create-uploads.sql` before deploying this change. File
creation validates the reservation against the authorized directory and uses
its metadata. It consumes the reservation in the same transaction as creating
the file and enqueuing any image-processing job. The API still assumes the S3
upload succeeded. Retrying finalization with a consumed token is rejected.

### Abandoned uploads

**Before deployment**, manually remove any legacy reservations that already
correspond to finalized files. Keep their S3 objects. Cleanup assumes that
successful finalization has already removed the reservation.

Every hour the scheduler enqueues one `cleanup_upload` job per `pending` or
`cleaning` reservation created at least four hours ago. This leaves three
hours after URL expiry. Set `JOB_WORKERS` above zero to process these jobs.

The worker atomically checks the reservation's age and marks it `cleaning`,
which blocks finalization. It deletes the exact stored S3 key from the
configured bucket, then removes the reservation from `uploads`. A missing
reservation is a successful no-op. If deletion fails, the queue retries the
job and the next hourly scan can resume any unfinished cleanup. This job
leaves `files` untouched; `cleanup_file` handles stalled image processing.

## Models

Dir:
- id
- org_id
- dir_type (Photos, Videos, Documents, Notes)
- name
- label
- created_at
- updated_at

File:
- id
- org_id
- dir_id
- file_type (file, image, video, note)
- name
- filename
- content_type
- size
- is_image
- img_versions
- img_taken_at
- created_at
- updated_at

Upload:
- id
- org_id, dir_id
- original_filename, filename, content_type, size
- storage_key
- status (`pending` or `cleaning`)
- created_at, expires_at (Unix seconds)

Note:
- id
- file_id
- content
- next_revision ('latest' or the next revision's notes.id)
- created_at

Job:
- id (`job_` prefix)
- job_type
- payload (JSON text)
- status (`pending`, `running`, `completed`, or `failed`)
- attempts, max_attempts
- available_at
- lease_token, lease_expires_at (nullable)
- last_error (nullable)
- created_at, updated_at

Job timestamps are Unix seconds. A lease identifies the current claim and
expires if the worker cannot renew it; an expired job can be retried if it has
attempts remaining.
