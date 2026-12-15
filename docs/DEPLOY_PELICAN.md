# Deploy Lauwk on Pelican

## Image contents

The multi-stage Docker build produces one image containing:

- Lauwk's Rust/Axum web process.
- PostgreSQL **19** from the official PostgreSQL APT repository.
- Redis **8.12.2**, built from the upstream Redis release archive.
- A small process entrypoint that initializes and supervises all three processes.

The build workflow publishes `ghcr.io/kuafeur/lauwk:latest` from pushes to `main`, immutable `sha-<commit>` tags, and version tags. It targets `linux/amd64` and `linux/arm64`.

## Network exposure

Only Lauwk's HTTP port is exposed: `6410` by default (or the value of `PORT`).

PostgreSQL listens on `127.0.0.1:5432` and Redis on `127.0.0.1:6379` inside the container. Do not create public Pelican allocations for either database port. The application receives:

- `DATABASE_URL`
- `REDIS_URL`
- `PGHOST`, `PGPORT`, `PGUSER`, `PGDATABASE`
- `REDIS_HOST`, `REDIS_DB`

These variables prepare the runtime for future application development; the current landing page does not yet use the databases.

## Persistent data

Both database stores live under `DATA_DIR`, defaulting to `/home/container/.lauwk`:

- `postgres/` — PostgreSQL cluster.
- `redis/` — Redis append-only persistence.
- `.postgres_password` — application-role password.
- `.postgres_superuser_password` — separate PostgreSQL administrator password.

Keep this directory on Pelican's persistent server volume. Do not delete it when updating or recreating the container. Back it up before upgrades or manual database operations.

On first startup, PostgreSQL creates the configured `POSTGRES_USER` and `POSTGRES_DB`. If `POSTGRES_PASSWORD` is empty, the entrypoint generates a random URL-safe password for the restricted application role. It separately generates a PostgreSQL administrator password. Both are stored in root-only files in the persistent data directory and reused on later starts. The app role owns its database but is not a superuser and cannot create roles or databases. The administrator credential is not passed to the Lauwk process. Changing `POSTGRES_PASSWORD` after initialization does not rotate the role password; perform an explicit SQL password rotation and update the persisted secret together.

The entrypoint starts PostgreSQL and Redis, waits for both readiness checks, then starts Lauwk. Each process runs as its own unprivileged system user. The container init process supervises the three processes and stops the remaining services if one exits.

## Import the egg

1. Open Pelican Admin → Eggs → Import.
2. Import `egg/egg-lauwk-web.json`.
3. Create a server using the **Lauwk** egg.
4. Allocate one TCP port for Lauwk's HTTP service (default `6410`).
5. Select `ghcr.io/kuafeur/lauwk:latest` and start the server.
6. Ensure the server's persistent `/home/container` volume is retained across container recreation.

Do not allocate or expose PostgreSQL or Redis ports publicly.

## Routes

- `/` — public landing page.
- `/app` — application entrypoint placeholder until messaging features are implemented.
- `/healthz` — health endpoint; the Docker health check also verifies PostgreSQL and Redis.

## Operational note

Bundling multiple processes in one container is a deliberate convenience for this single-container Pelican deployment. For a larger production deployment, PostgreSQL and Redis should be split into independently managed services with separate resource limits, backups, upgrades and network policies.
