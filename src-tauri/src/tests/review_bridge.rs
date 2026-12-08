use super::*;
use crate::test_support::{
    drop_test_schema, insert_test_agent, insert_test_channel, test_pool_with_connections,
};
use std::sync::Arc;
use tokio::sync::RwLock;
async fn setup() -> (
    SqlitePool,
    String,
    Session,
    Arc<RwLock<Value>>,
    tokio::task::JoinHandle<()>,
) {
    let (pool, path) = test_pool_with_connections(5).await.unwrap();
    let channel = insert_test_channel(&pool, "review-fixture").await.unwrap();
    let agent = insert_test_agent(&pool, "review-agent").await.unwrap();
    let root:Uuid=sqlx::query_scalar("insert into messages(channel_id,sender_name,sender_role,body,is_task) values (?,'Me','owner','Review',true) returning id").bind(channel).fetch_one(&pool).await.unwrap();
    let task:Uuid=sqlx::query_scalar("insert into tasks(message_id,channel_id,title,status,assignee_agent_id,version) values (?,?,'Review','in_progress',?,1) returning id").bind(root).bind(channel).bind(agent).fetch_one(&pool).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let id = Uuid::new_v4();
    let s = Session {
        id,
        logical_id: id,
        previous_id: None,
        channel_id: channel,
        agent_id: agent,
        thread_root_id: root,
        task_id: task,
        source: Source {
            kind: "local".into(),
            repository: "/fixture".into(),
            base: "a".repeat(40),
            head: "b".repeat(40),
            label: "main → feature".into(),
        },
        workspace: "/fixture/review".into(),
        status: "ready".into(),
        report_alias: Some("fixture".into()),
        report_id: Some("report-fixture".into()),
        server_url: Some(url),
        instance_id: Some("server-fixture".into()),
        error: None,
        paused: false,
        active_inbox: None,
        revision: 0,
    };
    sqlx::query("insert into gv_sessions(id,channel_id,agent_id,task_id,data,secret,created_at) values (?,?,?,?,?,'fixture-secret',?)").bind(s.id).bind(channel).bind(agent).bind(task).bind(serde_json::to_string(&s).unwrap()).bind(now()).execute(&pool).await.unwrap();
    let snapshot = Arc::new(RwLock::new(
        json!({"bindingId":id,"reportId":"report-fixture","instanceId":"server-fixture","baseCommit":s.source.base,"headCommit":s.source.head,"comments":[{"id":"comment-one","body":"Why retry?","file":"src/retry.rs","line":5,"codeVersion":"new","createdAt":"2026-01-01","deletedAt":null}]}),
    ));
    let state = snapshot.clone();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/api/lantor/snapshot",
            axum::routing::get(move |headers: axum::http::HeaderMap| {
                let state = state.clone();
                async move {
                    assert_eq!(
                        headers.get("authorization").unwrap(),
                        "Bearer fixture-secret"
                    );
                    axum::Json(state.read().await.clone())
                }
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    (pool, path, s, snapshot, server)
}
async fn ds(pool: &SqlitePool, s: &Session) -> Discussion {
    discussions(&mut pool.acquire().await.unwrap(), s.id)
        .await
        .unwrap()
        .remove(0)
}
async fn flush(pool: &SqlitePool, s: &Session) {
    sqlx::query("update gv_discussions set changed_at=?,pending_since=? where session_id=?")
        .bind(now() - 30)
        .bind(now() - 30)
        .bind(s.id)
        .execute(pool)
        .await
        .unwrap();
    pump(pool, s).await.unwrap();
}
async fn run(pool: &SqlitePool, s: &Session) -> (Uuid, Uuid) {
    let s = load(pool, s.id).await.unwrap();
    let work: Uuid = sqlx::query_scalar("select work_item_id from agent_inbox_items where id=?")
        .bind(s.active_inbox)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("update agent_work_items set status='running' where id=?")
        .bind(work)
        .execute(pool)
        .await
        .unwrap();
    let run:Uuid=sqlx::query_scalar("insert into agent_runs(agent_id,work_item_id,command,status) values (?,?,'fixture','running') returning id").bind(s.agent_id).bind(work).fetch_one(pool).await.unwrap();
    (run, work)
}
async fn finish(pool: &SqlitePool, run: Uuid, work: Uuid) {
    sqlx::query("update agent_runs set status='completed' where id=?")
        .bind(run)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update agent_work_items set status='completed' where id=?")
        .bind(work)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update agent_inbox_items set state='archived' where work_item_id=?")
        .bind(work)
        .execute(pool)
        .await
        .unwrap();
}
fn request(s: &Session, d: &Discussion, action: &str, id: Uuid) -> BridgeRequest {
    BridgeRequest {
        binding_id: s.id,
        report_id: s.report_id.clone().unwrap(),
        action: action.into(),
        discussion_id: Some(d.id),
        request_id: Some(id),
        revision: Some(d.revision),
        body: Some("Follow-up".into()),
        value: Some(true),
        input: None,
        confirmed: None,
    }
}
#[tokio::test]
async fn comments_dispatch_once_reply_is_scoped_and_followups_serialize() {
    let (pool, path, s, _, server) = setup().await;
    sync(&pool, &s).await.unwrap();
    sync(&pool, &s).await.unwrap();
    assert_eq!(ds(&pool, &s).await.posts.len(), 1);
    flush(&pool, &s).await;
    let (r, w) = run(&pool, &s).await;
    let d = ds(&pool, &s).await;
    assert_eq!(d.status, "responding");
    assert!(reply(
        &pool,
        Uuid::new_v4(),
        r,
        s.id,
        d.id,
        d.revision,
        Uuid::new_v4(),
        "answer".into()
    )
    .await
    .is_err());
    assert!(reply(
        &pool,
        s.agent_id,
        Uuid::new_v4(),
        s.id,
        d.id,
        d.revision,
        Uuid::new_v4(),
        "answer".into()
    )
    .await
    .is_err());
    let key = Uuid::new_v4();
    reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        key,
        "Answer".into(),
    )
    .await
    .unwrap();
    reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        key,
        "Answer".into(),
    )
    .await
    .unwrap();
    assert!(reply(
        &pool,
        s.agent_id,
        Uuid::new_v4(),
        s.id,
        d.id,
        d.revision,
        key,
        "Answer".into()
    )
    .await
    .is_err());
    assert_eq!(ds(&pool, &s).await.posts.len(), 2);
    assert!(!ds(&pool, &s).await.resolved);
    assert!(reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        key,
        "Changed".into()
    )
    .await
    .is_err());
    let key = Uuid::new_v4();
    bridge(&pool, "fixture-secret", request(&s, &d, "followup", key))
        .await
        .unwrap();
    bridge(&pool, "fixture-secret", request(&s, &d, "followup", key))
        .await
        .unwrap();
    assert_eq!(ds(&pool, &s).await.posts.len(), 3);
    let prior = load(&pool, s.id).await.unwrap().active_inbox;
    flush(&pool, &s).await;
    assert_eq!(load(&pool, s.id).await.unwrap().active_inbox, prior);
    assert!(reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        Uuid::new_v4(),
        "Stale".into()
    )
    .await
    .is_err());
    finish(&pool, r, w).await;
    flush(&pool, &s).await;
    let (r, w) = run(&pool, &s).await;
    let d = ds(&pool, &s).await;
    assert_eq!(d.revision, 2);
    reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        Uuid::new_v4(),
        "Second answer".into(),
    )
    .await
    .unwrap();
    finish(&pool, r, w).await;
    sync(&pool, &s).await.unwrap();
    flush(&pool, &s).await;
    assert!(load(&pool, s.id).await.unwrap().active_inbox.is_none());
    assert_eq!(ds(&pool, &s).await.posts.len(), 4);
    let count: i64 = sqlx::query_scalar("select count(*) from gv_deliveries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    server.abort();
    drop_test_schema(pool, path).await;
}
#[tokio::test]
async fn deletion_disconnect_pause_and_explicit_retry_preserve_state() {
    let (pool, path, s, snapshot, server) = setup().await;
    sync(&pool, &s).await.unwrap();
    let d = ds(&pool, &s).await;
    assert!(
        bridge(&pool, "wrong", request(&s, &d, "followup", Uuid::new_v4()))
            .await
            .is_err()
    );
    let mut pause = request(&s, &d, "pause", Uuid::new_v4());
    pause.revision = Some(s.revision);
    bridge(&pool, "fixture-secret", pause).await.unwrap();
    flush(&pool, &s).await;
    assert!(load(&pool, s.id).await.unwrap().active_inbox.is_none());
    let mut pause = request(&s, &d, "pause", Uuid::new_v4());
    pause.revision = Some(load(&pool, s.id).await.unwrap().revision);
    pause.value = Some(false);
    bridge(&pool, "fixture-secret", pause).await.unwrap();
    flush(&pool, &s).await;
    let (r, w) = run(&pool, &s).await;
    finish(&pool, r, w).await;
    flush(&pool, &s).await;
    assert_eq!(ds(&pool, &s).await.status, "failed");
    let d = ds(&pool, &s).await;
    bridge(
        &pool,
        "fixture-secret",
        request(&s, &d, "retry", Uuid::new_v4()),
    )
    .await
    .unwrap();
    flush(&pool, &s).await;
    let (r, _) = run(&pool, &s).await;
    let d = ds(&pool, &s).await;
    snapshot.write().await["reportId"] = json!("wrong-report");
    assert!(sync(&pool, &s).await.is_err());
    assert_eq!(ds(&pool, &s).await.revision, d.revision);
    snapshot.write().await["reportId"] = json!("report-fixture");
    let older_snapshot = snapshot.read().await.clone();
    snapshot.write().await["comments"][0]["deletedAt"] = json!("2026-01-02");
    assert!(reply(
        &pool,
        s.agent_id,
        r,
        s.id,
        d.id,
        d.revision,
        Uuid::new_v4(),
        "Deleted reply".into()
    )
    .await
    .is_err());
    assert_eq!(ds(&pool, &s).await.status, "deleted");
    reconcile(&pool, &s, &older_snapshot).await.unwrap();
    assert_eq!(ds(&pool, &s).await.status, "deleted");
    server.abort();
    assert!(sync(&pool, &s).await.is_err());
    assert_eq!(ds(&pool, &s).await.posts.len(), 1);
    drop_test_schema(pool, path).await;
}
#[test]
fn event_contract_and_loopback_guards() {
    for url in [
        "https://127.0.0.1:22/",
        "http://example.com/",
        "http://127.0.0.1/path",
        "http://user@127.0.0.1/",
        "http://127.0.0.1/?target=evil",
    ] {
        assert!(loopback(url).is_err());
    }
    assert!(loopback("http://127.0.0.1:12345/").is_ok());
    let event: crate::events::control::AgentEvent = serde_json::from_value(
        json!({"type":"git_viewed_ready","session_id":Uuid::new_v4(),"report_alias":"fixture"}),
    )
    .unwrap();
    assert!(matches!(
        event,
        crate::events::control::AgentEvent::GitViewedReady { .. }
    ));
    assert!(validate_body("").is_err());
    assert!(validate_body(&"x".repeat(65537)).is_err());
}

#[tokio::test]
async fn local_preview_pins_merge_base_and_ignores_dirty_worktree() {
    let dir = std::env::temp_dir().join(format!("review-source-{}", Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.email", "fixture@example.invalid"]);
    git(&["config", "user.name", "Fixture"]);
    std::fs::write(dir.join("code.rs"), "base\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "base"]);
    let base = git(&["rev-parse", "HEAD"]);
    git(&["checkout", "-b", "feature"]);
    std::fs::write(dir.join("code.rs"), "head\n").unwrap();
    git(&["commit", "-am", "head"]);
    let head = git(&["rev-parse", "HEAD"]);
    std::fs::write(dir.join("code.rs"), "UNCOMMITTED\n").unwrap();
    let input = SourceRequest {
        kind: "local".into(),
        repository: dir.to_string_lossy().into_owned(),
        base_ref: "main".into(),
        head_ref: "feature".into(),
    };
    let source = preview(input.clone()).await.unwrap();
    assert_eq!(source.base, base);
    assert_eq!(source.head, head);
    let mut invalid = input;
    invalid.head_ref = "--help".into();
    assert!(preview(invalid).await.is_err());
    std::fs::remove_dir_all(dir).unwrap();
    for url in [
        "http://github.com/a/b/pull/1",
        "https://github.com.evil/a/b/pull/1",
        "https://user@github.com/a/b/pull/1",
    ] {
        assert!(preview(SourceRequest {
            kind: "pr".into(),
            repository: url.into(),
            base_ref: "".into(),
            head_ref: "".into()
        })
        .await
        .is_err());
    }
}

#[tokio::test]
#[ignore = "requires an isolated git-viewed fixture and integration binary"]
async fn real_managed_server_registration_proxy_and_recovery() {
    let workspace =
        std::env::var("LANTOR_TEST_REVIEW_WORKSPACE").expect("isolated fixture workspace");
    let source: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{workspace}/source.json")).unwrap())
            .unwrap();
    let (pool, path, s, _, fake) = setup().await;
    sync(&pool, &s).await.unwrap();
    flush(&pool, &s).await;
    let (r, _) = run(&pool, &s).await;
    fake.abort();
    let mut s = load(&pool, s.id).await.unwrap();
    s.status = "preparing".into();
    s.workspace = workspace;
    s.source.repository = source["repository"].as_str().unwrap().into();
    s.source.base = source["base"].as_str().unwrap().into();
    s.source.head = source["head"].as_str().unwrap().into();
    s.report_alias = None;
    s.report_id = None;
    s.instance_id = None;
    s.server_url = None;
    save(&mut pool.acquire().await.unwrap(), &mut s)
        .await
        .unwrap();
    sqlx::query("update gv_sessions set secret=? where id=?")
        .bind("01234567890123456789012345678901")
        .bind(s.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into gv_task_attachments(task_id,entry_id) values (?,?)")
        .bind(s.task_id)
        .bind(s.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update tasks set status='done',version=7 where id=?")
        .bind(s.task_id)
        .execute(&pool)
        .await
        .unwrap();
    register(&pool, s.agent_id, r, s.id, "bridge-e2e".into())
        .await
        .unwrap();
    let s = load(&pool, s.id).await.unwrap();
    assert_eq!(s.status, "ready");
    let ready_message:String=sqlx::query_scalar("select body from messages where thread_root_id=? and body like 'Review ready%' order by rowid desc limit 1").bind(s.thread_root_id).fetch_one(&pool).await.unwrap();
    assert!(ready_message.contains(&format!("/reviews/{}/", s.id)));
    assert!(ready_message.contains("Local review"));
    assert!(ready_message.contains("Public review"));
    if let Some(public) = links::for_entry(s.id).public {
        assert!(ready_message.contains(&public));
    }
    let task_state: (String, i64) = sqlx::query_as("select status,version from tasks where id=?")
        .bind(s.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(task_state, ("done".into(), 7));
    let snapshot = fetch_snapshot(&pool, &s).await.unwrap();
    assert_eq!(snapshot["headCommit"], source["head"]);
    let (code, mime, body) = proxy(&pool, s.id, "", "GET", vec![]).await.unwrap();
    assert_eq!(code, 200);
    assert!(mime.contains("text/html"));
    assert!(String::from_utf8(body).unwrap().contains("app.js"));
    assert!(proxy(&pool, s.id, "api/lantor/snapshot", "GET", vec![])
        .await
        .is_err());
    assert!(proxy(&pool, s.id, "api/shutdown", "POST", vec![])
        .await
        .is_err());
    // Simulate a crash after server publication but before session registration.
    let mut pending = s.clone();
    pending.status = "preparing".into();
    pending.report_alias = None;
    pending.report_id = None;
    pending.server_url = None;
    pending.instance_id = None;
    save(&mut pool.acquire().await.unwrap(), &mut pending)
        .await
        .unwrap();
    register(&pool, s.agent_id, r, s.id, "bridge-e2e".into())
        .await
        .unwrap();
    assert_eq!(load(&pool, s.id).await.unwrap().instance_id, s.instance_id);
    let bin = std::env::var("LANTOR_GIT_VIEWED_BIN").unwrap();
    let stop = |instance: &str| {
        std::process::Command::new(&bin)
            .args(["server", "stop", instance])
            .output()
            .unwrap()
    };
    assert!(stop(s.instance_id.as_deref().unwrap()).status.success());
    // Stop receipt waits for shutdown; recovery validates the immutable report again.
    // A dropped response can time out after process exit instead of refusing TCP.
    // Discovery must prove the old instance is no longer active before recovery.
    let blackhole = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut disconnected = s.clone();
    disconnected.server_url = Some(format!("http://{}/", blackhole.local_addr().unwrap()));
    sessions::recover_server(&pool, &disconnected)
        .await
        .unwrap();
    drop(blackhole);
    let current = load(&pool, s.id).await.unwrap();
    assert_ne!(current.instance_id, s.instance_id);
    assert_eq!(current.report_id, s.report_id);
    fetch_snapshot(&pool, &current).await.unwrap();
    assert!(stop(current.instance_id.as_deref().unwrap())
        .status
        .success());
    drop_test_schema(pool, path).await;
}

#[tokio::test]
async fn in_place_update_preserves_entry_thread_and_discussions_and_rejects_races() {
    let (pool, path, mut s, snapshot, server) = setup().await;
    let repo = std::env::temp_dir().join(format!("lantor-update-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["init"]);
    std::fs::write(repo.join("code.rs"), "fn first() {}\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "first"]);
    let base = git(&["rev-parse", "HEAD"]);
    std::fs::write(repo.join("code.rs"), "fn first() {}\nfn second() {}\n").unwrap();
    git(&["commit", "-am", "second"]);
    let head = git(&["rev-parse", "HEAD"]);
    s.source.repository = repo.to_string_lossy().into_owned();
    s.source.base = base.clone();
    s.source.head = base.clone();
    s.workspace = repo.to_string_lossy().into_owned();
    save(&mut pool.acquire().await.unwrap(), &mut s)
        .await
        .unwrap();
    {
        let mut snap = snapshot.write().await;
        snap["baseCommit"] = json!(base);
        snap["headCommit"] = json!(base);
    }
    sync(&pool, &s).await.unwrap();
    let discussion = ds(&pool, &s).await;
    let id = Uuid::new_v4();
    let input = SourceRequest {
        kind: "local".into(),
        repository: s.source.repository.clone(),
        base_ref: base.clone(),
        head_ref: head,
    };
    let confirmed = preview(input.clone()).await.unwrap();
    let request = |id| CreateRequest {
        request_id: id,
        channel_id: s.channel_id,
        agent_id: s.agent_id,
        input: input.clone(),
        confirmed: confirmed.clone(),
        previous_id: Some(s.id),
    };
    let child = updates::create(&pool, request(id)).await.unwrap();
    assert_eq!(child.thread_root_id, s.thread_root_id);
    assert_eq!(child.task_id, s.task_id);
    assert_eq!(child.workspace, s.workspace);
    assert_eq!(updates::current(&pool, s.id).await.unwrap(), s.id);
    assert_eq!(updates::create(&pool, request(id)).await.unwrap().id, id);
    assert!(updates::create(&pool, request(Uuid::new_v4()))
        .await
        .unwrap_err()
        .contains("conflict"));
    let mut failed = load(&pool, id).await.unwrap();
    failed.status = "failed".into();
    save(&mut pool.acquire().await.unwrap(), &mut failed)
        .await
        .unwrap();
    assert_eq!(updates::current(&pool, s.id).await.unwrap(), s.id);
    retry_preparation(&pool, id).await.unwrap();
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    updates::activate(&mut tx, id).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(updates::current(&pool, s.id).await.unwrap(), s.id);
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    updates::activate(&mut tx, id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(updates::current(&pool, s.id).await.unwrap(), id);
    assert!(updates::activate(&mut pool.acquire().await.unwrap(), id)
        .await
        .is_err());
    assert_eq!(ds(&pool, &s).await.id, discussion.id);
    assert!(discussions(&mut pool.acquire().await.unwrap(), id)
        .await
        .unwrap()
        .is_empty());
    assert!(updates::belongs(&pool, s.id, id).await.unwrap());
    assert!(!updates::belongs(&pool, Uuid::new_v4(), id).await.unwrap());
    let listed = list(&pool, s.channel_id).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["entryId"], json!(s.id));
    assert_eq!(listed[0]["id"], json!(id));
    assert!(listed[0]["links"]["local"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/reviews/{}/", s.id)));
    server.abort();
    drop_test_schema(pool, path).await;
    std::fs::remove_dir_all(repo).unwrap();
}
