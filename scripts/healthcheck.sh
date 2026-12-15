#!/usr/bin/env bash
set -euo pipefail
pg_isready -h 127.0.0.1 -p "${POSTGRES_PORT:-5432}" -U "${POSTGRES_USER:-lauwk}" -d "${POSTGRES_DB:-lauwk}" >/dev/null
redis-cli -h 127.0.0.1 -p "${REDIS_PORT:-6379}" ping | grep -q PONG
curl --fail --silent http://127.0.0.1:"${PORT:-6410}"/healthz >/dev/null
