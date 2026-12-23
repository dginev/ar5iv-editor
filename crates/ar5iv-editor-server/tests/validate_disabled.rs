//! `/api/validate` is switched off (GHSA-h42g-x9f9-rgvr) and must stay
//! off: every request gets a 410, and nothing is forwarded upstream
//! even when the old `AR5IV_EDITOR_VALIDATOR_URL` setting is present.

use std::sync::Arc;
use std::time::Duration;

use ar5iv_editor::{
    AppState, config::SessionConfig, convert::Converter, examples::ExampleCatalog, router,
    session::SessionRegistry,
};
use tempfile::TempDir;
use tokio::net::TcpListener;

#[tokio::test]
async fn validate_is_gone_and_never_forwards() {
    // Stand-in for the retired vnu service: any connection is a failure.
    let upstream = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_url = format!("http://{}", upstream.local_addr().unwrap());
    // SAFETY: the only test in this binary, set before the server starts.
    unsafe { std::env::set_var("AR5IV_EDITOR_VALIDATOR_URL", &upstream_url) };

    let temp = TempDir::new().unwrap();
    let cfg = SessionConfig {
        sessions_dir:            temp.path().to_path_buf(),
        idle_timeout:            Duration::from_secs(600),
        gc_interval:             Duration::from_secs(60),
        quota_session_bytes:     1024 * 1024,
        quota_session_files:     50,
        quota_upload_bytes:      256 * 1024,
        quota_archive_bytes:     1024 * 1024,
        quota_root_bytes:        100 * 1024 * 1024,
        quota_sessions_per_user: 3,
        quota_users_per_ip:      4,
    };
    let app = router(AppState {
        converter:      Arc::new(Converter::new(1, None)),
        sessions:       Arc::new(SessionRegistry::new(cfg)),
        examples:       Arc::new(ExampleCatalog::load().expect("examples manifest")),
        vscode_web_dir: Arc::new(std::path::PathBuf::from("vscode-web")),
        vscode_ext_dir: Arc::new(std::path::PathBuf::from("vscode-extension")),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::new();
    let doc = "<!DOCTYPE html><title>x</title>";
    for path in [
        "/api/validate",
        "/api/validate?out=gnu&parser=xml",
        "/api/validate?schema=data:application/xml;base64,PHgvPg==",
    ] {
        let resp = client
            .post(format!("{base}{path}"))
            .header("content-type", "text/html")
            .body(doc)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 410, "POST {path}");
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["code"], "validation_disabled");
    }
    let resp = client.get(format!("{base}/api/validate")).send().await.unwrap();
    assert_eq!(resp.status(), 410, "GET /api/validate");

    let page = client.get(format!("{base}/validate")).send().await.unwrap();
    assert_eq!(page.status(), 410);
    let html = page.text().await.unwrap();
    assert!(!html.contains("<form"), "the notice page offers no form");
    assert!(!html.contains("href=\"/validate\""), "nav link is removed");

    let contacted = tokio::time::timeout(Duration::from_millis(300), upstream.accept()).await;
    assert!(contacted.is_err(), "the server contacted the validator upstream");
}
