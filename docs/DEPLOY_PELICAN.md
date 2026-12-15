# Deploy Lauwk Web on Pelican

## Image

The repository workflow builds and publishes:

- `ghcr.io/kuafeur/lauwk:latest` from pushes to `main`
- `ghcr.io/kuafeur/lauwk:sha-<commit>` for immutable commit pinning
- `ghcr.io/kuafeur/lauwk:<tag>` for version tags

The first successful GitHub Actions publish creates the GHCR package. Set its package visibility to **Public** in GitHub Packages if Pelican nodes should pull it without registry credentials. Prefer pinning a tested SHA tag for production deployments.

## Import the egg

1. Open Pelican Admin → Eggs → Import.
2. Upload `egg/egg-lauwk-web.json`.
3. Create a server using the **Lauwk Web** egg.
4. Allocate one TCP port and set the egg's `HTTP Port` variable to that exact port (default: `6410`).
5. Select the `Lauwk latest` image and start the server.

The image listens on `0.0.0.0:$PORT` (default: `6410`). Point the reverse proxy for `lauwk.voxy-bot.xyz` at the allocated node address and port. Configure TLS at the reverse proxy / Cloudflare layer.

## Routes

- `/` — public landing page.
- `/app` — application entrypoint placeholder until messaging features are implemented.
- `/healthz` — plain-text health endpoint.

## Important

This is an initial landing-page deployment, not the complete messaging service. No account system, conversations, database, E2EE or upload service is implemented yet. Do not expose it as a production messaging service or store user data in this initial container.

The container runs as UID/GID 10001, uses a multi-stage build, and contains only the compiled Rust binary and CA certificates. It is built for `linux/amd64` and `linux/arm64`.
