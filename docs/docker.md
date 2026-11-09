# Docker deployment (Windows / Linux containers)

This setup runs Lantor's Web UI, its supervisor and Codex CLI in one Linux
container as the same non-root user (`node`, UID/GID 1000). Open Lantor from
the host's browser; no desktop window, display server or systemd is required.

The configuration has been statically checked. The image has **not** been
built or run as part of adding this deployment option; the first build and
runtime check happen on your target machine.

## Windows quickstart

1. Install Docker Desktop, enable its **WSL 2 engine**, and select **Linux
   containers**. See [Docker's WSL 2 setup](https://docs.docker.com/desktop/features/wsl/).
2. Copy or check out the Lantor revision you want to run. The image builds
   from this local checkout, not from a prepublished Lantor image. Changes
   that exist only in another machine's local Git history must be transferred
   separately; cloning the upstream repository does not include them.
   To transfer committed local `main` without pushing, run
   `git bundle create lantor-main.bundle main` on the source machine, copy that
   file to Windows, then run `git clone -b main .\lantor-main.bundle lantor`.
3. In PowerShell, change to the checkout directory containing `compose.yaml`:

   ```powershell
   docker compose config --quiet
   docker compose build
   docker compose up -d --no-build
   docker compose ps
   docker compose logs --tail 100 lantor
   ```

   The first build downloads Node, Rust, Linux packages and the project
   dependencies, then compiles Lantor. Allow time and sufficient Docker memory
   and disk space for the Rust build.
4. Log in to Codex **inside the running container**, as its default user:

   ```powershell
   docker compose exec lantor codex login --device-auth
   docker compose exec lantor codex login status
   ```

   Open the printed URL in your Windows browser and enter the one-time code.
   Device login may need enabling in your ChatGPT security settings or workspace
   permissions. See the [official OpenAI authentication documentation](https://learn.chatgpt.com/docs/auth#login-on-headless-devices).

   Login credentials are written to the persistent home volume, not the image.
   Logging in to a Windows-host installation of Codex does not automatically
   log in the container. An existing Codex configuration can be copied into
   `/home/node/.codex`; adapt host-specific paths and keep credentials out of Git.
5. Open **http://localhost:8787**, create an agent with runtime **Codex**, and
   send it a short message. The default agent workspace is persistent. For
   project work, clone repositories under `/workspace`:

   ```powershell
   docker compose exec lantor zsh
   # Inside the container: git clone <your-repository-url> /workspace/my-project
   ```

   Tell the agent the container path (`/workspace/my-project`), not a Windows
   path such as `C:\projects\my-project`. Configure Git authentication separately
   for private repositories. You can also use the project directory as the
   agent's working directory, provided it already exists.

The health check confirms that Lantor's HTTP endpoint responds; it does not
verify Codex login or a successful agent turn. In this deployment, use Compose
for startup/restart rather than the macOS LaunchAgent controls in the Runtime UI.

## Persistent files

Compose creates two named volumes. With the default project name `lantor`, they
are named `lantor_lantor-home` and `lantor_lantor-projects`.

| Volume | Container path | Contents |
| --- | --- | --- |
| `lantor-home` | `/home/node` | Codex login/config/skills, Lantor database, attachments, agent workspaces, and user Git/SSH configuration |
| `lantor-projects` | `/workspace` | Cloned repositories and other project files |

Lantor currently uses `~/Library/Application Support/Lantor` on Linux as well
as macOS. The image keeps the database, attachments and default `agents/`
workspaces together under this path, inside the home volume.

Empty named volumes inherit the image's directory contents and ownership. The
initial Codex config selects file-based credential storage. Rebuilding the image
preserves an existing volume's config; it does not replace your settings. Mounts
supplied by you must be writable by UID/GID 1000. Avoid running login with `-u root`.

`docker compose down` preserves these volumes. **`docker compose down --volumes`
deletes them**, including login credentials and chat history. Before migrating
or backing up the data, stop Lantor and back up both volumes; protect the home
backup as it includes credentials. A fresh installation does not automatically
sync with another Lantor instance. Existing agent working-directory paths must
be adjusted when importing data from another machine.

To work on an existing Windows directory, create `compose.override.yaml` in the
checkout, replacing the example source with a real directory:

```yaml
services:
  lantor:
    volumes:
      - type: bind
        source: C:/projects/my-project
        target: /workspace/my-project
        bind:
          create_host_path: false
```

This is a writable mount: agent edits change the Windows files. Named volumes
remain the default for the database and agent state. The override file is
ignored by Git. Clone repositories from the container as `node` when using
the named volume, so the resulting files have the correct ownership.

## Ports and remote access

Inside the container, Lantor listens on `0.0.0.0:8787`. Compose publishes it only
on the Windows host's `127.0.0.1:8787`. Lantor does not have its own browser login;
for phone or remote access, proxy the host port with Tailscale Serve or a
Cloudflare Tunnel protected by Access, as described in [Web access](web-access.md).

Set `LANTOR_WEB_PUBLIC_URL` to that HTTPS address so generated links work on
other devices. To change the host port, set **both** the port and public URL in
a local `.env` beside `compose.yaml`:

```dotenv
LANTOR_PORT=8877
LANTOR_WEB_PUBLIC_URL=http://localhost:8877
```

These settings take effect when you run `docker compose up -d --no-build`.
Keep the default loopback host binding when using a local reverse proxy.

## Versions and updates

- Node 22 and Debian Bookworm are used in the frontend and runtime stages.
- Rust 1.92.0 matches `rust-toolchain.toml`; update the builder tag if the
  repository changes its toolchain.
- Codex is pinned to **0.163.0** by default, matching the CLI present in the
  development environment when this configuration was added. To select another
  version, set `CODEX_VERSION` in `.env` and rebuild. Compatibility of a different
  CLI version with Lantor's app-server protocol needs checking.
- The runtime includes Node/npm, Python 3, Git, SSH, ripgrep and zsh. It does not
  include the Rust compiler or every project toolchain. Add required tools in a
  derived image; packages installed interactively into the container's system
  directories will be lost when the container is replaced.

After updating your local source checkout:

```powershell
docker compose build
docker compose up -d --no-build
docker compose ps
```

Replacing or restarting the container interrupts running agent turns, so wait
for active work to finish first. The Web bundle is built into `/opt/lantor/dist`
and selected explicitly via `LANTOR_WEB_DIST`; it does not depend on paths from
the build machine. The runtime retains GTK/WebKit libraries because the current
binary still links Tauri even in `--web-only` mode.

## Troubleshooting

- **Build cannot download packages:** check Docker Desktop's proxy/network
  settings. Runtime proxy environment variables alone do not configure image
  builds. A proxy on Windows is not the container's `127.0.0.1`; use the Docker
  Desktop host address `host.docker.internal` when configuring a host proxy.
- **Codex login succeeds but the agent fails:** use `docker compose exec lantor
  zsh -lc 'command -v codex; codex --version; codex login status'` and check the
  agent's run log. Both login and Lantor must use the same home/config directory.
- **Permission denied:** check the ownership of any replacement mounts. The
  default named volumes are initialized for UID/GID 1000; host bind mounts may
  have different permissions.
- **Port occupied:** change `LANTOR_PORT` and `LANTOR_WEB_PUBLIC_URL` as above.
- **Container unhealthy:** inspect `docker compose logs --tail 100 lantor`.
  Docker health status alone does not restart a running container; the restart
  policy applies when its main process exits.
- **Codex sandbox errors:** inspect the exact run error and the host's container
  restrictions. This setup does not enable privileged mode or mount the host's
  Docker socket. Do not add those broad permissions just to bypass an error.

## Static validation without starting Docker containers

From the checkout root:

```powershell
docker compose config --quiet
git diff --check
```

These check configuration and patch formatting. They do not build the image,
verify Linux package downloads, or prove container startup and agent execution.
