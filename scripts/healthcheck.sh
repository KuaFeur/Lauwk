#!/usr/bin/env bash
set -euo pipefail

DATA_DIR="${DATA_DIR:-/home/container/.lauwk}"
DB_PASSWORD="${POSTGRES_PASSWORD:-}"
if [[ -z "$DB_PASSWORD" && -s "$DATA_DIR/.postgres_password" ]]; then
  DB_PASSWORD="$(cat "$DATA_DIR/.postgres_password")"
fi

pg_isready -h 127.0.0.1 -p "${POSTGRES_PORT:-5432}" -U "${POSTGRES_USER:-lauwk}" -d "${POSTGRES_DB:-lauwk}" >/dev/null
PGPASSWORD="$DB_PASSWORD" psql -h 127.0.0.1 -p "${POSTGRES_PORT:-5432}" \
  -U "${POSTGRES_USER:-lauwk}" -d "${POSTGRES_DB:-lauwk}" -tAc 'SELECT 1' | grep -q 1
redis-cli -h 127.0.0.1 -p "${REDIS_PORT:-6379}" ping | grep -q PONG
curl --fail --silent http://127.0.0.1:"${PORT:-6410}"/healthz >/dev/null
