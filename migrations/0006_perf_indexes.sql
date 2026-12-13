-- CRM-Car 迁移 0006 · S9.B1 30 人并发热点索引
-- 只增索引：不改 22 张业务表列、不建新表、不改 0001–0004 语义；回滚见 0006_perf_indexes.down.sql。
-- 依据 EXPLAIN QUERY PLAN（10k account / 30k contact）：
--   1) 列表 SELECT ... WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 200
--      -> 旧计划无可用索引，走全表扫描 + 临时 B-tree 排序；补偏序索引后直接按索引倒序取前 200 行。
--   2) 搜索 ORDER BY COALESCE(last_activity_at, updated_at) DESC LIMIT 50
--      -> 旧计划走临时 B-tree；补表达式偏序索引后消除排序。
CREATE INDEX ix_account_live_updated ON account(updated_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_activity_order ON account(COALESCE(last_activity_at, updated_at) DESC) WHERE deleted_at IS NULL;

PRAGMA user_version = 5;
