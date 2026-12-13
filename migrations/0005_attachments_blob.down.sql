-- CRM-Car 回滚 0005 → 0004（附件 blob 表移除；E15 新增三列留在表内，旧代码忽略）
-- 可重复执行：全部使用 IF EXISTS。
DROP INDEX IF EXISTS ix_attachment_blob;
DROP INDEX IF EXISTS ix_attachment_ref_entity;
DROP INDEX IF EXISTS ux_attachment_ref;
DROP INDEX IF EXISTS ux_blob_upload_active;
DROP INDEX IF EXISTS ix_blob_upload_resume;
DROP INDEX IF EXISTS ux_blob_storage;
DROP INDEX IF EXISTS ux_blob_hash;
-- FK 安全顺序：先引用方（attachment_ref），再被引用方（blob）；其余表无外键依赖
DROP TABLE IF EXISTS attachment_ref;
DROP TABLE IF EXISTS blob_chunk;
DROP TABLE IF EXISTS blob_upload;
DROP TABLE IF EXISTS blob_kek;
DROP TABLE IF EXISTS blob_meta;
DROP TABLE IF EXISTS blob;
PRAGMA user_version = 5;
