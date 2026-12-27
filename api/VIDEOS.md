# Video uploads and playback with AWS MediaConvert

**Research draft — December 2026.** These are proposed defaults for Memo. The requirements are still open, and the encoding settings have not yet been tested against sample videos.

AWS Elemental MediaConvert can generate a browser-compatible MP4 and JPEG thumbnails in a single conversion job. Memo can preserve the original in S3 and reuse its existing presigned URLs and background jobs.

For preserving and viewing personal memories, I would start with **one Full HD playback version, the original video, and one thumbnail**.

## 1. Recommended video formats

| Setting | Recommendation |
|---|---|
| Container | MP4 |
| Video codec | H.264 (AVC) |
| Audio codec | AAC-LC |
| Maximum resolution | 1080p (Full HD) |
| Maximum frame rate | 30 fps |
| Video bitrate | Approximately 4–6 Mbps |
| Audio bitrate | 128 kbps |
| Color space | SDR (Rec. 709) |
| Thumbnail | JPEG |
| Playback | Progressive download |
| Original | Preserve unchanged |

H.264 combined with AAC audio inside an MP4 container has excellent compatibility across modern desktop and mobile browsers, including Chrome, Safari, Firefox, Edge, iPhones, iPads, and Android devices.

MediaConvert officially supports this combination.

- [AWS MediaConvert supported output formats](https://docs.aws.amazon.com/mediaconvert/latest/ug/reference-codecs-containers.html)
- [AWS MediaConvert supported input formats](https://docs.aws.amazon.com/mediaconvert/latest/ug/reference-codecs-containers-input.html)

### What videos can you upload?

MediaConvert supports a wide range of common video formats, including:

- MP4
- MOV (including common iPhone recordings)
- AVI
- MKV
- WebM
- MPEG
- H.264
- H.265 / HEVC

This should cover most videos recorded by smartphones, digital cameras, and older consumer devices.

There are still limitations involving particular container and codec combinations, corrupted files, and protected content. The application should handle conversion failures gracefully while retaining the original.

## 2. SD vs. HD vs. Full HD

For personal memories, I would go with **1080p**.

| Resolution | Dimensions | Suggested bitrate | Approx. size per minute | Approx. size per hour |
|---|---|---:|---:|---:|
| SD 480p | 854 × 480 | 1 Mbps | 8.5 MB | 508 MB |
| HD 720p | 1280 × 720 | 2.5 Mbps | 20 MB | 1.18 GB |
| Full HD 1080p | 1920 × 1080 | 5 Mbps | 38 MB | 2.31 GB |
| 4K UHD | 3840 × 2160 | 15 Mbps | 113 MB | 6.81 GB |

These are estimates using the indicated average video bitrates plus 128 kbps audio. Actual sizes depend on the encoding settings and video content.

### Why I recommend 1080p

- Looks good on both desktop and mobile screens.
- Preserves reasonable detail when watching fullscreen.
- Considerably smaller than typical modern 4K phone recordings.
- Has the same MediaConvert resolution pricing category as 720p.
- Avoids maintaining multiple playback versions initially.

The trade-off is increased storage and bandwidth compared with 720p.

Avoid upscaling older videos. A video recorded at 480p should remain at its original resolution. Always preserve the aspect ratio.

| Original | Playback version |
|---|---|
| 4K landscape | 1920 × 1080 |
| 4K portrait | 1080 × 1920 |
| 1080p landscape | 1920 × 1080 |
| 1080p portrait | 1080 × 1920 |
| 720p | 1280 × 720 |
| 480p | Original resolution |
| Square 2160 × 2160 | 1080 × 1080 |

## 3. Proposed S3 folder structure

Relevant parts of the current implementation:

- `api/src/file.rs`
- `memo/src/file.rs`
- `memo/src/dir.rs`
- `storage/src/providers/aws.rs`

Image storage already follows this pattern:

```text
{org_id}/photos/{dir_name}/
├── orig/
├── prev/
└── thumb/
```

I would follow the same convention for videos.

```text
{org_id}/videos/{dir_name}/
├── orig/
│   └── abc123-family-vacation.mov
├── prev/
│   └── abc123-family-vacation.mp4
└── thumb/
    └── abc123-family-vacation.jpg
```

For example:

```text
lysender/videos/christmas-2026/
├── orig/
│   ├── abc123-christmas-morning.mov
│   ├── def456-opening-gifts.mp4
│   └── ghi789-family-dinner.avi
├── prev/
│   ├── abc123-christmas-morning.mp4
│   ├── def456-opening-gifts.mp4
│   └── ghi789-family-dinner.mp4
└── thumb/
    ├── abc123-christmas-morning.jpg
    ├── def456-opening-gifts.jpg
    └── ghi789-family-dinner.jpg
```

### Why `prev` instead of `hd`?

Keeping `prev` consistent with the image convention gives Memo flexibility to change the playback resolution later without changing the storage layout.

| Directory | Purpose |
|---|---|
| `orig` | Original uploaded video, unchanged |
| `prev` | Browser-compatible playback video |
| `thumb` | Gallery thumbnail and video poster |

If Memo eventually supports multiple resolutions, the layout could expand to:

```text
prev/
├── abc123-family-vacation-480p.mp4
├── abc123-family-vacation-720p.mp4
└── abc123-family-vacation-1080p.mp4
```

MediaConvert automatically adds sequence numbers to frame capture filenames, so the generated thumbnail might look like `abc123-family-vacation.0000000.jpg`. Store the actual generated key in metadata or normalize the filename after processing.

## 4. Upload and conversion workflow

```mermaid
sequenceDiagram
    participant Browser
    participant API as Memo API
    participant DB as Turso
    participant S3 as Amazon S3
    participant Worker as Memo Job Worker
    participant MC as MediaConvert

    Browser->>API: Request video upload
    API->>DB: Reserve upload
    API-->>Browser: Presigned upload URL

    Browser->>S3: Upload original video
    Browser->>API: Confirm upload

    API->>DB: Save video as Processing
    API->>DB: Queue conversion job
    API-->>Browser: Upload accepted

    Worker->>MC: Create conversion job
    MC-->>Worker: MediaConvert job ID
    Worker->>DB: Save job ID

    MC->>S3: Read original video
    MC->>S3: Write playback MP4
    MC->>S3: Write JPEG thumbnail

    Worker->>MC: Check job status
    MC-->>Worker: Complete
    Worker->>DB: Save metadata and mark ready

    Browser->>API: Request video
    API-->>Browser: Presigned playback URL
    Browser->>S3: Play MP4
```

**The Rust API doesn't need to download or encode the video.** MediaConvert reads the original directly from S3 and writes the generated files back to S3. This keeps video encoding CPU, memory, and temporary disk requirements off the application server.

## 5. Thumbnail generation

AWS explicitly supports creating poster frames and thumbnail images using MediaConvert.

A single job can contain multiple outputs:

| Output | Configuration |
|---|---|
| Playback video | MP4, H.264, AAC |
| Thumbnail | Frame Capture to JPEG |

MediaConvert lets you configure thumbnail dimensions, JPEG quality, capture frequency, and the maximum number of captured frames.

AWS documentation: [Create a poster frame and thumbnail images for videos using AWS Elemental MediaConvert](https://aws.amazon.com/blogs/media/create-a-poster-frame-and-thumbnail-images-for-videos-using-aws-elemental-mediaconvert/)

### Recommendation for Memo

- JPEG format
- Maximum dimension of around 480–640 pixels
- JPEG quality of 80–85
- Preserve aspect ratio
- One stored thumbnail per video

MediaConvert frame capture always captures the first frame. Sometimes that frame is black or blurry.

One option is to generate two frames, one at the beginning and another approximately one second into the video. Keep the second when available and fall back to the first for very short videos.

The same thumbnail can serve as both the album gallery image and the poster displayed before video playback begins.

## 6. Browser playback

Use the native HTML video player:

```html
<video
    controls
    playsinline
    preload="metadata"
    poster="{{ thumbnail_url }}"
>
    <source
        src="{{ playback_url }}"
        type="video/mp4"
    >
</video>
```

This provides native support for play and pause, seeking, volume controls, fullscreen playback, mobile inline playback, and picture-in-picture where supported.

Memo can continue using private S3 objects and presigned GET URLs, just as it does with images.

### Progressive download

Configure the MediaConvert MP4 output with:

```text
MoovPlacement: PROGRESSIVE_DOWNLOAD
```

This places the MP4 playback metadata near the beginning of the file, allowing browsers to begin playback before downloading the entire video.

S3 also supports HTTP byte-range requests, which browsers use for seeking.

Presigned playback URLs need sufficient validity for viewing and seeking. A URL that expires during playback can cause subsequent range requests to fail.

### Do you need HLS streaming?

I would defer HLS for the initial implementation.

| Feature | Single MP4 | HLS |
|---|---|---|
| Native browser playback | Excellent | Browser-dependent |
| Implementation complexity | Low | Higher |
| Number of S3 objects | One per version | Many segments |
| Adaptive quality | No | Yes, with multiple renditions |
| Presigned URL management | Simple | More complicated |
| Suitable for personal memories | Yes | Yes |

HLS becomes more attractive for long videos or frequent viewing over unreliable mobile connections. For short personal videos, a progressive MP4 is a reasonable starting point.

## 7. Important considerations for smartphone videos

### Portrait videos

Many smartphones record landscape-oriented video data with rotation metadata. Ignoring this metadata can cause portrait videos to play sideways.

MediaConvert supports automatic rotation based on input metadata:

```text
Rotate: AUTO
```

Determine the displayed orientation before selecting the output dimensions, ensuring that portrait videos receive a portrait resolution.

[AWS MediaConvert video rotation documentation](https://docs.aws.amazon.com/mediaconvert/latest/ug/auto-rotate.html)

### HDR videos

Modern iPhones and Android phones can record HDR video. Converting HDR footage to a conventional H.264 playback file without appropriate color conversion can produce washed-out colors or incorrect brightness.

Configure the playback output for SDR Rec. 709 and apply HDR-to-SDR tone mapping where appropriate. Confirm the pricing tier for the selected color-processing features.

The original HDR recording remains available in `orig/`.

### Videos without audio

Some videos, particularly screen recordings and exported clips, may have no audio track. The conversion configuration should accommodate these so that an absent audio track doesn't cause a job failure.

### High-frame-rate videos

Phones can record at 60 fps, 120 fps, or higher. For the initial playback version, cap normal playback at 30 fps while preserving lower source frame rates where practical. Keep the original for access to higher frame rates and slow-motion recordings.

## 8. MediaConvert costs

MediaConvert offers on-demand pricing. You pay for the output duration and encoding features used, with no need to maintain an always-running video transcoding server.

According to [AWS MediaConvert pricing](https://aws.amazon.com/mediaconvert/pricing/), the Basic tier supports single-pass H.264 encoding for web distribution.

Using AWS's published US East (Ohio) first-tier example of $0.0075 per normalized minute, with standard Basic AVC encoding at up to 30 fps:

| Output resolution | Approx. cost per minute | Approx. cost per hour |
|---|---:|---:|
| SD 480p | $0.0075 | $0.45 |
| HD 720p | $0.015 | $0.90 |
| Full HD 1080p | $0.015 | $0.90 |

**720p and 1080p fall under the same HD pricing category.** That is another reason I would initially choose 1080p.

### Example personal video collection

Assuming one 1080p output per video:

| Videos | Average duration | Total duration | Estimated conversion cost |
|---:|---:|---:|---:|
| 100 | 30 seconds | 50 minutes | $0.75 |
| 100 | 2 minutes | 200 minutes | $3.00 |
| 500 | 2 minutes | 1,000 minutes | $15.00 |
| 1,000 | 3 minutes | 3,000 minutes | $45.00 |
| 1,000 | 5 minutes | 5,000 minutes | $75.00 |

These are illustrative one-time video encoding costs. They exclude thumbnail output charges, additional processing features, billing minimums, S3 storage, requests, and bandwidth. The actual region and job configuration determine the final price.

### Long-term storage costs

Consider a collection with 100 hours of video:

| Data | Estimated storage |
|---|---:|
| Original videos at an average 20 Mbps | 900 GB |
| 1080p playback versions at 5 Mbps + audio | 231 GB |
| Thumbnails | Relatively small |
| **Total** | **~1.13 TB** |

At an illustrative S3 Standard rate of $0.023 per GB per month, that's approximately **$26 per month** in storage.

The corresponding basic 1080p conversion would be approximately **$90 once**.

Actual original sizes can vary considerably, especially with 4K phone recordings.

Eventually, consider different S3 storage classes for originals that are rarely accessed, while keeping playback versions and thumbnails readily available. Archival classes have retrieval costs and potential delays, so evaluate that separately.

## 9. Integration with the existing Rust application

| Existing capability | Status |
|---|---|
| `FileType::Video` | Already defined |
| `DirType::Videos` | Already defined |
| S3 storage provider | Already implemented |
| Presigned direct uploads | Already implemented |
| Presigned downloads | Already implemented |
| Background job workers | Already implemented |
| File processing status | Already implemented |
| Image version metadata | Existing pattern to follow |
| MediaConvert integration | To implement |
| Video metadata | To implement |
| Video player and gallery | To implement |

AWS provides an official Rust SDK for MediaConvert: [`aws-sdk-mediaconvert`](https://docs.rs/aws-sdk-mediaconvert/latest/aws_sdk_mediaconvert/).

Memo should be able to use the same AWS configuration and credential infrastructure that it uses for S3.

### Suggested video metadata

Introduce video-specific metadata similar to the image version metadata. Conceptually:

```json
{
  "duration_ms": 92450,
  "versions": [
    {
      "name": "orig",
      "filename": "abc123-vacation.mov",
      "content_type": "video/quicktime",
      "width": 3840,
      "height": 2160,
      "size": 245000000,
      "codec": "hevc"
    },
    {
      "name": "prev",
      "filename": "abc123-vacation.mp4",
      "content_type": "video/mp4",
      "width": 1920,
      "height": 1080,
      "size": 59000000,
      "codec": "h264"
    },
    {
      "name": "thumb",
      "filename": "abc123-vacation.jpg",
      "content_type": "image/jpeg",
      "width": 640,
      "height": 360,
      "size": 54000
    }
  ]
}
```

Persist the MediaConvert job ID separately as processing state so that failed jobs, retries, and application restarts can be handled reliably.

### Background job processing

#### Option A — Use existing job workers (recommended initially)

1. Submit the MediaConvert job.
2. Save the AWS job ID.
3. Schedule a status check.
4. Check the job again after an appropriate delay.
5. When complete, save video metadata.
6. Mark the file as ready.

The worker should release its execution slot between checks so that other image and file jobs can continue.

#### Option B — EventBridge and SQS

MediaConvert can publish job status events through Amazon EventBridge.

```text
MediaConvert
     │
     ▼
EventBridge
     │
     ▼
    SQS
     │
     ▼
Memo Worker
     │
     ▼
  Turso
```

AWS includes output file paths in its completion notifications.

[AWS MediaConvert output file names and paths](https://docs.aws.amazon.com/mediaconvert/latest/ug/output-file-names-and-paths.html)

This event-driven architecture introduces additional AWS infrastructure. For a personal application with relatively low upload volume, I would start with Option A.

## 10. Existing upload limitations

### Maximum file size

In `memo/src/file.rs`:

```rust
pub const MAX_FILE_SIZE: i64 = 2147483648; // 2GB
```

That is currently a 2 GiB limit. It should be enough for most short personal videos, although longer 4K recordings can easily exceed it.

I would retain the existing limit initially, then consider separate video upload limits later.

### Upload URL lifetime

In `api/src/file.rs`:

```rust
const UPLOAD_LIFETIME_SECONDS: i64 = 60 * 60;
```

The upload reservation currently lasts one hour.

The current S3 upload implementation uses a single presigned `PutObject` request. This works for initial video support, but interrupted uploads could require restarting the entire transfer.

For larger videos, consider S3 multipart uploads with:

- Upload progress
- Individual part retries
- Resumable uploads
- Cleanup of abandoned uploads

This can be a separate enhancement after basic playback is working.

## 11. AWS infrastructure required

| AWS resource | Purpose |
|---|---|
| Existing S3 bucket | Store originals and generated assets |
| MediaConvert on-demand queue | Process conversion jobs |
| MediaConvert IAM service role | Read originals and write generated assets |
| Application IAM permissions | Submit and inspect jobs, pass the designated role |
| MediaConvert job template | Optional reusable encoding configuration |

Memo could use the default on-demand queue.

There is no immediate requirement for EC2 encoding instances, Lambda, CloudFront, EventBridge, SQS, AWS MediaPackage, a dedicated streaming server, or FFmpeg installed on the API server.

Keep all S3 objects private and scope the MediaConvert service role to the required input and output locations.

## 12. Suggested implementation phases

### Phase 1 — Basic video support

- Upload video directly to S3.
- Preserve the original.
- Submit MediaConvert jobs.
- Generate one browser-compatible MP4.
- Generate one JPEG thumbnail.
- Track processing status.
- Display videos in albums.
- Play videos using native HTML5 controls.
- Allow original downloads.
- Delete all associated versions when deleting a video.

### Phase 2 — Reliability and usability

- Multipart and resumable uploads.
- Conversion retries and error reporting.
- Video duration badges in galleries.
- Improved thumbnail selection.
- Reprocessing existing videos.
- Storage and conversion cost monitoring.

### Phase 3 — Optional enhancements

- Multiple playback resolutions.
- Adaptive HLS streaming.
- CloudFront distribution.
- Custom poster selection.
- Original video archival policies.

## Recommended starting configuration

```text
Original
    ├── Format: Unchanged
    └── Storage: orig/

Playback
    ├── Container: MP4
    ├── Video: H.264
    ├── Audio: AAC-LC
    ├── Resolution: Up to 1080p
    ├── Frame rate: Up to 30 fps
    ├── Encoding: Single-pass, quality-defined VBR
    ├── Maximum bitrate: Around 6 Mbps
    ├── Progressive download: Enabled
    └── Storage: prev/

Thumbnail
    ├── Format: JPEG
    ├── Maximum dimension: 640px
    ├── Quality: 85
    └── Storage: thumb/
```

This gives Memo a relatively simple architecture, good browser compatibility, reasonable conversion costs, and an untouched original for future use.

**Keeping the original lets Memo regenerate every playback version later.** If 720p proves sufficient or a newer codec becomes preferable, the collection can be reprocessed without losing the quality of the original recordings.
