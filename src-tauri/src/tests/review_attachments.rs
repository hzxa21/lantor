use super::*;
use crate::test_support::{
    drop_test_schema, insert_test_agent, insert_test_channel, test_pool_with_connections,
};

#[tokio::test]
async fn attaches_once_to_the_existing_pr_task_after_its_work_finishes() {
    let (pool, path) = test_pool_with_connections(5).await.unwrap();
    let channel_id = insert_test_channel(&pool, "fixture").await.unwrap();
    let other_channel = insert_test_channel(&pool, "other").await.unwrap();
    let agent = insert_test_agent(&pool, "reviewer").await.unwrap();
    let thread: Uuid = sqlx::query_scalar(
        "insert into messages(channel_id,sender_name,sender_role,body,is_task)
         values (?,'Me','owner','Original review',true) returning id",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let task_id: Uuid = sqlx::query_scalar(
        "insert into tasks(message_id,channel_id,title,status,assignee_agent_id,version)
         values (?,?,'Original review','done',?,4) returning id",
    )
    .bind(thread)
    .bind(channel_id)
    .bind(agent)
    .fetch_one(&pool)
    .await
    .unwrap();
    let pull_url = "https://github.com/example/project/pull/12";
    sqlx::query(
        "insert into github_resource_threads(channel_id,repository_id,resource_kind,
         resource_number,resource_url,thread_root_id,task_id,head_sha)
         values (?,'fixture','pull_request',12,?,?,?,'old-head')",
    )
    .bind(channel_id)
    .bind(pull_url)
    .bind(thread)
    .bind(task_id)
    .execute(&pool)
    .await
    .unwrap();
    let request = ReviewTaskRequest {
        channel_id,
        task_id,
    };
    let loaded = load_task_review(&pool, request.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded["pullUrl"], pull_url);
    assert_eq!(loaded["agentId"], json!(agent));
    assert!(loaded["review"].is_null());
    assert!(load_task_review(
        &pool,
        ReviewTaskRequest {
            channel_id: other_channel,
            task_id
        }
    )
    .await
    .unwrap()
    .is_none());
    let get_target = || async {
        target(&mut pool.acquire().await.unwrap(), &request)
            .await
            .unwrap()
            .unwrap()
    };
    let source = Source {
        kind: "pr".into(),
        repository: "example/project".into(),
        base: "a".repeat(40),
        head: "b".repeat(40),
        label: pull_url.into(),
    };
    let other_source = Source {
        label: "https://github.com/example/project/pull/99".into(),
        ..source.clone()
    };
    assert!(
        store_attachment(&pool, request.clone(), get_target().await, other_source)
            .await
            .is_err()
    );
    let queued:Uuid=sqlx::query_scalar(
        "insert into agent_inbox_items(agent_id,channel_id,thread_root_id,source_message_id,task_id,kind,title)
         values (?,?,?, ?,?,'task_assigned','Original work') returning id")
        .bind(agent).bind(channel_id).bind(thread).bind(thread).bind(task_id).fetch_one(&pool).await.unwrap();
    assert!(
        store_attachment(&pool, request.clone(), get_target().await, source.clone())
            .await
            .unwrap_err()
            .contains("still running or queued")
    );
    sqlx::query("update agent_inbox_items set state='archived' where id=?")
        .bind(queued)
        .execute(&pool)
        .await
        .unwrap();

    let (first, second) = tokio::join!(
        store_attachment(&pool, request.clone(), get_target().await, source.clone()),
        store_attachment(&pool, request.clone(), get_target().await, source.clone())
    );
    let first = first.unwrap();
    assert_eq!(first["id"], second.unwrap()["id"]);
    assert_eq!(first["threadRootId"], json!(thread));
    assert_eq!(first["taskId"], json!(task_id));
    assert_eq!(first["agentId"], json!(agent));
    let status:(String,i64,String)=sqlx::query_as(
        "select t.status,t.version,g.head_sha from tasks t join github_resource_threads g on g.task_id=t.id where t.id=?")
        .bind(task_id).fetch_one(&pool).await.unwrap();
    assert_eq!(status, ("done".into(), 4, "old-head".into()));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from tasks")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    assert!(has_preparation(&mut pool.acquire().await.unwrap(), task_id)
        .await
        .unwrap());
    let loaded = load_task_review(&pool, request).await.unwrap().unwrap();
    assert_eq!(loaded["review"]["id"], first["id"]);
    // An auxiliary review run is visible on the original task, but completion
    // may not move that task to in_review.
    sqlx::query("update tasks set status='todo' where id=?")
        .bind(task_id)
        .execute(&pool)
        .await
        .unwrap();
    let payload = review_inbox_payload(&mut pool.acquire().await.unwrap(), task_id)
        .await
        .unwrap();
    sqlx::query("update agent_inbox_items set payload=? where id=?")
        .bind(payload)
        .bind(queued)
        .execute(&pool)
        .await
        .unwrap();
    let work: Uuid = sqlx::query_scalar(
        "insert into agent_work_items(agent_id,task_id,inbox_item_id,title,status)
         values (?,?,?,'Attached preparation','done') returning id",
    )
    .bind(agent)
    .bind(task_id)
    .bind(queued)
    .fetch_one(&pool)
    .await
    .unwrap();
    crate::agent_work_dispatch::mark_task_after_work_item_finished(
        &pool,
        work,
        agent,
        Uuid::new_v4(),
        "done",
    )
    .await
    .unwrap();
    let task_status: String = sqlx::query_scalar("select status from tasks where id=?")
        .bind(task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(task_status, "todo");
    let workspace = first["workspace"].as_str().unwrap();
    std::fs::remove_dir(workspace).unwrap();
    drop_test_schema(pool, path).await;
}
