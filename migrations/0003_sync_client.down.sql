-- CRM-Car 回滚 0003 → 0002
DROP INDEX IF EXISTS ix_sync_entity_pending;
DROP TABLE IF EXISTS sync_conflict;
DROP TABLE IF EXISTS sync_entity;
DROP TABLE IF EXISTS sync_state;
PRAGMA user_version = 2;
