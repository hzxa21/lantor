# Configuration

Lantor reads configuration from environment variables. All of them are
optional — the defaults work for local development. The most common ones
also appear in [`.env.example`](../.env.example).

## Core

| Variable | Default | Purpose |
| --- | --- | --- |
| `LANTOR_DATABASE_URL` | `sqlite://~/Library/Application Support/Lantor/lantor.sqlite` | SQLite database URL used by both the desktop process and the web server. `DATABASE_URL` is honored as a fallback only when it is also a `sqlite:` URL. |
| `LANTOR_WEB_BIND` | `127.0.0.1:8787` | Address the embedded web/SSE server binds to. Set to `off` / `none` to disable the browser UI; use a non-loopback address only on a trusted network. |

## Web UI

| Variable | Default | Purpose |
| --- | --- | --- |
| `LANTOR_WEB_PUBLIC_URL` | `$XDG_CONFIG_HOME/lantor/web-public-url`, then derived from `LANTOR_WEB_BIND` | Public base URL Lantor uses when generating links that point at itself. Set this to the HTTPS URL when using Tailscale Serve or an authenticated Cloudflare Tunnel. |
| `LANTOR_WEB_DIST` | auto-detected `dist/` next to the repo or current working directory | Override the static web bundle directory served by the desktop process. Useful when running a packaged build from a custom location. |
| `LANTOR_FILE_ROOTS` | agent working directories and backend launch directory only | Additional directories allowed for file previews and downloads; OS path-list separator. See Local file links below. |

## Attachments

| Variable | Default | Purpose |
| --- | --- | --- |
| `LANTOR_ATTACHMENT_DIR` | `~/Library/Application Support/Lantor/attachments` | Disk location where Lantor copies inbound message attachments. Point this at an alternative volume if you want attachments stored outside `~/Library`. |

## Notes

- Lantor does not perform its own browser auth. Keep the backend on loopback
  and use Tailscale Serve or a Cloudflare Tunnel protected by Cloudflare
  Access for remote use. See
  [Tailscale web access](web-access.md) for the recommended setup.
- Schema migrations run automatically the first time the desktop process
  connects to a fresh database — there is no separate migration step.
- Agent-local environment such as `LANTOR_AGENT_ID`, `LANTOR_RUN_ID`,
  `LANTOR_CONTEXT_TOOL`, and `LANTOR_WORK_ITEM_*` is injected into agent
  subprocesses by the supervisor and is not meant to be set by users.

## Local file links in the Web UI

Absolute file links and `file://` links in messages open a Lantor preview page.
Markdown is rendered; source files show line numbers and support `:42`,
`:42:5`, and `#L42` references. Downloads return the complete file as an
attachment; previews are limited to 256 KiB. Non-text files are download-only.

The backend permits files within configured agent working directories and its
own launch working directory. To include additional project directories, set
`LANTOR_FILE_ROOTS` in the backend service environment, using the OS path-list
separator (colon on Linux/macOS), for example
`LANTOR_FILE_ROOTS=/srv/projects/app:/srv/reports`. Restart the backend after
changing the environment. Missing roots are ignored; `/` is never an allowed
root. Canonical paths are checked, including symlink targets. Files outside
these roots show an error and can instead be shared as attachments.

The preview and download endpoints use the same network access boundary as the
rest of the Web API; keep the service behind the access controls described in
`web-access.md`. Desktop file links continue to use the system opener.
