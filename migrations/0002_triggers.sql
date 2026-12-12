-- CRM-Car 迁移 0002 · 只追加触发器与数据完整性触发器
-- 只追加：stage_history / audit_log / merge_log / change_log 禁 UPDATE+DELETE；saved_view 禁 DELETE。
-- E18 允许修改 filter/sort/columns，但每次修改由应用层写 audit（R-001/BR-12）。

CREATE TRIGGER trg_stage_history_no_update
BEFORE UPDATE ON stage_history
BEGIN
  SELECT RAISE(ABORT, 'append_only: stage_history 不允许 UPDATE');
END;

CREATE TRIGGER trg_stage_history_no_delete
BEFORE DELETE ON stage_history
BEGIN
  SELECT RAISE(ABORT, 'append_only: stage_history 不允许 DELETE');
END;

CREATE TRIGGER trg_audit_log_no_update
BEFORE UPDATE ON audit_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: audit_log 不允许 UPDATE');
END;

CREATE TRIGGER trg_audit_log_no_delete
BEFORE DELETE ON audit_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: audit_log 不允许 DELETE');
END;

CREATE TRIGGER trg_merge_log_no_update
BEFORE UPDATE ON merge_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: merge_log 不允许 UPDATE');
END;

CREATE TRIGGER trg_merge_log_no_delete
BEFORE DELETE ON merge_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: merge_log 不允许 DELETE');
END;

CREATE TRIGGER trg_change_log_no_update
BEFORE UPDATE ON change_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: change_log 不允许 UPDATE');
END;

CREATE TRIGGER trg_change_log_no_delete
BEFORE DELETE ON change_log
BEGIN
  SELECT RAISE(ABORT, 'append_only: change_log 不允许 DELETE');
END;

CREATE TRIGGER trg_saved_view_no_delete
BEFORE DELETE ON saved_view
BEGIN
  SELECT RAISE(ABORT, 'append_only: saved_view 不允许 DELETE');
END;

-- E17 只允许写与 data_type 对应的一个 value_* 列
CREATE TRIGGER trg_custom_value_single_column_insert
BEFORE INSERT ON custom_field_value
WHEN ((NEW.value_text IS NOT NULL) + (NEW.value_num IS NOT NULL) + (NEW.value_date IS NOT NULL) + (NEW.value_bool IS NOT NULL)) > 1
BEGIN
  SELECT RAISE(ABORT, 'custom_field_value: 只能写一个 value_* 列');
END;

CREATE TRIGGER trg_custom_value_single_column_update
BEFORE UPDATE ON custom_field_value
WHEN ((NEW.value_text IS NOT NULL) + (NEW.value_num IS NOT NULL) + (NEW.value_date IS NOT NULL) + (NEW.value_bool IS NOT NULL)) > 1
BEGIN
  SELECT RAISE(ABORT, 'custom_field_value: 只能写一个 value_* 列');
END;

PRAGMA user_version = 2;
