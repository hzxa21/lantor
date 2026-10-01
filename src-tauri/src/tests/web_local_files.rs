use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

#[tokio::test]
async fn web_local_file_preview_and_download_share_scope_checks() {
    let (pool, database) = crate::test_support::test_pool().await.unwrap();
    let agent = crate::test_support::insert_test_agent(&pool, "file-test")
        .await
        .unwrap();
    let root = std::env::temp_dir().join(format!("lantor-file-http-{}", Uuid::new_v4()));
    std::fs::create_dir_all(root.join("workspace")).unwrap();
    let workspace = root.join("workspace");
    let path = workspace.join("报告.md");
    std::fs::write(&path, "# report\n").unwrap();
    std::fs::write(root.join("private"), "outside").unwrap();
    sqlx::query("update agents set working_directory = $1 where id = $2")
        .bind(workspace.to_str().unwrap())
        .bind(agent)
        .execute(&pool)
        .await
        .unwrap();
    let app = web_router(
        Arc::new(WebState {
            pool: pool.clone(),
            db_url: "test".into(),
        }),
        root.join("dist"),
    );
    for suffix in ["", "/download"] {
        let encoded: String = path
            .to_str()
            .unwrap()
            .as_bytes()
            .iter()
            .map(|b| format!("%{b:02X}"))
            .collect();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/local-file{suffix}?path={encoded}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        if suffix.is_empty() {
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["content"], "# report\n");
        } else {
            assert!(response.headers()[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .contains("filename*=UTF-8''"));
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "application/octet-stream"
            );
            assert_eq!(
                to_bytes(response.into_body(), 1024).await.unwrap(),
                "# report\n"
            );
        }
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/local-file{suffix}?path={}",
                        root.join("private").display()
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert!(std::str::from_utf8(&body)
            .unwrap()
            .contains("outside the allowed"));
    }
    std::fs::remove_dir_all(root).unwrap();
    crate::test_support::drop_test_schema(pool, database).await;
}
