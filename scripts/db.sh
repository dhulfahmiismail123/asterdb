#!/usr/bin/env bash
set -euo pipefail

DB_USER="asterdb"
DB_PASS="asterdb_dev_password"
DB_NAME="asterdb_test"

cmd="${1:-help}"

case "$cmd" in
  setup)
    sudo systemctl enable --now postgresql
    sudo -u postgres psql -tc "SELECT 1 FROM pg_roles WHERE rolname='${DB_USER}'" | grep -q 1 || \
      sudo -u postgres psql -c "CREATE USER ${DB_USER} WITH SUPERUSER PASSWORD '${DB_PASS}';"
    sudo -u postgres psql -tc "SELECT 1 FROM pg_database WHERE datname='${DB_NAME}'" | grep -q 1 || \
      sudo -u postgres psql -c "CREATE DATABASE ${DB_NAME} OWNER ${DB_USER};"
    echo "OK: PostgreSQL ready (${DB_NAME})"
    ;;
  reset)
    sudo -u postgres psql -c "DROP DATABASE IF EXISTS ${DB_NAME};"
    sudo -u postgres psql -c "CREATE DATABASE ${DB_NAME} OWNER ${DB_USER};"
    echo "OK: Database ${DB_NAME} recreated"
    ;;
  status)
    pg_isready -h localhost -p 5432 -U "${DB_USER}" -d "${DB_NAME}"
    ;;
  psql)
    PGPASSWORD="${DB_PASS}" psql -h localhost -U "${DB_USER}" -d "${DB_NAME}"
    ;;
  *)
    echo "Usage: ./scripts/db.sh {setup|reset|status|psql}"
    exit 1
    ;;
esac
