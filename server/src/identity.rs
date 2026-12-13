//! S9.A3 身份同步 HTTP 应用层：`GET /sync/identity` 的只读投影与权限 epoch。
//!
//! 身份实体（user/team/role）由 server 权威写入；桌面 push 在 `core::sync::push_one`
//! 入口以 `E_IDENTITY_SERVER_AUTHORITY` 拒绝。本模块只做下行：数据源 `change_log`，
//! 投影白名单在 `crm_core::sync::identity_projection`，绝不含口令/令牌/锁定字段。

use crm_core::foundation::{Id, Result};
use crm_core::store::{self, Db};
use serde_json::Value;

/// 全局身份 epoch 键。
pub const IDENTITY_GLOBAL_KEY: &str = "identity:global";

/// 权限 epoch：`identity:user:<id>` 优先，缺省（0）回退 `identity:global`。
pub fn identity_epoch_for(conn: &rusqlite::Connection, user_id: &Id) -> Result<i64> {
    let per_user = store::cache_epoch(conn, &format!("identity:user:{}", user_id.as_str()))?;
    if per_user > 0 {
        Ok(per_user)
    } else {
        store::cache_epoch(conn, IDENTITY_GLOBAL_KEY)
    }
}

/// `{seq, epoch, identity_epoch, roles, teams, users}`；`epoch` 与 `identity_epoch` 同值。
pub fn identity_page(db: &Db, since: i64) -> Result<Value> {
    let page = crm_core::sync::identity_pull(db.conn(), since)?;
    Ok(serde_json::to_value(page)?)
}
