//! Stable review entries point to immutable versions. All mutations remain version scoped.
use super::*;

pub(super) async fn entry(pool: &SqlitePool, version: Uuid) -> CommandResult<Uuid> {
    Ok(
        sqlx::query_scalar("select entry_id from gv_updates where version_id=?")
            .bind(version)
            .fetch_optional(pool)
            .await
            .map_err(to_string)?
            .unwrap_or(version),
    )
}
pub(crate) async fn current(pool: &SqlitePool, id: Uuid) -> CommandResult<Uuid> {
    load(pool, id).await?;
    Ok(
        sqlx::query_scalar("select active_id from gv_entries where id=?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(to_string)?
            .unwrap_or(id),
    )
}
pub(super) async fn parent(pool: &SqlitePool, id: Uuid) -> CommandResult<Option<Uuid>> {
    sqlx::query_scalar("select parent_id from gv_updates where version_id=?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(to_string)
}
pub(crate) async fn belongs(pool: &SqlitePool, root: Uuid, version: Uuid) -> CommandResult<bool> {
    Ok(root == version || entry(pool, version).await? == root)
}
pub(super) async fn info(pool: &SqlitePool, s: &Session) -> CommandResult<Value> {
    let root = entry(pool, s.id).await?;
    let active = current(pool, root).await?;
    let pending: Option<Uuid> = sqlx::query_scalar("select pending_id from gv_entries where id=?")
        .bind(root)
        .fetch_optional(pool)
        .await
        .map_err(to_string)?
        .flatten();
    let mut ids: Vec<Uuid> =
        sqlx::query_scalar("select version_id from gv_updates where entry_id=? order by rowid")
            .bind(root)
            .fetch_all(pool)
            .await
            .map_err(to_string)?;
    ids.insert(0, root);
    let mut versions = vec![];
    for id in ids {
        let v = load(pool, id).await?;
        if v.status == "ready" {
            versions.push(json!({"id":id,"head":v.source.head,"url":format!("/reviews/{root}/versions/{id}/")}));
        }
    }
    let pending = match pending {
        Some(id) => {
            let v = load(pool, id).await?;
            json!({"id":id,"status":v.status,"error":v.error})
        }
        None => Value::Null,
    };
    Ok(
        json!({"entryId":root,"activeId":active,"versionId":s.id,"source":s.source,"currentUrl":format!("/reviews/{root}/"),"pending":pending,"versions":versions}),
    )
}
pub(super) async fn create(pool: &SqlitePool, r: CreateRequest) -> CommandResult<Session> {
    if let Ok(s) = load(pool, r.request_id).await {
        return sessions::same_request(s, &r);
    }
    let parent_id = r.previous_id.ok_or("Expected parent version required")?;
    let parent = load(pool, parent_id).await?;
    let root = entry(pool, parent_id).await?;
    if parent.status != "ready"
        || parent.channel_id != r.channel_id
        || parent.agent_id != r.agent_id
    {
        return Err("conflict: Update must retain ready review ownership".into());
    }
    let source = preview(r.input.clone()).await?;
    if source != r.confirmed {
        return Err("conflict: Source changed; preview again".into());
    }
    if source.kind != parent.source.kind || source.repository != parent.source.repository {
        return Err("Update must retain source repository and kind".into());
    }
    if source.base == parent.source.base && source.head == parent.source.head {
        return Err("No new commits to review".into());
    }
    sessions::retain_source(&source, r.request_id).await?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(to_string)?;
    if let Ok(s) = read(&mut tx, r.request_id).await {
        return sessions::same_request(s, &r);
    }
    sqlx::query("insert into gv_entries(id,active_id) values (?,?) on conflict do nothing")
        .bind(root)
        .bind(root)
        .execute(&mut *tx)
        .await
        .map_err(to_string)?;
    let s = Session {
        id: r.request_id,
        logical_id: parent.logical_id,
        previous_id: Some(parent_id),
        channel_id: parent.channel_id,
        agent_id: parent.agent_id,
        thread_root_id: parent.thread_root_id,
        task_id: parent.task_id,
        source,
        workspace: parent.workspace,
        status: "preparing".into(),
        report_alias: None,
        report_id: None,
        server_url: None,
        instance_id: None,
        error: None,
        paused: parent.paused,
        active_inbox: None,
        revision: 0,
    };
    sqlx::query("insert into gv_sessions(id,channel_id,agent_id,task_id,data,secret,created_at) values(?,?,?,?,?,?,?)").bind(s.id).bind(s.channel_id).bind(s.agent_id).bind(s.task_id).bind(serde_json::to_string(&s).map_err(to_string)?).bind(format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple())).bind(now()).execute(&mut *tx).await.map_err(to_string)?;
    let n = sqlx::query(
        "update gv_entries set pending_id=? where id=? and active_id=? and pending_id is null",
    )
    .bind(r.request_id)
    .bind(root)
    .bind(parent_id)
    .execute(&mut *tx)
    .await
    .map_err(to_string)?
    .rows_affected();
    if n != 1 {
        return Err(
            "conflict: Review changed or an update is already pending; retry the existing attempt"
                .into(),
        );
    }
    sqlx::query("insert into gv_updates(version_id,entry_id,parent_id) values(?,?,?)")
        .bind(s.id)
        .bind(root)
        .bind(parent_id)
        .execute(&mut *tx)
        .await
        .map_err(to_string)?;
    tx.commit().await.map_err(to_string)?;
    Ok(s)
}
pub(super) async fn activate(conn: &mut SqliteConnection, id: Uuid) -> CommandResult<()> {
    let row = sqlx::query("select entry_id,parent_id from gv_updates where version_id=?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(to_string)?;
    if let Some(row) = row {
        let root: Uuid = row.get("entry_id");
        let parent: Uuid = row.get("parent_id");
        let n=sqlx::query("update gv_entries set active_id=?,pending_id=null where id=? and active_id=? and pending_id=?").bind(id).bind(root).bind(parent).bind(id).execute(&mut *conn).await.map_err(to_string)?.rows_affected();
        if n != 1 {
            return Err("conflict: Active parent or update token changed".into());
        }
    }
    Ok(())
}
