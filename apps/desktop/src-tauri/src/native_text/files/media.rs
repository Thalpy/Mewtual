//! V2 media keeps the old MIME classifier, raster transcode and single-chunk
//! Range policy. The URL carries the original opaque row context and the
//! responder runs while that exact joined membership is still publishable.
use super::*;
use catcoms_app::FileMediaHead;
use http::{Response, StatusCode};

pub(crate) async fn serve(
    state: &AppState,
    path: &str,
    range: Option<String>,
    generation: u64,
    publish: impl FnOnce(Response<Vec<u8>>),
) {
    let denied = || bodyless_media_denial(StatusCode::FORBIDDEN);
    let Ok((_slot, _signal)) = claim_background_inline_download(state) else {
        return publish(bodyless_media_denial(StatusCode::SERVICE_UNAVAILABLE));
    };
    let mut parts = path.trim_start_matches('/').split('/');
    let (Some("v2"), Some(server), Some(context), Some(cid)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return publish(denied());
    };
    let manifest = match parts.next() {
        None => None,
        Some(hex) => match <[u8; 32] as hex::FromHex>::from_hex(hex) {
            Ok(v) if parts.next().is_none() => Some(v),
            _ => return publish(denied()),
        },
    };
    let (Ok(server), Some(cid)) = (server.parse::<u64>(), Cid::from_hex(cid)) else {
        return publish(denied());
    };
    let Ok(owner) = Selection::capture(state, server, context).await else {
        return publish(denied());
    };
    if owner.source.generation_data() != generation {
        return publish(denied());
    }
    let Ok((gate, request)) = owner
        .work(state, NativeFileRequest::head(cid).with_manifest(manifest))
        .await
    else {
        return publish(denied());
    };
    let Some(NativeFileResult::Head(head)) = request.take() else {
        return publish(denied());
    };
    let response = read(state, &owner, cid, &head, manifest, range, generation)
        .await
        .unwrap_or_else(bodyless_media_denial);
    // Decoding or reading may outlive the original member. No bytes or
    // Content-Range metadata escape a lock/remove between preparation and IPC.
    let mut send = Some(publish);
    if owner
        .publish_current(state, &gate, || send.take().unwrap()(response))
        .await
        .is_err()
    {
        if let Some(send) = send {
            send(denied());
        }
    }
}

async fn read(
    state: &AppState,
    owner: &Selection,
    cid: Cid,
    head: &FileMediaHead,
    manifest: Option<[u8; 32]>,
    range: Option<String>,
    generation: u64,
) -> Result<Response<Vec<u8>>, StatusCode> {
    let total = head.total_size;
    let chunk = |index| async move {
        match owner
            .perform(
                state,
                NativeFileRequest::range(cid, head.manifest_version, index).with_manifest(manifest),
            )
            .await
        {
            Ok(NativeFileResult::Read(bytes)) => Ok(bytes),
            _ => Err(StatusCode::SERVICE_UNAVAILABLE),
        }
    };
    if safe_media_mime(&head.mime) == "application/octet-stream" {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let first = chunk(0).await?;
    let mime = validated_inline_media_mime(&head.mime, &first)
        .ok_or(StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
    let base = Response::builder()
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "null")
        .header("X-Content-Type-Options", "nosniff");
    if mime.starts_with("image/") {
        if !serves_whole_image(&mime, false, total) {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let mut body = Vec::with_capacity(total as usize);
        body.extend_from_slice(&first);
        for index in 1..media_chunk_span(total) {
            body.extend_from_slice(&chunk(index).await?);
        }
        if body.len() as u64 != total || Cid::of(&body) != cid {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        let png = transcoded_image_body(&mime, body)
            .await
            .map_err(|_| StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
        return base
            .status(StatusCode::OK)
            .header("Content-Type", png.mime())
            .header("Accept-Ranges", "none")
            .header("Content-Length", png.png.len().to_string())
            .body(png.png)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    let (start, len) = match authorized_media_range(state, generation, total, range).await {
        Ok(plan) => plan,
        Err(reply) => return Ok(reply),
    };
    let window = media_window(start, len);
    let bytes = if window.index == 0 {
        first
    } else {
        chunk(window.index).await?
    };
    let end = window
        .offset
        .checked_add(window.len)
        .ok_or(StatusCode::BAD_REQUEST)?
        .min(bytes.len());
    let body = bytes
        .get(window.offset..end)
        .filter(|bytes| !bytes.is_empty())
        .ok_or(StatusCode::RANGE_NOT_SATISFIABLE)?
        .to_vec();
    base.status(StatusCode::PARTIAL_CONTENT)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", body.len().to_string())
        .header(
            "Content-Range",
            format!("bytes {start}-{}/{total}", start + body.len() as u64 - 1),
        )
        .body(body)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
