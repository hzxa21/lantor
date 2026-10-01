use super::*;
use std::fs;
use uuid::Uuid;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("lantor-local-files-{}", Uuid::new_v4()));
        fs::create_dir_all(path.join("allowed")).unwrap();
        Self(path)
    }
    fn root(&self) -> PathBuf {
        self.0.join("allowed")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn preview_is_bounded_and_binary_files_are_download_only() {
    let fixture = Fixture::new();
    let path = fixture.root().join("报告.md");
    fs::write(&path, "# Hello\n").unwrap();
    let (canonical, file) = open_allowed_file(path.to_str().unwrap(), &[fixture.root()])
        .await
        .unwrap();
    let result = preview(canonical, file).await.unwrap();
    assert_eq!(result.content.as_deref(), Some("# Hello\n"));
    assert!(!result.truncated);
    // UTF-8 character crossing the preview boundary is trimmed safely.
    let mut contents = vec![b'a'; PREVIEW_LIMIT as usize - 1];
    contents.extend("中".as_bytes());
    fs::write(&path, contents).unwrap();
    let (canonical, file) = open_allowed_file(path.to_str().unwrap(), &[fixture.root()])
        .await
        .unwrap();
    let result = preview(canonical, file).await.unwrap();
    assert!(result.truncated);
    assert_eq!(result.content.unwrap().len(), PREVIEW_LIMIT as usize - 1);
    fs::write(&path, [0, 255, 1]).unwrap();
    let (canonical, file) = open_allowed_file(path.to_str().unwrap(), &[fixture.root()])
        .await
        .unwrap();
    assert!(preview(canonical, file).await.unwrap().content.is_none());
}

#[tokio::test]
async fn local_file_access_rejects_outside_paths_and_symlink_escape() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("outside.txt"), "private").unwrap();
    for path in [
        fixture.0.join("outside.txt"),
        fixture.root().join("../outside.txt"),
        fixture.root(),
        fixture.root().join("missing"),
    ] {
        assert!(
            open_allowed_file(path.to_str().unwrap(), &[fixture.root()])
                .await
                .is_err(),
            "{path:?}"
        );
    }
    assert!(open_allowed_file("relative.txt", &[fixture.root()])
        .await
        .is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(fixture.0.join("outside.txt"), fixture.root().join("escape"))
            .unwrap();
        assert!(open_allowed_file(
            fixture.root().join("escape").to_str().unwrap(),
            &[fixture.root()]
        )
        .await
        .is_err());
    }
}
