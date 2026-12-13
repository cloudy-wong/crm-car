-- CRM-Car 迁移 0003 · S8.4-B 本地↔远端同步驱动表
-- 只新增支撑表：不改 22 张业务表，不改 change_log / audit_log 等只追加表。
-- change_log 仍是唯一本地变更源；是否待推送由 sync_entity.base_fields 与当前行做字段差计算。

-- 同步游标与状态（键值）
CREATE TABLE sync_state (
  key        TEXT PRIMARY KEY,
  value      TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

-- 每实体的同步基线：远端 row_version + 远端字段快照 + 进行中的 change_id
CREATE TABLE sync_entity (
  entity              TEXT NOT NULL,
  entity_id           TEXT NOT NULL,
  -- 本地 base 对应的远端 row_version（0 = 远端尚不存在）
  remote_row_version  INTEGER NOT NULL DEFAULT 0,
  -- 本地 base 的远端字段快照（canonical JSON），用于字段级差与 base_fields 上报
  base_fields         TEXT NOT NULL DEFAULT '{}',
  -- 已发出、尚未确认的 change_id：网络失败/丢响应时复用，保证服务端幂等
  pending_change_id   TEXT,
  -- merged 后需等到远端 rv 达到该值，pull 到后清空 pending
  pending_until_rv    INTEGER,
  state               TEXT NOT NULL DEFAULT 'idle'
                      CHECK (state IN ('idle','conflict','rejected')),
  attempts            INTEGER NOT NULL DEFAULT 0,
  last_error          TEXT,
  updated_at          TEXT NOT NULL,
  PRIMARY KEY (entity, entity_id)
);
CREATE INDEX ix_sync_entity_pending ON sync_entity(pending_change_id) WHERE pending_change_id IS NOT NULL;

-- 本地发现的冲突：保存发现时的服务端快照/版本，供裁决后重建基线
CREATE TABLE sync_conflict (
  conflict_id        TEXT PRIMARY KEY,
  base_fields        TEXT NOT NULL,
  remote_row_version INTEGER NOT NULL,
  processed_at       TEXT,
  created_at         TEXT NOT NULL
);

PRAGMA user_version = 3;
