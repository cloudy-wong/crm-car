-- CRM-Car 回滚 0002 → 0001
DROP TRIGGER IF EXISTS trg_custom_value_single_column_update;
DROP TRIGGER IF EXISTS trg_custom_value_single_column_insert;
DROP TRIGGER IF EXISTS trg_saved_view_no_delete;
DROP TRIGGER IF EXISTS trg_change_log_no_delete;
DROP TRIGGER IF EXISTS trg_change_log_no_update;
DROP TRIGGER IF EXISTS trg_merge_log_no_delete;
DROP TRIGGER IF EXISTS trg_merge_log_no_update;
DROP TRIGGER IF EXISTS trg_audit_log_no_delete;
DROP TRIGGER IF EXISTS trg_audit_log_no_update;
DROP TRIGGER IF EXISTS trg_stage_history_no_delete;
DROP TRIGGER IF EXISTS trg_stage_history_no_update;
PRAGMA user_version = 1;
