use super::*;
use crate::test_support::{drop_test_schema, insert_test_agent, insert_test_channel, test_pool};
fn pulls() -> Vec<PullSnapshot> {
    (1..=2)
        .map(|i| PullSnapshot {
            number: i,
            title: format!("Layer {i}"),
            url: format!("https://github.com/example/stack/pull/{i}"),
            state: "OPEN".into(),
            head_ref_oid: format!("{i:040x}"),
            base_ref_oid: format!("{:040x}", i - 1),
            head_ref_name: format!("layer{i}"),
            base_ref_name: format!("layer{}", i - 1),
        })
        .collect()
}
async fn setup(pool: &SqlitePool) -> StackReview {
    let channel = insert_test_channel(pool, "stack-fixture").await.unwrap();
    let agent = insert_test_agent(pool, "stack-agent").await.unwrap();
    create_record(
        pool,
        CreateRequest {
            channel_id: channel,
            agent_id: agent,
            request_id: Uuid::new_v4(),
            pulls: pulls(),
        },
        "example/stack".into(),
        pulls(),
    )
    .await
    .unwrap()
}
async fn run_for(pool: &SqlitePool, s: &StackReview) -> (Uuid, Uuid) {
    let inbox = s.stages[s.current].inbox_id.unwrap();
    let work: Uuid = sqlx::query_scalar("select work_item_id from agent_inbox_items where id=?")
        .bind(inbox)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("update agent_work_items set status='running' where id=?")
        .bind(work)
        .execute(pool)
        .await
        .unwrap();
    let run:Uuid=sqlx::query_scalar("insert into agent_runs(agent_id,work_item_id,command,status) values (?,?,'synthetic','running') returning id").bind(s.agent_id).bind(work).fetch_one(pool).await.unwrap();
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
#[test]
fn linear_stack_and_version_changes_are_validated() {
    let good = pulls();
    assert!(validate_chain(&good).is_ok());
    let mut changed = good.clone();
    changed.reverse();
    assert!(validate_chain(&changed).is_err());
    let mut changed = good.clone();
    changed[1].base_ref_oid = "f".repeat(40);
    assert!(validate_chain(&changed).is_err());
    assert!(!same_versions(&good, &changed));
    let mut changed = good.clone();
    changed[0].state = "MERGED".into();
    assert!(!same_versions(&good, &changed));
    let mut changed = good.clone();
    changed[0].title = "New title".into();
    assert!(same_versions(&good, &changed));
    assert!(validate_numbers(&[1, 1]).is_err());
    assert!(validate_numbers(&[1]).is_err());
}
#[tokio::test]
async fn explicit_receipt_is_scoped_serial_and_durable() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let initial = setup(&pool).await;
    dispatch_stage(&pool, initial.clone()).await.unwrap();
    dispatch_stage(&pool, initial.clone()).await.unwrap(); // stale dispatch cannot duplicate inbox
    let count: i64 = sqlx::query_scalar("select count(*) from agent_inbox_items where task_id=?")
        .bind(initial.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let s = load(&pool, initial.id).await.unwrap();
    let token = s.stages[0].token;
    let (run, work) = run_for(&pool, &s).await;
    assert!(
        complete_stage(&pool, Uuid::new_v4(), run, s.id, token, "report".into())
            .await
            .is_err()
    );
    assert!(complete_stage(
        &pool,
        s.agent_id,
        Uuid::new_v4(),
        s.id,
        token,
        "report".into()
    )
    .await
    .is_err());
    assert!(complete_stage(
        &pool,
        s.agent_id,
        run,
        s.id,
        Uuid::new_v4(),
        "report".into()
    )
    .await
    .is_err());
    action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "pause".into(),
        },
    )
    .await
    .unwrap();
    complete_stage(
        &pool,
        s.agent_id,
        run,
        s.id,
        token,
        "Shared invariants and test plan".into(),
    )
    .await
    .unwrap();
    assert!(
        complete_stage(&pool, s.agent_id, run, s.id, token, "duplicate".into())
            .await
            .is_err()
    );
    let paused = load(&pool, s.id).await.unwrap();
    assert_eq!(paused.current, 1);
    assert_eq!(paused.status, "paused");
    tick_stack(&pool, paused.clone()).await.unwrap();
    assert!(load(&pool, s.id).await.unwrap().stages[1]
        .inbox_id
        .is_none());
    let resumed = action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "resume".into(),
        },
    )
    .await
    .unwrap();
    tick_stack(&pool, resumed.clone()).await.unwrap(); // completion receipt alone must not overlap the still-running turn
    assert!(load(&pool, s.id).await.unwrap().stages[1]
        .inbox_id
        .is_none());
    finish(&pool, run, work).await;
    continue_after_version_check(&pool, resumed, Ok(pulls()))
        .await
        .unwrap();
    let second = load(&pool, s.id).await.unwrap();
    assert!(second.stages[1].inbox_id.is_some());
    assert_eq!(
        second.stages[0].report.as_deref(),
        Some("Shared invariants and test plan")
    );
    assert!(stage_prompt(&second).contains("Shared invariants and test plan"));
    assert!(stage_prompt(&second).contains(&second.pulls[0].base_ref_oid));
    // Restart loads DB state, with no duplicate stage.
    tick_stack(&pool, second.clone()).await.unwrap();
    let count: i64 = sqlx::query_scalar("select count(*) from agent_inbox_items where task_id=?")
        .bind(s.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "cancel".into(),
        },
    )
    .await
    .unwrap();
    let (run, _) = run_for(&pool, &second).await;
    assert!(complete_stage(
        &pool,
        s.agent_id,
        run,
        s.id,
        second.stages[1].token,
        "late report".into()
    )
    .await
    .is_err());
    drop_test_schema(pool, path).await;
}
#[tokio::test]
async fn interruption_requires_retry_and_old_tokens_are_rejected() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let s = setup(&pool).await;
    dispatch_stage(&pool, s.clone()).await.unwrap();
    let s = load(&pool, s.id).await.unwrap();
    let (run, work) = run_for(&pool, &s).await;
    finish(&pool, run, work).await;
    tick_stack(&pool, s.clone()).await.unwrap();
    assert_eq!(load(&pool, s.id).await.unwrap().status, "failed");
    let retried = action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "retry".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(retried.current, 0);
    assert_ne!(retried.stages[0].token, s.stages[0].token);
    dispatch_stage(&pool, retried.clone()).await.unwrap();
    let fresh = load(&pool, s.id).await.unwrap();
    let (run, _) = run_for(&pool, &fresh).await;
    assert!(complete_stage(
        &pool,
        s.agent_id,
        run,
        s.id,
        s.stages[0].token,
        "stale".into()
    )
    .await
    .is_err());
    complete_stage(
        &pool,
        s.agent_id,
        run,
        s.id,
        fresh.stages[0].token,
        "fresh".into(),
    )
    .await
    .unwrap();
    drop_test_schema(pool, path).await;
}
#[tokio::test]
async fn changed_versions_stop_without_dispatch_and_reports_survive() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let s = setup(&pool).await;
    let mut changed = pulls();
    changed[1].head_ref_oid = "f".repeat(40);
    continue_after_version_check(&pool, s.clone(), Ok(changed))
        .await
        .unwrap();
    let updated = load(&pool, s.id).await.unwrap();
    assert_eq!(updated.status, "changed");
    assert!(updated.stages[0].inbox_id.is_none());
    assert!(action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "resume".into()
        }
    )
    .await
    .is_err());
    assert!(action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "retry".into()
        }
    )
    .await
    .is_err());
    drop_test_schema(pool, path).await;
}
#[tokio::test]
async fn create_is_idempotent_and_overlapping_stack_is_rejected() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let s = setup(&pool).await;
    let request = || CreateRequest {
        channel_id: s.channel_id,
        agent_id: s.agent_id,
        request_id: s.id,
        pulls: pulls(),
    };
    let again = create_record(&pool, request(), s.repository.clone(), pulls())
        .await
        .unwrap();
    assert_eq!(again.task_id, s.task_id);
    let mut different = request();
    different.request_id = Uuid::new_v4();
    assert!(
        create_record(&pool, different, s.repository.clone(), pulls())
            .await
            .is_err()
    );
    action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "cancel".into(),
        },
    )
    .await
    .unwrap();
    let mut new = request();
    new.request_id = Uuid::new_v4();
    assert!(create_record(&pool, new, s.repository.clone(), pulls())
        .await
        .is_ok());
    drop_test_schema(pool, path).await;
}
#[test]
fn completion_control_event_parses_full_report() {
    let id = Uuid::new_v4();
    let token = Uuid::new_v4();
    let event:crate::events::control::AgentEvent=serde_json::from_value(serde_json::json!({"type":"stack_review_stage_complete","stack_id":id,"token":token,"report":"## Findings\nNo blockers"})).unwrap();
    assert!(
        matches!(event,crate::events::control::AgentEvent::StackReviewStageComplete{stack_id,..} if stack_id==id)
    );
}

#[tokio::test]
async fn full_stack_finishes_only_after_synthesis_and_keeps_single_pr_anchors_untouched() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let initial = setup(&pool).await;
    for index in 0..4 {
        let s = load(&pool, initial.id).await.unwrap();
        assert_eq!(s.current, index);
        continue_after_version_check(&pool, s, Ok(pulls()))
            .await
            .unwrap();
        let s = load(&pool, initial.id).await.unwrap();
        let (run, work) = run_for(&pool, &s).await;
        complete_stage(
            &pool,
            s.agent_id,
            run,
            s.id,
            s.stages[index].token,
            format!("Report {index}: checked exact base/head. Tests not run (synthetic)."),
        )
        .await
        .unwrap();
        finish(&pool, run, work).await;
    }
    let s = load(&pool, initial.id).await.unwrap();
    assert_eq!(s.status, "running");
    continue_after_version_check(&pool, s, Ok(pulls()))
        .await
        .unwrap();
    let s = load(&pool, initial.id).await.unwrap();
    assert_eq!(s.status, "completed");
    assert_eq!(s.current, 4);
    assert!(s.stages.iter().all(|stage| stage.report.is_some()));
    let task_status: String = sqlx::query_scalar("select status from tasks where id=?")
        .bind(s.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(task_status, "in_review");
    let anchors: i64 = sqlx::query_scalar("select count(*) from github_resource_threads")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(anchors, 0);
    let inboxes: i64 = sqlx::query_scalar("select count(*) from agent_inbox_items where task_id=?")
        .bind(s.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(inboxes, 4);
    drop_test_schema(pool, path).await;
}
#[tokio::test]
async fn stale_worker_cannot_dispatch_after_pause_and_network_failure_can_retry() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let s = setup(&pool).await;
    action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "pause".into(),
        },
    )
    .await
    .unwrap();
    continue_after_version_check(&pool, s.clone(), Ok(pulls()))
        .await
        .unwrap();
    let paused = load(&pool, s.id).await.unwrap();
    assert!(paused.stages[0].inbox_id.is_none());
    assert_eq!(paused.status, "paused");
    let s = action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "resume".into(),
        },
    )
    .await
    .unwrap();
    continue_after_version_check(&pool, s.clone(), Err("network unavailable".into()))
        .await
        .unwrap();
    let failed = load(&pool, s.id).await.unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.stages[0].inbox_id.is_none());
    let resumed = action(
        &pool,
        ActionRequest {
            id: s.id,
            action: "retry".into(),
        },
    )
    .await
    .unwrap();
    continue_after_version_check(&pool, resumed, Ok(pulls()))
        .await
        .unwrap();
    assert!(load(&pool, s.id).await.unwrap().stages[0]
        .inbox_id
        .is_some());
    drop_test_schema(pool, path).await;
}

#[tokio::test]
async fn persisted_outbox_recovers_without_duplicate_and_history_omits_reports() {
    let (pool, path) = test_pool().await.expect("isolated database");
    let s = setup(&pool).await;
    dispatch_stage(&pool, s.clone()).await.unwrap();
    let mut s = load(&pool, s.id).await.unwrap();
    let inbox = s.stages[0].inbox_id.unwrap();
    // Emulate the commit-to-wake crash window: durable inbox, no queued work yet.
    sqlx::query("delete from agent_work_items where task_id=?")
        .bind(s.task_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update agent_inbox_items set state='unread' where id=?")
        .bind(inbox)
        .execute(&pool)
        .await
        .unwrap();
    tick_stack(&pool, s.clone()).await.unwrap();
    let count: i64 = sqlx::query_scalar("select count(*) from agent_inbox_items where task_id=?")
        .bind(s.task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let work: Option<Uuid> =
        sqlx::query_scalar("select work_item_id from agent_inbox_items where id=?")
            .bind(inbox)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(work.is_some());
    s.stages[0].report = Some("private large report ".repeat(1000));
    save(&pool, s.clone()).await.unwrap();
    let history = list(&pool, s.channel_id).await.unwrap();
    assert_eq!(history.len(), 1);
    let json = serde_json::to_string(&history).unwrap();
    assert!(!json.contains("private large report"));
    assert!(json.len() < 2000);
    assert!(load(&pool, s.id).await.unwrap().stages[0].report.is_some());
    drop_test_schema(pool, path).await;
}
