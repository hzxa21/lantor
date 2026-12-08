use super::*;
use std::net::SocketAddr;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewLinks {
    pub local: String,
    pub public: Option<String>,
}
fn public_base(value: &str) -> Option<String> {
    let url = reqwest::Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}
pub(crate) fn configured_public_base() -> Option<String> {
    // An explicit environment override takes precedence, including an empty/invalid value.
    let value = std::env::var("LANTOR_WEB_PUBLIC_URL").ok().or_else(|| {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(crate::db::expand_home_path("~/.config")));
        std::fs::read_to_string(base.join("lantor/web-public-url")).ok()
    })?;
    public_base(&value)
}
fn build(id: Uuid, bind: &str, public: Option<&str>) -> ReviewLinks {
    let port = bind.parse::<SocketAddr>().map(|a| a.port()).unwrap_or(8787);
    let path = format!("/reviews/{id}/");
    ReviewLinks {
        local: format!("http://localhost:{port}{path}"),
        public: public
            .and_then(public_base)
            .map(|base| format!("{base}{path}")),
    }
}
pub(crate) fn for_entry(id: Uuid) -> ReviewLinks {
    build(
        id,
        &std::env::var("LANTOR_WEB_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into()),
        configured_public_base().as_deref(),
    )
}
pub(super) async fn for_session(pool: &SqlitePool, s: &Session) -> CommandResult<ReviewLinks> {
    Ok(for_entry(updates::entry(pool, s.id).await?))
}
impl ReviewLinks {
    pub(super) fn markdown(&self) -> String {
        let public = self
            .public
            .as_ref()
            .map(|u| format!("[Public review]({u})"))
            .unwrap_or_else(|| "Public review URL is not configured.".into());
        format!(
            "[Local review]({}) · {public}\nLocalhost refers to the Lantor host.",
            self.local
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_links_share_identity_and_keep_origins_distinct() {
        let id = Uuid::new_v4();
        let links = build(id, "0.0.0.0:9887", Some("https://reviews.example.test/"));
        assert_eq!(links.local, format!("http://localhost:9887/reviews/{id}/"));
        assert_eq!(
            links.public.unwrap(),
            format!("https://reviews.example.test/reviews/{id}/")
        );
        assert_eq!(build(id, "[::]:8787", None).public, None);
        for value in [
            "javascript:alert(1)",
            "https://user:secret@example.test/",
            "https://example.test/?token=x",
            "https://example.test/path",
            "not a URL",
        ] {
            assert!(build(id, "127.0.0.1:8787", Some(value)).public.is_none());
        }
    }
}
