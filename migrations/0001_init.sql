-- CRM-Car 迁移 0001 · 22 张业务表 + 同步/认证支撑表
-- 约定：
--   * 主键一律客户端生成 ULID（TEXT(26)），禁 AUTOINCREMENT（change_log.seq 是同步游标，不是业务主键）
--   * 业务公共列：created_at/created_by/updated_at/updated_by/row_version/origin_device_id/deleted_at
--   * 只追加表豁免：stage_history / saved_view(仅禁删除) / audit_log / merge_log / change_log
--   * 金额定点：*_cents INTEGER（dec(18,2) × 100）；数量 qty_milli INTEGER（dec(18,3) × 1000）
--   * 时间：ISO-8601 UTC 文本；日期：ISO-8601 date
--   * 业务表禁止绝对路径：附件只存 content_hash + storage_key + storage_kind

PRAGMA foreign_keys = ON;

-- E13 team（先建，供 user 引用）
CREATE TABLE team (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  parent_id    TEXT REFERENCES team(id),
  leader_id    TEXT,
  path         TEXT NOT NULL,
  active       INTEGER NOT NULL DEFAULT 1,
  created_at   TEXT NOT NULL,
  created_by   TEXT NOT NULL DEFAULT 'system',
  updated_at   TEXT NOT NULL,
  updated_by   TEXT NOT NULL DEFAULT 'system',
  row_version  INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL DEFAULT 'system',
  deleted_at   TEXT
);
CREATE UNIQUE INDEX ux_team_name ON team(name) WHERE deleted_at IS NULL;

-- E14 role
CREATE TABLE role (
  id           TEXT PRIMARY KEY,
  code         TEXT NOT NULL CHECK (code IN ('admin','director','manager','rep','viewer')),
  name         TEXT NOT NULL,
  scope        TEXT NOT NULL CHECK (scope IN ('self','team','team_tree','all')),
  permissions_json TEXT NOT NULL,
  is_system    INTEGER NOT NULL DEFAULT 0,
  created_at   TEXT NOT NULL,
  created_by   TEXT NOT NULL DEFAULT 'system',
  updated_at   TEXT NOT NULL,
  updated_by   TEXT NOT NULL DEFAULT 'system',
  row_version  INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL DEFAULT 'system',
  deleted_at   TEXT
);
CREATE UNIQUE INDEX ux_role_code ON role(code) WHERE deleted_at IS NULL;

-- E12 user
CREATE TABLE user (
  id              TEXT PRIMARY KEY,
  login           TEXT NOT NULL,
  display_name    TEXT NOT NULL,
  email           TEXT NOT NULL,
  password_hash   TEXT NOT NULL,
  password_algo   TEXT NOT NULL DEFAULT 'argon2id' CHECK (password_algo IN ('argon2id','pbkdf2')),
  must_change_pwd INTEGER NOT NULL DEFAULT 1,
  pwd_changed_at  TEXT NOT NULL,
  role_id         TEXT NOT NULL REFERENCES role(id),
  team_id         TEXT NOT NULL REFERENCES team(id),
  manager_id      TEXT REFERENCES user(id),
  status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','disabled','locked')),
  failed_attempts INTEGER NOT NULL DEFAULT 0,
  locked_until    TEXT,
  last_login_at   TEXT,
  locale          TEXT NOT NULL DEFAULT 'zh-CN' CHECK (locale IN ('zh-CN','en-US')),
  created_at      TEXT NOT NULL,
  created_by      TEXT NOT NULL DEFAULT 'system',
  updated_at      TEXT NOT NULL,
  updated_by      TEXT NOT NULL DEFAULT 'system',
  row_version     INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL DEFAULT 'system',
  deleted_at      TEXT
);
CREATE UNIQUE INDEX ux_user_login ON user(login) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_user_email ON user(email) WHERE deleted_at IS NULL;
CREATE INDEX ix_user_team ON user(team_id) WHERE deleted_at IS NULL;

-- E01 account
CREATE TABLE account (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL CHECK (length(name) BETWEEN 2 AND 200),
  norm_name     TEXT NOT NULL,
  short_name    TEXT,
  domain        TEXT,
  tax_no        TEXT,
  industry      TEXT NOT NULL DEFAULT '其他' CHECK (industry IN ('制造','信息技术','批发零售','建筑','医药','金融','教育','政府','其他')),
  scale         TEXT CHECK (scale IS NULL OR scale IN ('1-50','51-200','201-1000','1000+')),
  province      TEXT,
  city          TEXT,
  phone         TEXT,
  email         TEXT,
  address       TEXT,
  source        TEXT NOT NULL DEFAULT '自建' CHECK (source IN ('自建','Excel导入','转介绍','展会','官网','电话','其他')),
  level         TEXT NOT NULL DEFAULT 'C' CHECK (level IN ('A','B','C','D')),
  status        TEXT NOT NULL DEFAULT 'lead' CHECK (status IN ('lead','active','customer','dormant','churned','merged')),
  owner_id      TEXT NOT NULL REFERENCES user(id),
  team_id       TEXT NOT NULL REFERENCES team(id),
  parent_id     TEXT REFERENCES account(id),
  merged_into_id TEXT REFERENCES account(id),
  internal_note TEXT,
  last_activity_at TEXT,
  next_follow_at TEXT,
  archived_at   TEXT,
  loss_reason   TEXT,
  churn_reason  TEXT,
  depth         INTEGER NOT NULL DEFAULT 1 CHECK (depth BETWEEN 1 AND 5),
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
-- BR-01 去重在应用层（admin override 必须能落库，故 norm_name 不做 DB 唯一）
CREATE INDEX ix_account_norm_name ON account(norm_name) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_created ON account(created_at) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_metrics ON account(created_at, status, source) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_account_domain ON account(domain) WHERE deleted_at IS NULL AND domain IS NOT NULL AND domain <> '';
CREATE UNIQUE INDEX ux_account_tax_no ON account(tax_no) WHERE deleted_at IS NULL AND tax_no IS NOT NULL AND tax_no <> '';
CREATE INDEX ix_account_owner ON account(owner_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_team ON account(team_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_status ON account(status) WHERE deleted_at IS NULL;
CREATE INDEX ix_account_parent ON account(parent_id);
CREATE INDEX ix_account_phone ON account(phone) WHERE deleted_at IS NULL AND phone IS NOT NULL AND phone <> '';

-- E02 contact
CREATE TABLE contact (
  id            TEXT PRIMARY KEY,
  account_id    TEXT NOT NULL REFERENCES account(id),
  name          TEXT NOT NULL,
  title         TEXT,
  dept          TEXT,
  mobile        TEXT,
  phone         TEXT,
  email         TEXT,
  wechat        TEXT,
  is_primary    INTEGER NOT NULL DEFAULT 0,
  decision_role TEXT NOT NULL DEFAULT '未知' CHECK (decision_role IN ('决策者','影响者','使用者','守门人','未知')),
  birthday      TEXT,
  status        TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','left','invalid','merged')),
  last_contact_at TEXT,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_contact_mobile ON contact(mobile) WHERE deleted_at IS NULL AND mobile IS NOT NULL AND mobile <> '';
CREATE UNIQUE INDEX ux_contact_email ON contact(email) WHERE deleted_at IS NULL AND email IS NOT NULL AND email <> '';
CREATE UNIQUE INDEX ux_contact_primary ON contact(account_id) WHERE is_primary = 1 AND deleted_at IS NULL;
CREATE INDEX ix_contact_account ON contact(account_id) WHERE deleted_at IS NULL;

-- E03 opportunity
CREATE TABLE opportunity (
  id            TEXT PRIMARY KEY,
  code          TEXT NOT NULL,
  name          TEXT NOT NULL,
  account_id    TEXT NOT NULL REFERENCES account(id),
  stage         TEXT NOT NULL DEFAULT 'S0' CHECK (stage IN ('S0','S1','S2','S3','W','L')),
  amount_cents  INTEGER NOT NULL DEFAULT 0 CHECK (amount_cents >= 0),
  currency      TEXT NOT NULL DEFAULT 'CNY' CHECK (currency IN ('CNY','USD','EUR')),
  probability   INTEGER CHECK (probability IS NULL OR probability BETWEEN 0 AND 100),
  expected_close_date TEXT,
  actual_close_date   TEXT,
  win_loss_reason TEXT CHECK (win_loss_reason IS NULL OR win_loss_reason IN ('价格','功能','关系','交付','预算','取消','其他','未填写')),
  competitor    TEXT,
  owner_id      TEXT NOT NULL REFERENCES user(id),
  team_id       TEXT NOT NULL REFERENCES team(id),
  source        TEXT NOT NULL DEFAULT '自建' CHECK (source IN ('自建','导入','转介绍','其他')),
  stage_entered_at TEXT NOT NULL,
  is_stale      INTEGER NOT NULL DEFAULT 0,
  frozen        INTEGER NOT NULL DEFAULT 0,
  stage_weight  INTEGER,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_opportunity_code ON opportunity(code) WHERE deleted_at IS NULL;
CREATE INDEX ix_opportunity_account ON opportunity(account_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_opportunity_stage ON opportunity(stage) WHERE deleted_at IS NULL;
CREATE INDEX ix_opportunity_stage_expected ON opportunity(stage, expected_close_date) WHERE deleted_at IS NULL;
CREATE INDEX ix_opportunity_metrics ON opportunity(stage, expected_close_date, currency, amount_cents, probability) WHERE deleted_at IS NULL;
CREATE INDEX ix_opportunity_owner ON opportunity(owner_id) WHERE deleted_at IS NULL;

-- E04 stage_history（只追加；无 row_version/deleted_at）
CREATE TABLE stage_history (
  id            TEXT PRIMARY KEY,
  opportunity_id TEXT NOT NULL,
  from_stage    TEXT,
  to_stage      TEXT NOT NULL CHECK (to_stage IN ('S0','S1','S2','S3','W','L')),
  amount_cents  INTEGER,
  probability_at_change INTEGER,
  reason        TEXT,
  changed_by    TEXT NOT NULL,
  changed_at    TEXT NOT NULL
);
CREATE INDEX ix_stage_history_opp ON stage_history(opportunity_id, changed_at);

-- E05 contract
CREATE TABLE contract (
  id            TEXT PRIMARY KEY,
  contract_no   TEXT NOT NULL,
  title         TEXT NOT NULL,
  account_id    TEXT NOT NULL REFERENCES account(id),
  opportunity_id TEXT REFERENCES opportunity(id),
  amount_cents  INTEGER NOT NULL DEFAULT 0 CHECK (amount_cents >= 0),
  currency      TEXT NOT NULL DEFAULT 'CNY' CHECK (currency IN ('CNY','USD','EUR')),
  sign_date     TEXT NOT NULL,
  start_date    TEXT NOT NULL,
  end_date      TEXT NOT NULL,
  status        TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','pending_approval','effective','performing','completed','terminated')),
  payment_terms TEXT NOT NULL DEFAULT '一次性' CHECK (payment_terms IN ('一次性','分期','里程碑')),
  terminate_reason TEXT,
  attachment_id TEXT REFERENCES attachment(id),
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_contract_no ON contract(contract_no) WHERE deleted_at IS NULL;
CREATE INDEX ix_contract_opportunity ON contract(opportunity_id) WHERE opportunity_id IS NOT NULL;
CREATE INDEX ix_contract_account ON contract(account_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_contract_status ON contract(status) WHERE deleted_at IS NULL;

-- E07 product
CREATE TABLE product (
  id            TEXT PRIMARY KEY,
  code          TEXT NOT NULL,
  name          TEXT NOT NULL,
  category      TEXT NOT NULL CHECK (category IN ('硬件','软件','服务','订阅','其他')),
  list_price_cents INTEGER NOT NULL DEFAULT 0 CHECK (list_price_cents >= 0),
  unit          TEXT NOT NULL DEFAULT '套',
  active        INTEGER NOT NULL DEFAULT 1,
  description   TEXT,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_product_code ON product(code) WHERE deleted_at IS NULL;

-- E06 contract_line
CREATE TABLE contract_line (
  id            TEXT PRIMARY KEY,
  contract_id   TEXT NOT NULL REFERENCES contract(id),
  seq           INTEGER NOT NULL,
  product_id    TEXT REFERENCES product(id),
  item_name     TEXT NOT NULL,
  qty_milli     INTEGER NOT NULL CHECK (qty_milli > 0),
  unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents >= 0),
  discount_bp   INTEGER NOT NULL DEFAULT 0 CHECK (discount_bp BETWEEN 0 AND 10000),
  amount_cents  INTEGER NOT NULL CHECK (amount_cents >= 0),
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_contract_line_seq ON contract_line(contract_id, seq) WHERE deleted_at IS NULL;
CREATE INDEX ix_contract_line_contract ON contract_line(contract_id) WHERE deleted_at IS NULL;

-- E08 activity
CREATE TABLE activity (
  id            TEXT PRIMARY KEY,
  type          TEXT NOT NULL DEFAULT '电话' CHECK (type IN ('电话','拜访','邮件','微信','会议','演示','其他')),
  subject       TEXT NOT NULL,
  account_id    TEXT NOT NULL REFERENCES account(id),
  contact_id    TEXT REFERENCES contact(id),
  opportunity_id TEXT REFERENCES opportunity(id),
  contract_id   TEXT REFERENCES contract(id),
  occurred_at   TEXT NOT NULL,
  duration_min  INTEGER CHECK (duration_min IS NULL OR duration_min BETWEEN 0 AND 1440),
  content       TEXT NOT NULL,
  result        TEXT NOT NULL DEFAULT '待跟进' CHECK (result IN ('有效','无效','待跟进','已成交','已拒绝')),
  next_action   TEXT,
  source        TEXT NOT NULL DEFAULT '手工' CHECK (source IN ('手工','导入','系统生成')),
  is_backfill   INTEGER NOT NULL DEFAULT 0,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE INDEX ix_activity_account ON activity(account_id) WHERE deleted_at IS NULL;
CREATE INDEX ix_activity_occurred ON activity(occurred_at) WHERE deleted_at IS NULL;
CREATE INDEX ix_activity_occurred_account ON activity(occurred_at, account_id, source) WHERE deleted_at IS NULL;

-- E09 task
CREATE TABLE task (
  id            TEXT PRIMARY KEY,
  title         TEXT NOT NULL,
  type          TEXT NOT NULL DEFAULT '回访' CHECK (type IN ('回访','报价','合同','内部','其他')),
  due_at        TEXT NOT NULL,
  remind_at     TEXT,
  status        TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','done','cancelled','expired')),
  urgency       TEXT NOT NULL DEFAULT 'normal' CHECK (urgency IN ('low','normal','high')),
  owner_id      TEXT NOT NULL REFERENCES user(id),
  related_type  TEXT NOT NULL DEFAULT 'account' CHECK (related_type IN ('account','contact','opportunity','contract')),
  related_id    TEXT NOT NULL,
  rule_key      TEXT,
  source        TEXT NOT NULL DEFAULT '手工' CHECK (source IN ('手工','规则生成')),
  completed_at  TEXT,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE INDEX ix_task_owner_status ON task(owner_id, status) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_task_rule_key ON task(rule_key) WHERE rule_key IS NOT NULL;

-- E10 tag
CREATE TABLE tag (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  scope         TEXT NOT NULL CHECK (scope IN ('account','contact','opportunity','contract','activity')),
  color         TEXT NOT NULL DEFAULT '#6B7280',
  is_system     INTEGER NOT NULL DEFAULT 0,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_tag_name_scope ON tag(name, scope) WHERE deleted_at IS NULL;

-- E11 tag_link
CREATE TABLE tag_link (
  id            TEXT PRIMARY KEY,
  tag_id        TEXT NOT NULL REFERENCES tag(id),
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  entity_id     TEXT NOT NULL,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_tag_link ON tag_link(tag_id, entity_type, entity_id) WHERE deleted_at IS NULL;

-- E15 attachment
CREATE TABLE attachment (
  id            TEXT PRIMARY KEY,
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  entity_id     TEXT NOT NULL,
  file_name     TEXT NOT NULL,
  mime          TEXT NOT NULL DEFAULT 'application/octet-stream',
  size_bytes    INTEGER NOT NULL CHECK (size_bytes >= 0 AND size_bytes <= 209715200),
  content_hash  TEXT NOT NULL,
  storage_key   TEXT NOT NULL,
  storage_kind  TEXT NOT NULL DEFAULT 'local_blob' CHECK (storage_kind IN ('local_blob','remote_blob')),
  is_internal   INTEGER NOT NULL DEFAULT 0,
  ref_count     INTEGER NOT NULL DEFAULT 1,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_attachment_hash ON attachment(content_hash) WHERE deleted_at IS NULL;
CREATE INDEX ix_attachment_entity ON attachment(entity_type, entity_id) WHERE deleted_at IS NULL;

-- E16 custom_field_def
CREATE TABLE custom_field_def (
  id            TEXT PRIMARY KEY,
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  field_key     TEXT NOT NULL CHECK (length(field_key) BETWEEN 2 AND 40),
  label         TEXT NOT NULL,
  data_type     TEXT NOT NULL CHECK (data_type IN ('text','multiline','number','decimal','date','datetime','bool','enum','url','percent','ref_user','ref_account')),
  enum_options_json TEXT,
  required      INTEGER NOT NULL DEFAULT 0,
  default_value TEXT,
  max_len       INTEGER,
  min_value_cents INTEGER,
  max_value_cents INTEGER,
  visible_roles TEXT NOT NULL DEFAULT '["admin"]',
  editable_roles TEXT NOT NULL DEFAULT '["admin"]',
  indexed       INTEGER NOT NULL DEFAULT 0,
  sort_order    INTEGER NOT NULL DEFAULT 100,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_custom_field_key ON custom_field_def(entity_type, field_key) WHERE deleted_at IS NULL;

-- E17 custom_field_value
CREATE TABLE custom_field_value (
  id            TEXT PRIMARY KEY,
  field_def_id  TEXT NOT NULL REFERENCES custom_field_def(id),
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  entity_id     TEXT NOT NULL,
  value_text    TEXT,
  value_num     INTEGER,
  value_date    TEXT,
  value_bool    INTEGER,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE UNIQUE INDEX ux_custom_value ON custom_field_value(field_def_id, entity_id) WHERE deleted_at IS NULL;

-- E18 saved_view（只追加表：无 row_version/deleted_at；允许 UPDATE，禁 DELETE）
CREATE TABLE saved_view (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','opportunity','contract','activity')),
  owner_id      TEXT NOT NULL REFERENCES user(id),
  scope         TEXT NOT NULL DEFAULT 'private' CHECK (scope IN ('private','team','all')),
  filter_json   TEXT NOT NULL,
  sort_json     TEXT,
  columns_json  TEXT NOT NULL,
  is_invalid    INTEGER NOT NULL DEFAULT 0,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_by    TEXT NOT NULL
);
CREATE UNIQUE INDEX ux_saved_view_name ON saved_view(owner_id, scope, name);

-- E19 audit_log（只追加）
CREATE TABLE audit_log (
  id            TEXT PRIMARY KEY,
  at            TEXT NOT NULL,
  actor_id      TEXT NOT NULL,
  actor_device  TEXT NOT NULL,
  action        TEXT NOT NULL CHECK (action IN ('create','update','delete','restore','merge','merge_undo','export','import','batch','login','login_fail','permission_change','notify','query')),
  entity_type   TEXT,
  entity_id     TEXT,
  field_changes TEXT,
  before_hash   TEXT,
  after_hash    TEXT,
  result        TEXT NOT NULL CHECK (result IN ('success','denied','error')),
  batch_id      TEXT,
  reason        TEXT
);
CREATE INDEX ix_audit_entity ON audit_log(entity_type, entity_id, at);
CREATE INDEX ix_audit_actor ON audit_log(actor_id, at);
CREATE INDEX ix_audit_action ON audit_log(action, at);

-- E20 import_batch
CREATE TABLE import_batch (
  id            TEXT PRIMARY KEY,
  file_name     TEXT NOT NULL,
  file_hash     TEXT NOT NULL,
  entity_type   TEXT NOT NULL,
  mapping_json  TEXT NOT NULL,
  dup_strategy  TEXT NOT NULL DEFAULT 'skip' CHECK (dup_strategy IN ('skip','update','create')),
  total_rows    INTEGER NOT NULL DEFAULT 0,
  ok_rows       INTEGER NOT NULL DEFAULT 0,
  error_rows    INTEGER NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','committed','failed','rolled_back')),
  dry_run       INTEGER NOT NULL DEFAULT 1,
  operator_id   TEXT NOT NULL REFERENCES user(id),
  started_at    TEXT,
  finished_at   TEXT,
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE INDEX ix_import_batch_hash ON import_batch(file_hash, created_at);

-- E21 import_row_error
CREATE TABLE import_row_error (
  id            TEXT PRIMARY KEY,
  batch_id      TEXT NOT NULL REFERENCES import_batch(id),
  row_no        INTEGER NOT NULL,
  raw_json      TEXT NOT NULL,
  error_code    TEXT NOT NULL CHECK (error_code IN ('E_DUP','E_REQUIRED','E_ENUM','E_TYPE','E_REF','E_TOO_LONG','E_RULE')),
  message       TEXT NOT NULL,
  suggestion    TEXT,
  resolution    TEXT NOT NULL DEFAULT 'pending' CHECK (resolution IN ('pending','skip','update','create','fixed')),
  created_at    TEXT NOT NULL,
  created_by    TEXT NOT NULL,
  updated_at    TEXT NOT NULL,
  updated_by    TEXT NOT NULL,
  row_version   INTEGER NOT NULL DEFAULT 1,
  origin_device_id TEXT NOT NULL,
  deleted_at    TEXT
);
CREATE INDEX ix_import_row_error_batch ON import_row_error(batch_id, row_no);

-- E22 merge_log（只追加）
CREATE TABLE merge_log (
  id            TEXT PRIMARY KEY,
  entity_type   TEXT NOT NULL CHECK (entity_type IN ('account','contact','tag')),
  target_id     TEXT NOT NULL,
  source_ids    TEXT NOT NULL,
  field_decision TEXT NOT NULL,
  merged_by     TEXT NOT NULL,
  merged_at     TEXT NOT NULL,
  undo_deadline TEXT NOT NULL,
  undone_at     TEXT,
  undone_by     TEXT
);

-- change_log（只追加；seq 是同步游标）
CREATE TABLE change_log (
  seq           INTEGER PRIMARY KEY AUTOINCREMENT,
  entity        TEXT NOT NULL,
  entity_id     TEXT NOT NULL,
  op            TEXT NOT NULL CHECK (op IN ('upsert','delete')),
  -- 被同步实体在本次变更后的 row_version / 墓碑时间；不是 change_log 行自身的乐观锁/软删列。
  -- 日志行本身只追加：无 updated_at/row_version/deleted_at，UPDATE/DELETE 由 0002 触发器拒绝。
  entity_row_version INTEGER NOT NULL,
  entity_deleted_at  TEXT,
  payload       TEXT,
  payload_hash  TEXT NOT NULL,
  device_id     TEXT NOT NULL,
  at            TEXT NOT NULL
);
CREATE INDEX ix_change_log_entity ON change_log(entity, entity_id);

-- 同步幂等：change_id 唯一，重复 push 返回上次结果
CREATE TABLE sync_applied (
  change_id     TEXT PRIMARY KEY,
  result_json   TEXT NOT NULL,
  at            TEXT NOT NULL
);

-- conflict（BR-07 冲突未决）
CREATE TABLE conflict (
  id            TEXT PRIMARY KEY,
  entity        TEXT NOT NULL,
  entity_id     TEXT NOT NULL,
  server_row_version INTEGER NOT NULL,
  client_row_version INTEGER NOT NULL,
  client_change_id TEXT NOT NULL,
  server_fields TEXT NOT NULL,
  client_fields TEXT NOT NULL,
  conflict_fields TEXT NOT NULL,
  status        TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','resolved','discarded')),
  resolution    TEXT,
  resolved_by   TEXT,
  created_at    TEXT NOT NULL,
  resolved_at   TEXT
);
CREATE INDEX ix_conflict_open ON conflict(status, created_at);

-- 认证：设备、会话
CREATE TABLE device (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES user(id),
  name          TEXT NOT NULL,
  platform      TEXT NOT NULL CHECK (platform IN ('linux','web','windows','android')),
  token_hash    TEXT NOT NULL,
  registered_at TEXT NOT NULL,
  last_seen_at  TEXT,
  revoked_at    TEXT
);
CREATE UNIQUE INDEX ux_device_token ON device(token_hash);

CREATE TABLE session (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES user(id),
  device_id     TEXT,
  access_hash   TEXT NOT NULL,
  refresh_hash  TEXT NOT NULL,
  access_expires_at  TEXT NOT NULL,
  refresh_expires_at TEXT NOT NULL,
  revoked_at    TEXT,
  created_at    TEXT NOT NULL,
  last_seen_at  TEXT
);
CREATE UNIQUE INDEX ux_session_access ON session(access_hash);
CREATE UNIQUE INDEX ux_session_refresh ON session(refresh_hash);

CREATE TABLE password_history (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES user(id),
  password_hash TEXT NOT NULL,
  changed_at    TEXT NOT NULL
);
CREATE INDEX ix_password_history_user ON password_history(user_id, changed_at);

-- 通知（BR-03/BR-15）
CREATE TABLE notification (
  id            TEXT PRIMARY KEY,
  user_id       TEXT NOT NULL REFERENCES user(id),
  kind          TEXT NOT NULL,
  title         TEXT NOT NULL,
  body          TEXT NOT NULL DEFAULT '',
  rule_key      TEXT,
  created_at    TEXT NOT NULL,
  read_at       TEXT
);
CREATE INDEX ix_notification_user ON notification(user_id, created_at);

-- M11 缓存失效（cache_epoch）+ 指标缓存
CREATE TABLE cache_epoch (
  key           TEXT PRIMARY KEY,
  epoch         INTEGER NOT NULL DEFAULT 0,
  updated_at    TEXT NOT NULL
);

CREATE TABLE metric_cache (
  key           TEXT PRIMARY KEY,
  value_json    TEXT NOT NULL,
  computed_at   TEXT NOT NULL,
  epoch_at_compute INTEGER NOT NULL
);

-- 汇率（手工维护；M-03/M-07 折算）
CREATE TABLE fx_rate (
  id            TEXT PRIMARY KEY,
  base          TEXT NOT NULL,
  quote         TEXT NOT NULL,
  rate_date     TEXT NOT NULL,
  rate_micro    INTEGER NOT NULL,
  created_at    TEXT NOT NULL
);
CREATE UNIQUE INDEX ux_fx_rate ON fx_rate(base, quote, rate_date);

-- 设置（阈值/免打扰/阶段权重等）
CREATE TABLE settings (
  key           TEXT PRIMARY KEY,
  value         TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);

-- 后台作业（BR-10 N>200、导入提交）
CREATE TABLE background_job (
  id            TEXT PRIMARY KEY,
  kind          TEXT NOT NULL,
  total         INTEGER NOT NULL DEFAULT 0,
  processed     INTEGER NOT NULL DEFAULT 0,
  failed        INTEGER NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','done','failed')),
  errors_json   TEXT,
  actor_id      TEXT NOT NULL,
  created_at    TEXT NOT NULL,
  finished_at   TEXT
);

-- 附件大小跟踪（容量上限 200GB）
CREATE TABLE storage_usage (
  key           TEXT PRIMARY KEY,
  bytes         INTEGER NOT NULL DEFAULT 0
);
INSERT INTO storage_usage(key, bytes) VALUES ('blob_total', 0);

PRAGMA user_version = 1;
