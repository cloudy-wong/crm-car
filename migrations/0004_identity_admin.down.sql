-- CRM-Car 回滚 0004 → 0003
DROP INDEX IF EXISTS ix_audit_at;
DROP INDEX IF EXISTS ix_device_user;
DROP INDEX IF EXISTS ix_session_user;
DROP INDEX IF EXISTS ix_user_role;
DROP INDEX IF EXISTS ix_user_status;
PRAGMA user_version = 3;
