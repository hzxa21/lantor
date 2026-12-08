use super::*;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewTaskRequest {
    pub channel_id: Uuid,
    pub task_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachReviewRequest {
    #[serde(flatten)]
    pub target: ReviewTaskRequest,
    pub agent_id: Uuid,
    pub confirmed: Source,
}

#[derive(sqlx::FromRow)]
struct Target {
    thread_root_id: Uuid,
    resource_url: String,
    assignee_id: Option<Uuid>,
    agent_name: Option<String>,
}

async fn target(
    conn: &mut SqliteConnection,
    request: &ReviewTaskRequest,
) -> CommandResult<Option<Target>> {
    sqlx::query_as(
        "select link.thread_root_id, link.resource_url, a.id as assignee_id, a.display_name as agent_name
         from github_resource_threads link
         join tasks t on t.id=link.task_id and t.channel_id=link.channel_id
             and t.message_id=link.thread_root_id
         left join agents a on a.id=t.assignee_agent_id
         where link.resource_kind='pull_request' and link.channel_id=? and t.id=?",
    )
    .bind(request.channel_id)
    .bind(request.task_id)
    .fetch_optional(conn)
    .await
    .map_err(to_string)
}

async fn entry_id(conn: &mut SqliteConnection, task: Uuid) -> CommandResult<Option<Uuid>> {
    sqlx::query_scalar("select entry_id from gv_task_attachments where task_id=?")
        .bind(task)
        .fetch_optional(conn)
        .await
        .map_err(to_string)
}

pub(super) async fn attached(conn: &mut SqliteConnection, task: Uuid) -> CommandResult<bool> {
    Ok(entry_id(conn, task).await?.is_some())
}

pub(crate) async fn has_preparation(
    conn: &mut SqliteConnection,
    task: Uuid,
) -> CommandResult<bool> {
    sqlx::query_scalar(
        "select exists(select 1 from gv_task_attachments a
         join gv_sessions s on s.task_id=a.task_id
         where a.task_id=? and json_extract(s.data,'$.status')='preparing')",
    )
    .bind(task)
    .fetch_one(conn)
    .await
    .map_err(to_string)
}

async fn existing(conn: &mut SqliteConnection, task: Uuid) -> CommandResult<Option<Value>> {
    let Some(entry) = entry_id(conn, task).await? else {
        return Ok(None);
    };
    let active: Option<Uuid> = sqlx::query_scalar("select active_id from gv_entries where id=?")
        .bind(entry)
        .fetch_optional(&mut *conn)
        .await
        .map_err(to_string)?;
    let session = read(conn, active.unwrap_or(entry)).await?;
    Ok(Some(session_view(session, entry)?))
}

pub(crate) async fn load_task_review(
    pool: &SqlitePool,
    request: ReviewTaskRequest,
) -> CommandResult<Option<Value>> {
    let mut conn = pool.acquire().await.map_err(to_string)?;
    let Some(target) = target(&mut conn, &request).await? else {
        return Ok(None);
    };
    let review = existing(&mut conn, request.task_id).await?;
    Ok(Some(json!({
        "pullUrl":target.resource_url,"agentId":target.assignee_id,
        "agentName":target.agent_name,"review":review
    })))
}

pub(crate) async fn attach_review(
    pool: &SqlitePool,
    request: AttachReviewRequest,
) -> CommandResult<Value> {
    let original = {
        let mut conn = pool.acquire().await.map_err(to_string)?;
        let original = target(&mut conn, &request.target)
            .await?
            .ok_or("not_found: This task is not linked to a GitHub pull request")?;
        if let Some(review) = existing(&mut conn, request.target.task_id).await? {
            return Ok(review);
        }
        original
    };
    if original.assignee_id != Some(request.agent_id) {
        return Err("conflict: The review assignee changed. Reopen the dialog.".into());
    }
    sessions::binary()?;
    let source = preview(SourceRequest {
        kind: "pr".into(),
        repository: original.resource_url.clone(),
        base_ref: String::new(),
        head_ref: String::new(),
    })
    .await?;
    if source != request.confirmed {
        return Err("conflict: The pull request changed. Preview the comparison again.".into());
    }
    store_attachment(pool, request.target, original, source).await
}

async fn store_attachment(
    pool: &SqlitePool,
    request: ReviewTaskRequest,
    expected: Target,
    source: Source,
) -> CommandResult<Value> {
    let id = Uuid::new_v4();
    let dir = sessions::workspace(pool, id).await?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(to_string)?;
    let current = target(&mut tx, &request)
        .await?
        .ok_or("not_found: This task is not linked to a GitHub pull request")?;
    if let Some(review) = existing(&mut tx, request.task_id).await? {
        return Ok(review);
    }
    if current.thread_root_id != expected.thread_root_id
        || current.resource_url != expected.resource_url
        || current.assignee_id != expected.assignee_id
    {
        return Err("conflict: The task or its assignee changed. Reopen the dialog.".into());
    }
    if source.kind != "pr" || source.label != expected.resource_url {
        return Err("The confirmed comparison must belong to this task's pull request".into());
    }
    let agent_id = expected
        .assignee_id
        .ok_or("Assign an agent to the GitHub task first")?;
    if task_work_pending(&mut tx, request.task_id).await? {
        return Err("conflict: The original review task is still running or queued. Try again after it finishes.".into());
    }
    sessions::create_workspace(&dir).await?;
    let session = Session {
        id,
        logical_id: id,
        previous_id: None,
        channel_id: request.channel_id,
        agent_id,
        thread_root_id: expected.thread_root_id,
        task_id: request.task_id,
        source,
        workspace: dir.to_string_lossy().into_owned(),
        status: "preparing".into(),
        report_alias: None,
        report_id: None,
        server_url: None,
        instance_id: None,
        error: None,
        paused: false,
        active_inbox: None,
        revision: 0,
    };
    sessions::insert_session(&mut tx, &session).await?;
    sqlx::query("insert into gv_task_attachments(task_id,entry_id) values (?,?)")
        .bind(session.task_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(to_string)?;
    enqueue_ui_event_in_tx(
        &mut tx,
        &UiEvent::Refresh {
            reason: "review_session_attached",
        },
    )
    .await?;
    tx.commit().await.map_err(to_string)?;
    session_view(session, id)
}

pub(super) async fn task_work_pending(
    conn: &mut SqliteConnection,
    task: Uuid,
) -> CommandResult<bool> {
    sqlx::query_scalar(
        "select exists(select 1 from agent_work_items where task_id=?
             and status in ('queued','starting','running','cancelling'))
         or exists(select 1 from agent_inbox_items where task_id=? and state='unread'
             and work_item_id is null)",
    )
    .bind(task)
    .bind(task)
    .fetch_one(conn)
    .await
    .map_err(to_string)
}

#[cfg(test)]
#[path = "../tests/review_attachments.rs"]
mod tests;
