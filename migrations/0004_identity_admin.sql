-- CRM-Car 迁移 0004 · S9.A1 用户管理（identity/admin）
-- 只补索引：不改 22 张业务表列、不建新表、不改 0001–0003 语义。
-- 管理写操作复用既有 user/team/role/session/device/audit_log，幂等复用 sync_applied。

CREATE INDEX ix_user_status ON user(status) WHERE deleted_at IS NULL;
CREATE INDEX ix_user_role   ON user(role_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_session_user ON session(user_id, created_at);
CREATE INDEX ix_device_user  ON device(user_id, revoked_at);
CREATE INDEX ix_audit_at     ON audit_log(at);

PRAGMA user_version = 4;
