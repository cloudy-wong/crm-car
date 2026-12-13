-- CRM-Car 回滚 0006 → 0005
DROP INDEX IF EXISTS ix_account_activity_order;
DROP INDEX IF EXISTS ix_account_live_updated;
PRAGMA user_version = 4;
