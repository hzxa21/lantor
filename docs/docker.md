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
  Docker socket by default. For intentional host Docker control, use the opt-in
  configuration below; do not add broad permissions just to bypass an error.

## Let agents start other containers on Docker Desktop

The optional `docker-host` build target adds Docker CLI 29.9.3, Compose and
Buildx from the official `docker:29.9.3-cli` image. Together with
`compose.docker-host.yaml`, it lets Lantor agents control the **same Linux
engine** used by Docker Desktop on Windows. Containers they create appear
alongside Lantor in Docker Desktop. This does not start a second Docker daemon
or switch Docker Desktop to Windows containers.

Socket access grants control over that Docker engine, including its other
containers, volumes and host directories available to Docker Desktop. Enable
it for agents you trust with that access. Lantor still runs as `node`; a
supplementary group grants socket access without changing the socket's mode.
No `privileged: true` or unauthenticated TCP daemon port is required.

On the Windows host, from this checkout, run each step in PowerShell and stop
if it fails. The earlier APT download error must be resolved before this image
can finish building as well.

1. Build the optional image (the existing frontend/backend layers can be cached):

   ```powershell
   docker build --target docker-host -t lantor-local:docker-host .
   ```

   If you previously chose a custom Codex version in `.env`, pass it explicitly
   with `--build-arg CODEX_VERSION=<version>` here; `docker build` does not read
   Compose's `.env` file.

2. Inspect the socket's numeric group ID using a temporary container:

   ```powershell
   $socketGid = docker run --rm --mount type=bind,source=/var/run/docker.sock,target=/var/run/docker.sock --entrypoint stat lantor-local:docker-host -c '%g' /var/run/docker.sock
   if ($LASTEXITCODE -ne 0 -or "$socketGid" -notmatch '^\d+$') { throw 'Could not determine Docker socket group ID' }
   $env:LANTOR_DOCKER_GID = "$socketGid".Trim()
   Write-Output "LANTOR_DOCKER_GID=$env:LANTOR_DOCKER_GID"
   ```

   Keep using this PowerShell session. For future sessions, add
   `LANTOR_DOCKER_GID=<the printed group ID>` to your local `.env`, replacing any
   previous value. Recheck after changing Docker Desktop engines or reinstalling.
   If the mount fails, check that Docker Desktop is running Linux containers.
   Organization-managed Enhanced Container Isolation may restrict socket mounts.

3. Recreate Lantor with the extra configuration. This interrupts its active
   agents but preserves the existing home and project volumes:

   ```powershell
   docker compose -f compose.yaml -f compose.docker-host.yaml config --quiet
   docker compose -f compose.yaml -f compose.docker-host.yaml up -d --no-build
   docker compose -f compose.yaml -f compose.docker-host.yaml exec lantor docker version
   docker compose -f compose.yaml -f compose.docker-host.yaml exec lantor docker compose version
   ```

   `docker version` should show both Client and Server. For an end-to-end test
   that creates and removes a sibling container:

   ```powershell
   docker compose -f compose.yaml -f compose.docker-host.yaml exec lantor docker run --rm hello-world
   ```

Use both `-f` options for subsequent updates and startup in this mode. After the
GID is configured, `docker compose -f compose.yaml -f compose.docker-host.yaml
build lantor` rebuilds the optional target. Returning to the default
`compose.yaml` with `docker compose build lantor` and then
`docker compose up -d --no-build` recreates Lantor without socket access;
sibling containers keep their own lifecycle and are not automatically stopped
by Lantor shutdown.

### Project files and networking in sibling containers

A bind mount's source is resolved on the **daemon host**, not inside Lantor.
For example, `-v /workspace/my-project:/app` does not copy or mount the directory
visible inside Lantor. Share the existing project volume instead. With the
default Compose project name `lantor`, an agent inside Lantor can run:

```sh
docker run --rm --user 1000:1000 \
  --mount type=volume,source=lantor_lantor-projects,target=/workspace \
  -w /workspace/my-project node:22-bookworm-slim npm test
```

The project directory must already exist in that volume. Adjust the volume
name if you changed the Compose project name. When another Compose file uses
this volume, declare it `external: true` with `name: lantor_lantor-projects`.
This also avoids a separate Compose project creating a different empty volume.
`docker build /workspace/my-project` works normally because the CLI sends the
build context to the daemon.

For service-to-service connections, join the sibling to `lantor_default` (or
your actual Compose network) and use its container name and internal port from
Lantor. A sibling's published port is published on the Windows host; `localhost`
inside Lantor still refers to the Lantor container itself.

References: [socket group privileges](https://docs.docker.com/engine/install/linux-postinstall/),
[bind mount source paths](https://docs.docker.com/engine/storage/bind-mounts/),
[Docker Desktop container isolation](https://docs.docker.com/security/for-admins/hardened-desktop/enhanced-container-isolation/limitations/).

## Static validation without starting Docker containers

From the checkout root:

```powershell
docker compose config --quiet
git diff --check
```

These check configuration and patch formatting. They do not build the image,
verify Linux package downloads, or prove container startup and agent execution.
