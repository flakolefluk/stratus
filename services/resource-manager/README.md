# Resource manager

Rust service for managed data resources.

M0 is a heartbeat loop. M2 adds:

- Postgres via CloudNativePG (HA, PITR, PgBouncer, pgvector)
- Valkey lifecycle + snapshot/restore
- credential generation and staged rotation
- backups to S3 and restore-to-new-cluster
- usage events (compute seconds, storage bytes, connections)
