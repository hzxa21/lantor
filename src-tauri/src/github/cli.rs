use std::{future::Future, time::Duration};

use tokio::process::Command;

use crate::app::CommandResult;

const GITHUB_CLI_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(900)];

// Only use this runner for read-only operations, including GraphQL queries.
// Retrying a mutation after a dropped response could duplicate its effects.
pub(crate) async fn run_github_read_cli(args: Vec<String>) -> CommandResult<Vec<u8>> {
    read_with_retries(|| run_once(&args), GITHUB_CLI_TIMEOUT, &RETRY_DELAYS).await
}

async fn read_with_retries<F, Fut>(
    mut run: F,
    timeout: Duration,
    delays: &[Duration],
) -> CommandResult<Vec<u8>>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = CommandResult<Vec<u8>>>,
{
    // One budget covers all attempts and backoff. Dropping run_once also kills gh.
    tokio::time::timeout(timeout, async {
        let mut attempt = 0;
        loop {
            match run().await {
                Err(error) if is_transient_network_error(&error) => {
                    let Some(delay) = delays.get(attempt) else {
                        return Err(format!("{error} (after {} attempts)", attempt + 1));
                    };
                    tokio::time::sleep(*delay).await;
                    attempt += 1;
                }
                result => return result,
            }
        }
    })
    .await
    .map_err(|_| "GitHub CLI request timed out".to_owned())?
}

fn is_transient_network_error(error: &str) -> bool {
    let Some(detail) = error.strip_prefix("GitHub CLI request failed: ") else {
        return false;
    };
    // Match transport failures only: do not retry authentication, permissions,
    // validation, rate limits, certificate failures, or unavailable executables.
    [
        "TLS handshake timeout",
        "i/o timeout",
        "connection reset by peer",
        "unexpected EOF",
        ": EOF",
        "Temporary failure in name resolution",
    ]
    .iter()
    .any(|suffix| detail.ends_with(suffix))
}

fn github_command(args: &[String]) -> Command {
    #[cfg(target_os = "macos")]
    {
        // Finder-launched apps do not reliably inherit Homebrew's PATH. A
        // login shell resolves `gh`, while positional arguments avoid shell
        // interpolation of repository names and search values.
        let mut command = Command::new("/bin/zsh");
        command
            .args(["-lc", "exec gh \"$@\"", "lantor-github"])
            .args(args);
        command
    }

    #[cfg(not(target_os = "macos"))]
    {
        let mut command = Command::new("gh");
        command.args(args);
        command
    }
}

fn compact_cli_error(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(600)
        .collect()
}

async fn run_once(args: &[String]) -> CommandResult<Vec<u8>> {
    let mut command = github_command(args);
    command
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_PAGER", "cat")
        .env("NO_COLOR", "1")
        .kill_on_drop(true);
    let output = command.output().await.map_err(|err| {
        format!("GitHub CLI (`gh`) is unavailable: {err}. Install it and run `gh auth login`.")
    })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let detail = compact_cli_error(&output.stderr);
    if output.status.code() == Some(127) {
        return Err(
            "GitHub CLI (`gh`) is unavailable. Install it and run `gh auth login`.".to_owned(),
        );
    }
    if detail.is_empty() {
        Err(format!("GitHub CLI request failed: {}", output.status))
    } else {
        Err(format!("GitHub CLI request failed: {detail}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::ready};

    fn transport_error(detail: &str) -> String {
        format!("GitHub CLI request failed: Post \"https://api.github.com/graphql\": {detail}")
    }

    #[tokio::test]
    async fn recovers_from_handshake_timeout_then_eof() {
        let attempts = Cell::new(0);
        let result = read_with_retries(
            || {
                let attempt = attempts.replace(attempts.get() + 1);
                ready(match attempt {
                    0 => Err(transport_error("net/http: TLS handshake timeout")),
                    1 => Err(transport_error("EOF")),
                    _ => Ok(b"fresh data".to_vec()),
                })
            },
            Duration::from_secs(1),
            &[Duration::ZERO; 2],
        )
        .await;
        assert_eq!(result.unwrap(), b"fresh data");
        assert_eq!(attempts.get(), 3);
    }

    #[tokio::test]
    async fn persistent_transport_failure_stops_after_three_attempts() {
        let attempts = Cell::new(0);
        let result = read_with_retries(
            || {
                attempts.set(attempts.get() + 1);
                ready(Err(transport_error("EOF")))
            },
            Duration::from_secs(1),
            &[Duration::ZERO; 2],
        )
        .await;
        assert!(result.unwrap_err().ends_with("(after 3 attempts)"));
        assert_eq!(attempts.get(), 3);
    }

    #[tokio::test]
    async fn permanent_failures_are_not_retried() {
        for error in [
            "GitHub CLI request failed: HTTP 401: Bad credentials",
            "GitHub CLI request failed: HTTP 403: API rate limit exceeded",
            "GitHub CLI request failed: GraphQL: Could not resolve to a Repository",
            "GitHub CLI request failed: tls: failed to verify certificate: x509: unknown authority",
            "GitHub CLI (`gh`) is unavailable: file not found",
        ] {
            let attempts = Cell::new(0);
            let result = read_with_retries(
                || {
                    attempts.set(attempts.get() + 1);
                    ready(Err(error.to_owned()))
                },
                Duration::from_secs(1),
                &[Duration::ZERO; 2],
            )
            .await;
            assert_eq!(result.unwrap_err(), error);
            assert_eq!(attempts.get(), 1);
        }
    }

    #[tokio::test]
    async fn success_is_not_repeated() {
        let attempts = Cell::new(0);
        let result = read_with_retries(
            || {
                attempts.set(attempts.get() + 1);
                ready(Ok(b"data".to_vec()))
            },
            Duration::from_secs(1),
            &[Duration::ZERO; 2],
        )
        .await;
        assert_eq!(result.unwrap(), b"data");
        assert_eq!(attempts.get(), 1);
    }

    #[tokio::test]
    async fn total_budget_includes_backoff() {
        let attempts = Cell::new(0);
        let result = read_with_retries(
            || {
                attempts.set(attempts.get() + 1);
                ready(Err(transport_error("EOF")))
            },
            Duration::from_millis(10),
            &[Duration::from_secs(10); 2],
        )
        .await;
        assert_eq!(result.unwrap_err(), "GitHub CLI request timed out");
        assert_eq!(attempts.get(), 1);
    }

    #[tokio::test]
    async fn total_budget_cancels_hung_attempt() {
        let result = read_with_retries(
            std::future::pending::<CommandResult<Vec<u8>>>,
            Duration::from_millis(10),
            &[Duration::ZERO; 2],
        )
        .await;
        assert_eq!(result.unwrap_err(), "GitHub CLI request timed out");
    }

    #[test]
    fn classifies_transport_errors() {
        for detail in [
            "net/http: TLS handshake timeout",
            "read tcp 127.0.0.1:1->127.0.0.1:2: i/o timeout",
            "read tcp 127.0.0.1:1->127.0.0.1:2: connection reset by peer",
            "unexpected EOF",
            "EOF",
            "dial tcp: lookup api.github.com: Temporary failure in name resolution",
        ] {
            assert!(is_transient_network_error(&transport_error(detail)));
        }
    }
}
