use std::path::Path;

use axum::{
    body::Body,
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::Response,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

const IMMUTABLE_CACHE: &str = "private, max-age=31536000, immutable";

// Unsupported units and multipart ranges fall back to the full representation.
// Malformed/unsatisfiable single byte ranges receive 416.
fn single_range(value: &str, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(value) = value.strip_prefix("bytes=") else {
        return Ok(None);
    };
    if value.contains(',') {
        return Ok(None);
    }
    let (start, end) = value.trim().split_once('-').ok_or(())?;
    let decimal = |value: &str| -> Result<u64, ()> {
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(());
        }
        value.parse().map_err(|_| ())
    };
    if size == 0 {
        return Err(());
    }
    if start.is_empty() {
        let suffix = decimal(end)?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(Some((size.saturating_sub(suffix), size - 1)));
    }
    let start = decimal(start)?;
    let end = if end.is_empty() {
        size - 1
    } else {
        decimal(end)?.min(size - 1)
    };
    if start >= size || start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

// Text source files are often uploaded as octet-stream by browsers and agents.
// Only reinterpret known text extensions; never infer text from arbitrary bytes.
fn text_content_type(mime: &str, name: &str) -> Option<String> {
    let base = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if base.starts_with("text/")
        || matches!(
            base.as_str(),
            "application/json"
                | "application/x-ndjson"
                | "application/xml"
                | "application/javascript"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/sql"
        )
    {
        return Some(mime.to_owned());
    }
    if base != "application/octet-stream" {
        return None;
    }
    let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "md" | "markdown" | "mdx" => Some("text/markdown".to_owned()),
        "txt" | "log" | "csv" | "tsv" | "json" | "jsonl" | "yaml" | "yml" | "toml" | "ini"
        | "diff" | "patch" | "sql" | "sh" | "bash" | "zsh" | "py" | "rs" | "ts" | "tsx" | "js"
        | "jsx" | "mjs" | "cjs" | "css" | "c" | "h" | "cpp" | "hpp" | "cc" | "go" | "java"
        | "rb" | "kt" | "swift" | "scala" | "lua" | "r" | "vue" | "svelte" | "html" | "htm"
        | "xml" => Some("text/plain".to_owned()),
        _ => None,
    }
    .map(|text_type| match mime.split_once(';') {
        Some((_, parameters)) => format!("{text_type};{parameters}"),
        None => text_type,
    })
}

fn has_charset(mime: &str) -> bool {
    mime.split(';').skip(1).any(|parameter| {
        parameter
            .split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
    })
}

// Validate the entire file with bounded memory, carrying UTF-8 sequences across
// chunk boundaries. A partial range must never determine the whole file's encoding.
async fn file_is_utf8(file: &mut tokio::fs::File) -> std::io::Result<bool> {
    let mut buffer = vec![0u8; 64 * 1024 + 4];
    let mut carry = 0;
    let valid = loop {
        let read = file.read(&mut buffer[carry..]).await?;
        if read == 0 {
            break carry == 0;
        }
        let length = carry + read;
        if buffer[..length].contains(&0) {
            break false;
        }
        match std::str::from_utf8(&buffer[..length]) {
            Ok(_) => carry = 0,
            Err(error) if error.error_len().is_none() => {
                let start = error.valid_up_to();
                buffer.copy_within(start..length, 0);
                carry = length - start;
            }
            Err(_) => break false,
        }
    };
    file.seek(std::io::SeekFrom::Start(0)).await?;
    Ok(valid)
}

pub(super) async fn serve_attachment(
    id: Uuid,
    original_name: &str,
    mime_type: &str,
    path: &Path,
    method: &Method,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|err| super::api_error(err.to_string()))?;
    let size = file
        .metadata()
        .await
        .map_err(|err| super::api_error(err.to_string()))?
        .len();
    let mut content_type = if mime_type.trim().is_empty() {
        mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string()
    } else {
        mime_type.to_owned()
    };
    let text_type = text_content_type(&content_type, original_name);
    // Invalidate validators issued before text encoding was declared.
    let etag = if text_type.is_some() {
        format!("\"{id}-text-v2\"")
    } else {
        format!("\"{id}\"")
    };
    let mut response = Response::new(Body::empty());
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(IMMUTABLE_CACHE),
    );
    response
        .headers_mut()
        .insert(header::ETAG, HeaderValue::from_str(&etag).unwrap());
    response
        .headers_mut()
        .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|value| value == "*" || value.trim_start_matches("W/") == etag)
    {
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        return Ok(response);
    }
    if let Some(text_type) = text_type {
        if has_charset(&text_type) {
            content_type = text_type;
        } else if file_is_utf8(&mut file)
            .await
            .map_err(|err| super::api_error(err.to_string()))?
        {
            content_type = format!("{text_type}; charset=utf-8");
        }
    }
    // Preserve the existing download policy for active content in our origin.
    let lowered_type = content_type.to_ascii_lowercase();
    let disposition = if ["html", "svg", "xml", "javascript", "ecmascript"]
        .iter()
        .any(|marker| lowered_type.contains(marker))
    {
        "attachment"
    } else {
        "inline"
    };
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&content_type)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "{disposition}; filename=\"{}\"",
            original_name.replace('"', "")
        ))
        .unwrap_or(HeaderValue::from_static("attachment")),
    );

    // Range applies only to GET. If-Range requires this representation's strong
    // validator; stale, weak, or date validators yield the entire file.
    let range = if method == Method::GET
        && headers
            .get(header::IF_RANGE)
            .is_none_or(|value| value.as_bytes() == etag.as_bytes())
    {
        headers
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok())
            .map(|value| single_range(value, size))
            .transpose()
    } else {
        Ok(None)
    };
    let range = match range {
        Ok(range) => range.flatten(),
        Err(()) => {
            *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            // Do not cache an error as the immutable attachment representation.
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{size}")).unwrap(),
            );
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
            return Ok(response);
        }
    };
    let length = if let Some((start, end)) = range {
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|err| super::api_error(err.to_string()))?;
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        response.headers_mut().insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).unwrap(),
        );
        end - start + 1
    } else {
        size
    };
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    if method != Method::HEAD {
        *response.body_mut() =
            Body::from_stream(ReaderStream::with_capacity(file.take(length), 64 * 1024));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn chinese_text_headers_ranges_and_cache_upgrade() {
        let id = Uuid::new_v4();
        let path = std::env::temp_dir().join(format!("lantor-text-{id}"));
        let bytes = "# 中文报告\n\n正文正常显示。\n".as_bytes();
        std::fs::write(&path, bytes).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, format!("\"{id}\"").parse().unwrap());
        let response = serve_attachment(
            id,
            "README.md",
            "text/markdown",
            &path,
            &Method::GET,
            &headers,
        )
        .await
        .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "old cached metadata must be replaced"
        );
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        let etag = response.headers()[header::ETAG].clone();
        assert_eq!(to_bytes(response.into_body(), 1024).await.unwrap(), bytes);

        headers.clear();
        headers.insert(header::RANGE, "bytes=0-4".parse().unwrap());
        let response = serve_attachment(
            id,
            "README.md",
            "text/markdown",
            &path,
            &Method::GET,
            &headers,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert_eq!(
            to_bytes(response.into_body(), 1024).await.unwrap(),
            &bytes[..5]
        );

        let response = serve_attachment(
            id,
            "README.md",
            "text/markdown",
            &path,
            &Method::HEAD,
            &headers,
        )
        .await
        .unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/markdown; charset=utf-8"
        );
        assert_eq!(
            response.headers()[header::CONTENT_LENGTH],
            bytes.len().to_string()
        );
        assert!(to_bytes(response.into_body(), 1024)
            .await
            .unwrap()
            .is_empty());
        headers.insert(header::IF_NONE_MATCH, etag);
        let response = serve_attachment(
            id,
            "README.md",
            "text/markdown",
            &path,
            &Method::GET,
            &headers,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn encoding_detection_preserves_non_utf8_binary_and_explicit_charsets() {
        let id = Uuid::new_v4();
        let path = std::env::temp_dir().join(format!("lantor-encoding-{id}"));
        let mut split_sequence = vec![b'x'; 64 * 1024 + 3];
        split_sequence.extend_from_slice("中文".as_bytes());
        let mut invalid_tail = vec![b'x'; 128 * 1024];
        invalid_tail.push(0xff);
        for (name, mime, bytes, expected) in [
            (
                "source.rs",
                "application/octet-stream",
                "fn 中文() {}".as_bytes().to_vec(),
                "text/plain; charset=utf-8",
            ),
            (
                "notes.md",
                "text/markdown",
                split_sequence,
                "text/markdown; charset=utf-8",
            ),
            ("legacy.txt", "text/plain", invalid_tail, "text/plain"),
            (
                "legacy.txt",
                "text/plain; charset=gbk",
                vec![0xd6, 0xd0],
                "text/plain; charset=gbk",
            ),
            ("binary.txt", "text/plain", vec![0, 1, 2], "text/plain"),
            (
                "image.png",
                "image/png",
                b"ascii bytes".to_vec(),
                "image/png",
            ),
            (
                "page.html",
                "text/html",
                "<h1>中文</h1>".as_bytes().to_vec(),
                "text/html; charset=utf-8",
            ),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            let response = serve_attachment(id, name, mime, &path, &Method::GET, &HeaderMap::new())
                .await
                .unwrap();
            assert_eq!(response.headers()[header::CONTENT_TYPE], expected, "{name}");
            if name == "page.html" {
                assert!(response.headers()[header::CONTENT_DISPOSITION]
                    .to_str()
                    .unwrap()
                    .starts_with("attachment;"));
            }
            assert_eq!(
                to_bytes(response.into_body(), 1024 * 1024).await.unwrap(),
                bytes
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn streamed_attachment_ranges_validators_and_disposition() {
        let path = std::env::temp_dir().join(format!("lantor-range-{}", Uuid::new_v4()));
        std::fs::write(&path, b"0123456789").unwrap();
        let id = Uuid::new_v4();
        let etag = format!("\"{id}-text-v2\"");
        for (range, if_range, status, content_range, expected) in [
            (None, None, 200, None, "0123456789"),
            (Some("bytes=0-3"), None, 206, Some("bytes 0-3/10"), "0123"),
            (Some("bytes=7-"), None, 206, Some("bytes 7-9/10"), "789"),
            (Some("bytes=-3"), None, 206, Some("bytes 7-9/10"), "789"),
            (Some("bytes=8-999"), None, 206, Some("bytes 8-9/10"), "89"),
            (
                Some("bytes=-99"),
                None,
                206,
                Some("bytes 0-9/10"),
                "0123456789",
            ),
            (Some("bytes=10-"), None, 416, Some("bytes */10"), ""),
            (Some("bytes=4-2"), None, 416, Some("bytes */10"), ""),
            (Some("bytes=-0"), None, 416, Some("bytes */10"), ""),
            (Some("bytes=oops"), None, 416, Some("bytes */10"), ""),
            (Some("bytes=0-1,3-4"), None, 200, None, "0123456789"),
            (Some("items=0-1"), None, 200, None, "0123456789"),
            (
                Some("bytes=0-1"),
                Some("\"stale\""),
                200,
                None,
                "0123456789",
            ),
            (
                Some("bytes=0-1"),
                Some(etag.as_str()),
                206,
                Some("bytes 0-1/10"),
                "01",
            ),
        ] {
            let mut headers = HeaderMap::new();
            if let Some(range) = range {
                headers.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
            }
            if let Some(value) = if_range {
                headers.insert(header::IF_RANGE, HeaderValue::from_str(value).unwrap());
            }
            let response =
                serve_attachment(id, "probe.html", "text/html", &path, &Method::GET, &headers)
                    .await
                    .unwrap();
            assert_eq!(response.status().as_u16(), status, "{range:?}");
            assert_eq!(
                response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .map(|value| value.to_str().unwrap()),
                content_range
            );
            assert_eq!(response.headers()[header::ETAG], etag);
            assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                if status == 416 {
                    "no-store"
                } else {
                    IMMUTABLE_CACHE
                }
            );
            assert_eq!(
                response.headers()[header::CONTENT_DISPOSITION],
                "attachment; filename=\"probe.html\""
            );
            assert_eq!(to_bytes(response.into_body(), 100).await.unwrap(), expected);
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            header::IF_NONE_MATCH,
            HeaderValue::from_str(&format!("\"other\", W/\"{id}\"")).unwrap(),
        );
        let response = serve_attachment(id, "p.png", "image/png", &path, &Method::GET, &headers)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        assert!(to_bytes(response.into_body(), 100)
            .await
            .unwrap()
            .is_empty());
        headers.clear();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-1"));
        let response = serve_attachment(id, "p.png", "image/png", &path, &Method::HEAD, &headers)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_LENGTH], "10");
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "inline; filename=\"p.png\""
        );
        assert!(to_bytes(response.into_body(), 100)
            .await
            .unwrap()
            .is_empty());
        std::fs::write(&path, b"").unwrap();
        let response = serve_attachment(id, "p.png", "image/png", &path, &Method::GET, &headers)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */0");
        std::fs::remove_file(path).unwrap();
    }
}
