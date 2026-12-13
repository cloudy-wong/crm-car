use crate::foundation::{AppError, Id, Result};
use crate::models::*;
use serde::Serialize;
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------------------
// 角色 × 模块矩阵（原件 §5）
// ---------------------------------------------------------------------------

/// `module` 取值 "M1".."M12"；`op` ∈ {C,R,U,D,X,B,F}。
pub fn role_can(role: RoleCode, module: &str, op: char) -> bool {
    let ops: &str = match (role, module) {
        (_, "M1") | (_, "M2") => match role {
            RoleCode::Admin | RoleCode::Director | RoleCode::Manager => "CRUDXB",
            RoleCode::Rep => "CRUX",
            RoleCode::Viewer => "R",
        },
        (RoleCode::Admin, "M3") => "CRUDXBF",
        (RoleCode::Director, "M3") => "CRUDXB",
        (RoleCode::Manager, "M3") => "CRUX",
        (RoleCode::Rep, "M3") => "CRUX",
        (RoleCode::Viewer, "M3") => "R",
        (RoleCode::Admin, "M4") | (RoleCode::Director, "M4") | (RoleCode::Manager, "M4") => {
            "CRUDXB"
        }
        (RoleCode::Rep, "M4") => "CRUD",
        (RoleCode::Viewer, "M4") => "R",
        (RoleCode::Admin, "M5") | (RoleCode::Director, "M5") => "CRUDXB",
        (RoleCode::Manager, "M5") => "CRUDB",
        (RoleCode::Rep, "M5") => "CRU",
        (RoleCode::Viewer, "M5") => "R",
        (RoleCode::Admin, "M6") | (RoleCode::Director, "M6") | (RoleCode::Manager, "M6") => {
            "CRUDXB"
        }
        (RoleCode::Rep, "M6") => "CRU",
        (RoleCode::Viewer, "M6") => "R",
        (RoleCode::Admin, "M7") => "CRUDF",
        (RoleCode::Director, "M7") | (RoleCode::Manager, "M7") => "R",
        (_, "M7") => "",
        (RoleCode::Admin, "M8") => "CRUDF",
        (RoleCode::Director, "M8") => "RF",
        (RoleCode::Manager, "M8") => "R",
        (_, "M8") => "",
        (RoleCode::Admin, "M9") | (RoleCode::Director, "M9") => "CRUXB",
        (RoleCode::Manager, "M9") => "CRUX",
        (RoleCode::Rep, "M9") => "CX",
        (RoleCode::Viewer, "M9") => "",
        (RoleCode::Admin, "M10") | (RoleCode::Director, "M10") => "RX",
        (RoleCode::Manager, "M10") | (RoleCode::Rep, "M10") => "R",
        (_, "M10") => "",
        (RoleCode::Admin, "M11") | (RoleCode::Director, "M11") | (RoleCode::Manager, "M11") => "RX",
        (RoleCode::Rep, "M11") | (RoleCode::Viewer, "M11") => "R",
        (RoleCode::Admin, "M12") => "CRUDF",
        (RoleCode::Director, "M12") => "R",
        _ => "",
    };
    ops.contains(op)
}

// ---------------------------------------------------------------------------
// 数据范围与转交
// ---------------------------------------------------------------------------

/// 记录级数据范围：team_tree 用 team.path 前缀判断；self 看 owner。
pub fn scope_allows(actor: &Actor, owner_id: &Id, record_team_path: &str) -> bool {
    match actor.scope {
        Scope::All => true,
        Scope::SelfOnly => owner_id == &actor.user_id,
        Scope::Team => record_team_path == actor.team_path,
        Scope::TeamTree => record_team_path.starts_with(&actor.team_path),
    }
}

/// 转交条件（R-007）：
/// - 目标用户必须 active；
/// - 同团队转交：允许（仍受模块 U 权限与数据范围约束）；
/// - 跨团队：仅 director/admin，或 scope=team_tree 且目标团队在自己子树内。
pub const E_OWNER_INACTIVE: &str = "E_OWNER_INACTIVE";
pub const E_OWNER_DENIED: &str = "E_OWNER_DENIED";
pub const E_OWNER_SCOPE: &str = "E_OWNER_SCOPE";

/// 转交类错误的业务码（放在 `details.reason`，与 A1 的 `E_LAST_ADMIN` 同口径）。
pub fn owner_reason(err: &AppError) -> Option<&'static str> {
    let raw = err.details.as_ref()?.get("reason")?.as_str()?;
    match raw {
        E_OWNER_INACTIVE => Some(E_OWNER_INACTIVE),
        E_OWNER_DENIED => Some(E_OWNER_DENIED),
        E_OWNER_SCOPE => Some(E_OWNER_SCOPE),
        _ => None,
    }
}

/// 带业务码的转交拒绝：HTTP 侧同时给出可读 message，推送侧只保留业务码。
pub fn owner_error(
    code: &'static str,
    status: crate::foundation::ErrorCode,
    message: &str,
) -> AppError {
    AppError::new(status, message).with_details(json!({ "reason": code }))
}

pub fn validate_transfer(actor: &Actor, target_active: bool, target_team_path: &str) -> Result<()> {
    if !target_active {
        return Err(owner_error(
            E_OWNER_INACTIVE,
            crate::foundation::ErrorCode::Validation,
            "目标用户不是 active 状态，禁止转交",
        ));
    }
    if target_team_path == actor.team_path {
        return Ok(());
    }
    if actor.is_director_or_admin() {
        return Ok(());
    }
    if actor.scope == Scope::TeamTree && target_team_path.starts_with(&actor.team_path) {
        return Ok(());
    }
    Err(owner_error(
        E_OWNER_DENIED,
        crate::foundation::ErrorCode::Denied,
        "跨团队转交仅 director/admin，或目标在本人 team_tree 内",
    ))
}

/// 转交连带：客户存在未终结商机时，需显式决定是否连带。
pub fn transfer_needs_opportunity_decision(open_opportunities: i64) -> bool {
    open_opportunities > 0
}

// ---------------------------------------------------------------------------
// 字段级可见性与掩码
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    AccountTaxNo,
    ContactMobile,
    OpportunityAmount,
    ContractAmount,
    AccountInternalNote,
    InternalAttachment,
}

pub fn can_view_field(actor: &Actor, field: Field) -> bool {
    match field {
        Field::AccountTaxNo => actor.role != RoleCode::Viewer,
        Field::ContactMobile => actor.role != RoleCode::Viewer,
        Field::OpportunityAmount => actor.role != RoleCode::Viewer,
        Field::ContractAmount => !matches!(actor.role, RoleCode::Rep | RoleCode::Viewer),
        Field::AccountInternalNote => !matches!(actor.role, RoleCode::Rep | RoleCode::Viewer),
        Field::InternalAttachment => !matches!(actor.role, RoleCode::Rep | RoleCode::Viewer),
    }
}

pub fn mask_tail4(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 4 {
        return "********".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("********{tail}")
}

/// 服务端裁剪：返回给客户端之前把不可见字段移除，把部分可见字段掩码。
/// `record_team_path` 用于判断 rep 是否本人负责（手机号全码条件）。
pub fn mask_entity_json(
    entity: &str,
    mut value: Value,
    actor: &Actor,
    owner_id: &Id,
    record_team_path: &str,
) -> Value {
    let is_owner = owner_id == &actor.user_id;
    let in_scope = scope_allows(actor, owner_id, record_team_path);
    let obj = match value.as_object_mut() {
        Some(o) => o,
        None => return value,
    };
    let mut masked: Vec<String> = Vec::new();
    let mut hidden: Vec<String> = Vec::new();

    match entity {
        "account" => {
            if local_field_mode(
                actor,
                "account",
                Field::AccountInternalNote,
                is_owner,
                in_scope,
            ) == FieldMode::Hidden
            {
                obj.remove("internal_note");
                hidden.push("internal_note".into());
            }
            if let Some(tax) = obj.get("tax_no").and_then(|v| v.as_str()) {
                match local_field_mode(actor, "account", Field::AccountTaxNo, is_owner, in_scope) {
                    FieldMode::Masked => {
                        obj.insert("tax_no".into(), json!("********"));
                        masked.push("tax_no".into());
                    }
                    FieldMode::Tail4 => {
                        obj.insert("tax_no".into(), json!(mask_tail4(tax)));
                        masked.push("tax_no".into());
                    }
                    _ => {}
                }
            }
        }
        "contact" => {
            if let Some(mobile) = obj.get("mobile").and_then(|v| v.as_str()) {
                match local_field_mode(actor, "contact", Field::ContactMobile, is_owner, in_scope) {
                    FieldMode::Tail4 => {
                        obj.insert("mobile".into(), json!(mask_tail4(mobile)));
                        masked.push("mobile".into());
                    }
                    FieldMode::Masked => {
                        obj.insert("mobile".into(), json!("********"));
                        masked.push("mobile".into());
                    }
                    _ => {}
                }
            }
        }
        "opportunity" => {
            if local_field_mode(
                actor,
                "opportunity",
                Field::OpportunityAmount,
                is_owner,
                in_scope,
            ) == FieldMode::Hidden
            {
                obj.remove("amount_cents");
                obj.remove("currency");
                hidden.push("amount".into());
            }
        }
        "contract" => {
            if local_field_mode(actor, "contract", Field::ContractAmount, is_owner, in_scope)
                == FieldMode::Hidden
            {
                obj.remove("amount_cents");
                obj.remove("currency");
                hidden.push("amount".into());
            }
        }
        _ => {}
    }
    if !masked.is_empty() {
        obj.insert("_masked".into(), json!(masked));
    }
    if !hidden.is_empty() {
        obj.insert("_hidden".into(), json!(hidden));
    }
    value
}

/// 写路径上「完全不可见」的字段：命中即静默忽略，并另记 `audit(result=denied)`。
/// 与 `mask_entity_json` 的移除口径一致；「部分掩码」（如 rep 看税号尾 4 位）不在此列，
/// 因为写入完整新值是合法操作。`owner_id` 用于 rep 看他人商机金额时的隐藏判定。
pub fn hidden_write_fields(entity: &str, actor: &Actor, owner_id: &Id) -> &'static [&'static str] {
    match entity {
        "account" if !can_view_field(actor, Field::AccountInternalNote) => &["internal_note"],
        "opportunity"
            if !can_view_field(actor, Field::OpportunityAmount)
                || (actor.role == RoleCode::Rep && owner_id != &actor.user_id) =>
        {
            &["amount_cents", "currency"]
        }
        "contract" if !can_view_field(actor, Field::ContractAmount) => {
            &["amount_cents", "currency"]
        }
        _ => &[],
    }
}

// ---------------------------------------------------------------------------
// S9.A5 权限快照与本地预判
//
// `/auth/me`、桌面能力位与 Web 提示共用这一份口径；server 仍是最终裁决。
// 只复用既有规则，不改变 §3.5 实测的掩码语义。
// ---------------------------------------------------------------------------

/// 角色 × 模块矩阵的模块顺序（指纹覆盖全部 12 模块）。
const PERMISSION_MODULES: [&str; 12] = [
    "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "M10", "M11", "M12",
];
/// 角色 × 模块矩阵的操作顺序（与 `role_can` 的入参一致）。
const PERMISSION_OPS: [char; 7] = ['C', 'R', 'U', 'D', 'X', 'B', 'F'];

/// 字段读口径判定结果；与 `mask_entity_json` 一一对应，不新增语义。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldMode {
    /// 返回完整值。
    Full,
    /// 尾 4 位（`********1234`）。
    Tail4,
    /// 全掩码（`********`）。
    Masked,
    /// 不返回该字段（本地也不缓存）。
    Hidden,
}

impl FieldMode {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldMode::Full => "full",
            FieldMode::Tail4 => "tail4",
            FieldMode::Masked => "masked",
            FieldMode::Hidden => "hidden",
        }
    }
}

/// 角色模块矩阵的稳定指纹。角色能力变则哈希变，客户端据此判断快照是否过期。
pub fn modules_fingerprint(role: RoleCode) -> String {
    let mut modules = Map::new();
    for module in PERMISSION_MODULES {
        let ops: String = PERMISSION_OPS
            .iter()
            .filter(|op| role_can(role, module, **op))
            .collect();
        modules.insert(module.to_string(), json!(ops));
    }
    crate::foundation::sha256_hex(
        crate::foundation::canonical_json(&Value::Object(modules)).as_bytes(),
    )
}

/// 本地判定函数：与 server `mask_entity_json` 用同一张规则表。
///
/// - `is_owner`：记录的 `owner_id == actor.user_id`；
/// - `in_scope`：`scope_allows` 的结果；
/// - 合同金额对 rep/viewer 一律隐藏（即使本人负责），与 server 口径一致。
pub fn local_field_mode(
    actor: &Actor,
    entity: &str,
    field: Field,
    is_owner: bool,
    in_scope: bool,
) -> FieldMode {
    match (entity, field) {
        ("account", Field::AccountTaxNo) => match actor.role {
            RoleCode::Viewer => FieldMode::Masked,
            RoleCode::Rep => FieldMode::Tail4,
            _ => FieldMode::Full,
        },
        ("contact", Field::ContactMobile) => {
            if actor.role == RoleCode::Viewer
                || (actor.role == RoleCode::Rep && !(is_owner && in_scope))
            {
                FieldMode::Tail4
            } else {
                FieldMode::Full
            }
        }
        ("opportunity", Field::OpportunityAmount) => {
            if actor.role == RoleCode::Viewer || (actor.role == RoleCode::Rep && !is_owner) {
                FieldMode::Hidden
            } else {
                FieldMode::Full
            }
        }
        ("contract", Field::ContractAmount) => {
            if matches!(actor.role, RoleCode::Rep | RoleCode::Viewer) {
                FieldMode::Hidden
            } else {
                FieldMode::Full
            }
        }
        (_, Field::AccountInternalNote) | (_, Field::InternalAttachment) => {
            if matches!(actor.role, RoleCode::Rep | RoleCode::Viewer) {
                FieldMode::Hidden
            } else {
                FieldMode::Full
            }
        }
        _ => FieldMode::Full,
    }
}

/// `/auth/me.permissions.fields`：按角色给出基线能力位（不含记录级 owner 例外）。
///
/// 取值：
/// - `full` / `tail4` / `masked` / `hidden`；
/// - `owner_full_otherwise_tail4`：本人负责且在 scope 内时全码，否则尾 4 位；
/// - `owner_full_otherwise_hidden`：本人负责时全码，否则不返回。
/// 记录级 owner 例外由 `local_field_mode` 结合 `is_owner/in_scope` 判定。
pub fn field_permissions(actor: &Actor) -> Value {
    let tax_no = match actor.role {
        RoleCode::Viewer => "masked",
        RoleCode::Rep => "tail4",
        _ => "full",
    };
    let mobile = match actor.role {
        RoleCode::Viewer => "tail4",
        RoleCode::Rep => "owner_full_otherwise_tail4",
        _ => "full",
    };
    let amount = match actor.role {
        RoleCode::Viewer => "hidden",
        RoleCode::Rep => "owner_full_otherwise_hidden",
        _ => "full",
    };
    let restricted = matches!(actor.role, RoleCode::Rep | RoleCode::Viewer);
    json!({
        "tax_no": tax_no,
        "mobile": mobile,
        "amount": amount,
        "internal_note": if restricted { "hidden" } else { "full" },
        "internal_attachment": if restricted { "hidden" } else { "full" },
    })
}

/// `/auth/me.permissions`：模块矩阵指纹 + 字段能力位。
pub fn permissions_block(actor: &Actor) -> Value {
    json!({
        "modules_hash": modules_fingerprint(actor.role),
        "fields": field_permissions(actor),
    })
}

/// `/auth/me` 的统一权限快照。两个 epoch 同值（A3 的 max(permission, identity:global)）。
#[derive(Clone, Debug, Serialize)]
pub struct PermissionSnapshot {
    pub role: String,
    pub scope: String,
    pub permissions_epoch: i64,
    pub identity_epoch: i64,
    pub permissions: Value,
}

pub fn permission_snapshot(actor: &Actor, epoch: i64) -> PermissionSnapshot {
    PermissionSnapshot {
        role: actor.role.as_str().to_string(),
        scope: actor.scope.as_str().to_string(),
        permissions_epoch: epoch,
        identity_epoch: epoch,
        permissions: permissions_block(actor),
    }
}

/// 离线写前的本地预判：角色模块权限 + 数据范围。
///
/// 预判拒绝时调用方只提示、不入队；server 仍会重新裁决。
pub fn precheck_write(
    actor: &Actor,
    module: &str,
    op: char,
    owner_id: &Id,
    record_team_path: &str,
) -> Result<()> {
    if !role_can(actor.role, module, op) {
        return Err(AppError::denied(format!(
            "角色 {} 无 {} 模块 {} 权限",
            actor.role.as_str(),
            module,
            op
        )));
    }
    if !scope_allows(actor, owner_id, record_team_path) {
        return Err(AppError::denied("记录不在当前用户数据范围内"));
    }
    Ok(())
}

/// 布尔形式的本地预判，供 UI 直接控制按钮可用性。
pub fn precheck_allows(
    actor: &Actor,
    module: &str,
    op: char,
    owner_id: &Id,
    record_team_path: &str,
) -> bool {
    precheck_write(actor, module, op, owner_id, record_team_path).is_ok()
}

// ---------------------------------------------------------------------------
// 名称归一化与相似度（BR-01）
// ---------------------------------------------------------------------------

pub fn normalize_name(raw: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut s: String = raw.nfkc().collect::<String>().to_lowercase();
    s = s
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '（' | '）' | '(' | ')' | '·' | '-' | '_' | '.' | ',' | '，' | '。'
                )
        })
        .collect();
    for suffix in [
        "股份有限公司",
        "有限责任公司",
        "有限公司",
        "集团有限公司",
        "集团",
        "公司",
    ] {
        if s.len() > suffix.len() && s.ends_with(suffix) {
            s.truncate(s.len() - suffix.len());
            break;
        }
    }
    s
}

pub fn normalize_domain(raw: &str) -> String {
    let mut s = raw.trim().to_lowercase();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    if let Some(rest) = s.strip_prefix("www.") {
        s = rest.to_string();
    }
    s.split('/').next().unwrap_or("").to_string()
}

pub fn normalize_tax_no(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

pub fn normalize_phone(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

pub fn name_similarity(a: &str, b: &str) -> f64 {
    let na = normalize_name(a);
    let nb = normalize_name(b);
    if na.is_empty() && nb.is_empty() {
        return 1.0;
    }
    let max = na.chars().count().max(nb.chars().count()) as f64;
    if max == 0.0 {
        return 1.0;
    }
    1.0 - (levenshtein(&na, &nb) as f64 / max)
}

#[derive(Clone, Debug, Default)]
pub struct DedupeInput {
    pub norm_name: String,
    pub domain: Option<String>,
    pub tax_no: Option<String>,
    pub phone: Option<String>,
    pub name: String,
}

pub fn dedupe_input(
    name: &str,
    domain: Option<&str>,
    tax_no: Option<&str>,
    phone: Option<&str>,
) -> DedupeInput {
    DedupeInput {
        norm_name: normalize_name(name),
        domain: domain.map(normalize_domain).filter(|s| !s.is_empty()),
        tax_no: tax_no.map(normalize_tax_no).filter(|s| !s.is_empty()),
        phone: phone.map(normalize_phone).filter(|s| !s.is_empty()),
        name: name.to_string(),
    }
}

/// 对一个已存在客户计算命中键；返回命中键列表（空表示不重复）。
pub fn dedupe_hit_keys(
    input: &DedupeInput,
    existing_name: &str,
    existing_norm: &str,
    existing_domain: Option<&str>,
    existing_tax: Option<&str>,
    existing_phone: Option<&str>,
) -> Vec<String> {
    let mut hits = Vec::new();
    if !input.norm_name.is_empty() && input.norm_name == existing_norm {
        hits.push("norm_name".to_string());
    }
    if let (Some(a), Some(b)) = (&input.domain, existing_domain) {
        if !a.is_empty() && normalize_domain(b) == *a {
            hits.push("domain".to_string());
        }
    }
    if let (Some(a), Some(b)) = (&input.tax_no, existing_tax) {
        if !a.is_empty() && normalize_tax_no(b) == *a {
            hits.push("tax_no".to_string());
        }
    }
    if let (Some(a), Some(b)) = (&input.phone, existing_phone) {
        if !a.is_empty()
            && normalize_phone(b) == *a
            && name_similarity(&input.name, existing_name) >= 0.85
        {
            hits.push("phone+similarity".to_string());
        }
    }
    hits
}

// ---------------------------------------------------------------------------
// 客户层级
// ---------------------------------------------------------------------------

pub fn validate_parent_depth(parent_depth: i32) -> Result<i32> {
    let depth = parent_depth + 1;
    if depth > 5 {
        return Err(AppError::validation("客户层级深度不得超过 5 层"));
    }
    Ok(depth)
}

/// 子树移动：节点本身到新深度后，其最深后代也必须仍 ≤5 层。
///
/// `current_node_depth` 是移动前节点自身的 depth，`deepest_descendant_depth`
/// 是移动前子树（含自身）中最深的 depth；两者之差即子树高度。
pub fn validate_subtree_depth(
    new_node_depth: i32,
    current_node_depth: i32,
    deepest_descendant_depth: i32,
) -> Result<()> {
    let height = deepest_descendant_depth
        .saturating_sub(current_node_depth)
        .max(0);
    let new_deepest = new_node_depth + height;
    if new_deepest > 5 {
        return Err(AppError::validation(format!(
            "客户层级深度不得超过 5 层：移动后子树最深为第 {new_deepest} 层"
        )));
    }
    Ok(())
}

/// 环检测：把 parent 链拉平成 id 列表（从 parent 往根），若包含 child 即环。
pub fn ensure_no_cycle(child: &Id, ancestor_chain: &[String]) -> Result<()> {
    if ancestor_chain.iter().any(|id| id == child.as_str()) {
        return Err(AppError::validation(
            "父级不能指向自身或自己的后代（禁止环）",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 状态机 A：客户
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct AccountGuard {
    pub has_effective_contract: bool,
    pub has_open_opportunity: bool,
    pub loss_reason: Option<String>,
    pub churn_reason: Option<String>,
    pub reason: Option<String>,
    pub has_revive_task: bool,
}

pub fn validate_account_transition(
    from: AccountStatus,
    to: AccountStatus,
    guard: &AccountGuard,
) -> Result<()> {
    if from == to {
        return Err(AppError::validation("客户状态未变化"));
    }
    if to == AccountStatus::Merged {
        return Err(AppError::validation(
            "merged 只能由合并操作产生，不允许直接迁移",
        ));
    }
    match from {
        AccountStatus::Merged => return Err(AppError::denied("merged 客户只读，不可再迁移")),
        AccountStatus::Lead => match to {
            AccountStatus::Active => {}
            AccountStatus::Churned => {
                if guard.loss_reason.as_deref().unwrap_or("").trim().is_empty() {
                    return Err(AppError::validation("线索转流失必须填写 loss_reason"));
                }
            }
            AccountStatus::Customer => {
                return Err(AppError::validation(
                    "线索不能直接转为成交客户（须先 active 且有 effective 合同）",
                ))
            }
            AccountStatus::Dormant => return Err(AppError::validation("线索不能直接转沉睡")),
            _ => return Err(AppError::validation("非法客户状态迁移")),
        },
        AccountStatus::Active => match to {
            AccountStatus::Customer => {
                if !guard.has_effective_contract {
                    return Err(AppError::validation(
                        "转为成交客户需要存在 effective 及以上合同（BR-05）",
                    ));
                }
            }
            AccountStatus::Dormant => {}
            AccountStatus::Churned => {
                if guard
                    .churn_reason
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
                {
                    return Err(AppError::validation("转为流失必须填写 churn_reason"));
                }
            }
            AccountStatus::Lead => return Err(AppError::validation("不允许回退到线索")),
            _ => {}
        },
        AccountStatus::Customer => match to {
            AccountStatus::Dormant | AccountStatus::Active => {}
            AccountStatus::Churned => {
                if guard
                    .churn_reason
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
                {
                    return Err(AppError::validation("成交客户转流失必须填写 churn_reason"));
                }
            }
            AccountStatus::Lead => return Err(AppError::validation("不允许回退到线索")),
            _ => {}
        },
        AccountStatus::Dormant => match to {
            AccountStatus::Active => {
                if guard.reason.as_deref().unwrap_or("").trim().is_empty() {
                    return Err(AppError::validation("沉睡客户唤醒必须填写 reason"));
                }
            }
            AccountStatus::Churned => {
                if guard
                    .churn_reason
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
                {
                    return Err(AppError::validation("转为流失必须填写 churn_reason"));
                }
            }
            AccountStatus::Customer => return Err(AppError::validation("沉睡客户不能直接转成交")),
            _ => {}
        },
        AccountStatus::Churned => match to {
            AccountStatus::Active => {
                if guard.reason.as_deref().unwrap_or("").trim().is_empty() {
                    return Err(AppError::validation("流失客户复活必须填写 reason"));
                }
                if !guard.has_revive_task {
                    return Err(AppError::validation(
                        "流失客户复活必须先生成「复活确认」任务",
                    ));
                }
            }
            _ => return Err(AppError::validation("流失客户只能复活为 active")),
        },
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 状态机 B：商机
// ---------------------------------------------------------------------------

pub fn stage_rank(stage: OppStage) -> i32 {
    match stage {
        OppStage::S0 => 0,
        OppStage::S1 => 1,
        OppStage::S2 => 2,
        OppStage::S3 => 3,
        OppStage::W => 4,
        OppStage::L => 5,
    }
}

pub fn stage_weight(stage: OppStage) -> i32 {
    match stage {
        OppStage::S0 => 10,
        OppStage::S1 => 25,
        OppStage::S2 => 50,
        OppStage::S3 => 75,
        OppStage::W => 100,
        OppStage::L => 0,
    }
}

pub fn is_terminal_opp(stage: OppStage) -> bool {
    matches!(stage, OppStage::W | OppStage::L)
}

#[derive(Clone, Debug, Default)]
pub struct OppGuard {
    pub amount_cents: i64,
    pub expected_close_date: Option<String>,
    pub win_loss_reason: Option<String>,
    pub reason: Option<String>,
    pub actual_close_date: Option<String>,
    pub admin_waive_amount: bool,
}

pub fn validate_opportunity_transition(
    from: OppStage,
    to: OppStage,
    guard: &OppGuard,
) -> Result<()> {
    if from == to {
        return Err(AppError::validation("商机阶段未变化"));
    }
    let allowed = match (from, to) {
        (OppStage::S0, OppStage::S1 | OppStage::S2 | OppStage::S3 | OppStage::L) => true,
        (OppStage::S1, OppStage::S0 | OppStage::S2 | OppStage::S3 | OppStage::W | OppStage::L) => {
            true
        }
        (OppStage::S2, OppStage::S0 | OppStage::S1 | OppStage::S3 | OppStage::W | OppStage::L) => {
            true
        }
        (OppStage::S3, OppStage::S0 | OppStage::S1 | OppStage::S2 | OppStage::W | OppStage::L) => {
            true
        }
        // W/L 的撤销由单独的 undo_win 用例处理（管理员 + 24h）
        _ => false,
    };
    if !allowed {
        return Err(AppError::validation(format!(
            "非法商机阶段迁移：{} → {}",
            from.as_str(),
            to.as_str()
        )));
    }

    // 跨级后退 / 跨级前进需要 reason
    let rank_from = stage_rank(from);
    let rank_to = stage_rank(to);
    let backward = rank_to < rank_from && !is_terminal_opp(to);
    let skip_forward = rank_to > rank_from + 1 && !is_terminal_opp(to);
    if backward && guard.reason.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::validation("商机后退必须填写 reason"));
    }
    if skip_forward && guard.reason.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::validation("商机跳级前进必须填写 reason"));
    }
    if backward && guard.actual_close_date.is_some() {
        return Err(AppError::validation("商机后退必须清空 actual_close_date"));
    }

    match to {
        OppStage::W => {
            if guard.amount_cents <= 0 && !guard.admin_waive_amount {
                return Err(AppError::validation(
                    "赢单要求 amount>0（管理员豁免需 reason）",
                ));
            }
            if guard
                .expected_close_date
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                return Err(AppError::validation("赢单要求 expected_close_date 非空"));
            }
        }
        OppStage::L => {
            if guard
                .win_loss_reason
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                return Err(AppError::validation("输单必须填写 win_loss_reason"));
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn validate_win_undo(actor_is_admin: bool, within_24h: bool) -> Result<()> {
    if !actor_is_admin {
        return Err(AppError::denied("撤销赢单仅管理员可执行"));
    }
    if !within_24h {
        return Err(AppError::validation("撤销赢单仅限距变更 24 小时内"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 状态机 C：合同 / D：任务
// ---------------------------------------------------------------------------

pub fn validate_contract_transition(
    from: ContractStatus,
    to: ContractStatus,
    terminate_reason: Option<&str>,
) -> Result<()> {
    if from == to {
        return Err(AppError::validation("合同状态未变化"));
    }
    let allowed = matches!(
        (from, to),
        (ContractStatus::Draft, ContractStatus::PendingApproval)
            | (
                ContractStatus::PendingApproval,
                ContractStatus::Draft | ContractStatus::Effective
            )
            | (
                ContractStatus::Effective,
                ContractStatus::Performing | ContractStatus::Completed | ContractStatus::Terminated
            )
            | (
                ContractStatus::Performing,
                ContractStatus::Completed | ContractStatus::Terminated
            )
    );
    if !allowed {
        return Err(AppError::validation(format!(
            "非法合同状态迁移：{} → {}",
            from.as_str(),
            to.as_str()
        )));
    }
    if to == ContractStatus::Terminated {
        if terminate_reason.as_deref().unwrap_or("").trim().is_empty() {
            return Err(AppError::validation("终止合同必须填写 terminate_reason"));
        }
        if !matches!(from, ContractStatus::Effective | ContractStatus::Performing) {
            return Err(AppError::validation(
                "terminated 仅可自 effective/performing 进入",
            ));
        }
    }
    Ok(())
}

pub fn validate_task_transition(
    from: TaskStatus,
    to: TaskStatus,
    actor_is_owner: bool,
    within_24h: bool,
) -> Result<()> {
    if from == to {
        return Err(AppError::validation("任务状态未变化"));
    }
    match (from, to) {
        (TaskStatus::Open, TaskStatus::Done | TaskStatus::Cancelled | TaskStatus::Expired) => {
            Ok(())
        }
        (TaskStatus::Done, TaskStatus::Open) => {
            if !actor_is_owner {
                return Err(AppError::denied("done 撤销回 open 仅限本人"));
            }
            if !within_24h {
                return Err(AppError::validation("done 撤销回 open 仅限 24 小时内"));
            }
            Ok(())
        }
        _ => Err(AppError::validation(format!(
            "非法任务状态迁移：{} → {}",
            from.as_str(),
            to.as_str()
        ))),
    }
}

// ---------------------------------------------------------------------------
// 校验：字段与业务不变量
// ---------------------------------------------------------------------------

pub fn validate_account_fields(name: &str, tax_no: Option<&str>) -> Result<()> {
    let chars = name.chars().count();
    if !(2..=200).contains(&chars) {
        return Err(AppError::validation("客户名称长度必须 2–200"));
    }
    if let Some(t) = tax_no {
        let t = t.trim();
        if !t.is_empty() {
            let ok = (15..=20).contains(&t.chars().count())
                && t.chars().all(|c| c.is_ascii_alphanumeric());
            if !ok {
                return Err(AppError::validation("税号必须 15–20 位字母数字"));
            }
        }
    }
    Ok(())
}

pub fn validate_opportunity_fields(
    amount_cents: i64,
    probability: Option<i32>,
    expected_close_date: Option<&str>,
) -> Result<()> {
    if amount_cents < 0 {
        return Err(AppError::validation("商机金额不得为负"));
    }
    if let Some(p) = probability {
        if !(0..=100).contains(&p) {
            return Err(AppError::validation("probability 必须 0–100"));
        }
    }
    if let Some(d) = expected_close_date {
        crate::foundation::parse_date(d)?;
    }
    Ok(())
}

pub fn validate_sign_date(sign_date: &str, today_iso: &str) -> Result<()> {
    let sign = crate::foundation::parse_date(sign_date)?;
    let today = crate::foundation::parse_date(today_iso)?;
    let limit = today + chrono::Duration::days(366);
    if sign > limit {
        return Err(AppError::validation("sign_date 不得晚于 today+1 年"));
    }
    Ok(())
}

pub fn validate_contract_total(amount_cents: i64, lines: &[ContractLineInput]) -> Result<i64> {
    if lines.is_empty() {
        return Err(AppError::validation("合同至少需要 1 条明细行"));
    }
    let total: i64 = lines.iter().map(|l| l.amount_cents()).sum();
    let diff = (total - amount_cents).abs();
    if diff > 1 {
        return Err(AppError::validation(format!(
            "明细行合计 {} 与合同金额 {} 相差超过 0.01，禁止保存",
            total, amount_cents
        )));
    }
    Ok(total)
}

pub fn validate_custom_value(def: &CustomFieldDef, raw: &Value) -> Result<CustomValue> {
    if raw.is_null() {
        if def.required {
            return Err(AppError::validation(format!(
                "自定义字段 {} 必填",
                def.field_key
            )));
        }
        return Ok(CustomValue::Empty);
    }
    match def.data_type {
        CustomDataType::Text | CustomDataType::Multiline => {
            let s = raw
                .as_str()
                .ok_or_else(|| AppError::validation("自定义文本字段需要字符串"))?;
            if let Some(max) = def.max_len {
                if s.chars().count() > max as usize {
                    return Err(AppError::validation(format!(
                        "自定义字段 {} 超过长度 {}",
                        def.field_key, max
                    )));
                }
            }
            if def.data_type == CustomDataType::Text && s.contains('\n') {
                return Err(AppError::validation("text 类型不接受换行"));
            }
            Ok(CustomValue::Text(s.to_string()))
        }
        CustomDataType::Number => {
            let s = raw
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| raw.as_i64().map(|v| v.to_string()))
                .ok_or_else(|| AppError::validation("number 类型需要整数"))?;
            let n: i64 = s
                .parse()
                .map_err(|_| AppError::validation("number 类型需要整数"))?;
            Ok(CustomValue::Num(n))
        }
        CustomDataType::Url => {
            let s = raw
                .as_str()
                .ok_or_else(|| AppError::validation("url 类型需要字符串"))?;
            if !(s.starts_with("https://") || s.starts_with("http://")) {
                return Err(AppError::validation(
                    "url 类型必须以 http:// 或 https:// 开头",
                ));
            }
            Ok(CustomValue::Text(s.to_string()))
        }
        CustomDataType::Percent => {
            let s = raw
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| raw.as_f64().map(|v| format!("{v:.2}")))
                .ok_or_else(|| AppError::validation("percent 类型需要数字"))?;
            let money = crate::foundation::Money::parse(&s, crate::foundation::Currency::CNY)?;
            if !(0..=10000).contains(&money.cents) {
                return Err(AppError::validation("percent 必须在 0–100 之间"));
            }
            Ok(CustomValue::Num(money.cents))
        }
        CustomDataType::Decimal => {
            let s = raw
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| raw.as_f64().map(|v| format!("{v:.2}")))
                .ok_or_else(|| AppError::validation("decimal 类型需要数字"))?;
            let money = crate::foundation::Money::parse(&s, crate::foundation::Currency::CNY)?;
            Ok(CustomValue::Num(money.cents))
        }
        CustomDataType::Date | CustomDataType::Datetime => {
            let s = raw
                .as_str()
                .ok_or_else(|| AppError::validation("日期类型需要字符串"))?;
            if def.data_type == CustomDataType::Date {
                crate::foundation::parse_date(s)?;
            } else {
                crate::foundation::parse_iso(s)?;
            }
            Ok(CustomValue::Date(s.to_string()))
        }
        CustomDataType::Bool => {
            let b = raw
                .as_bool()
                .ok_or_else(|| AppError::validation("bool 类型需要布尔值"))?;
            Ok(CustomValue::Bool(b))
        }
        CustomDataType::Enum => {
            let s = raw
                .as_str()
                .ok_or_else(|| AppError::validation("enum 类型需要字符串"))?;
            let options = def.enum_options.as_deref().unwrap_or(&[]);
            if !options.iter().any(|o| o == s) {
                return Err(AppError::validation(format!("枚举值 {s} 不在可选范围内")));
            }
            Ok(CustomValue::Text(s.to_string()))
        }
        CustomDataType::RefUser | CustomDataType::RefAccount => {
            let s = raw
                .as_str()
                .ok_or_else(|| AppError::validation("引用类型需要 ULID 字符串"))?;
            Id::from_str_checked(s)?;
            Ok(CustomValue::Text(s.to_string()))
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CustomValue {
    Empty,
    Text(String),
    Num(i64),
    Date(String),
    Bool(bool),
}

pub fn validate_custom_filters(fields: &[(bool, String)], available: &[String]) -> Result<usize> {
    let count = fields.len();
    if count > 3 {
        return Err(
            AppError::validation("请减少自定义字段条件：单次最多 3 个自定义字段过滤")
                .with_details(json!({"available_fields": available, "max": 3, "used": count})),
        );
    }
    for (indexed, key) in fields {
        if !indexed {
            return Err(AppError::validation(format!(
                "自定义字段 {key} 未建索引，不能作为过滤条件"
            ))
            .with_details(json!({"available_fields": available, "field": key})));
        }
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// 自定义字段：12 种 data_type
// ---------------------------------------------------------------------------

pub fn all_custom_data_types() -> &'static [CustomDataType] {
    &[
        CustomDataType::Text,
        CustomDataType::Multiline,
        CustomDataType::Number,
        CustomDataType::Decimal,
        CustomDataType::Date,
        CustomDataType::Datetime,
        CustomDataType::Bool,
        CustomDataType::Enum,
        CustomDataType::Url,
        CustomDataType::Percent,
        CustomDataType::RefUser,
        CustomDataType::RefAccount,
    ]
}

pub fn custom_value_column(def: &CustomFieldDef, value: &CustomValue) -> Result<&'static str> {
    let col = match (&def.data_type, value) {
        (
            CustomDataType::Text
            | CustomDataType::Multiline
            | CustomDataType::Enum
            | CustomDataType::Url,
            CustomValue::Text(_),
        ) => "value_text",
        (CustomDataType::RefUser | CustomDataType::RefAccount, CustomValue::Text(_)) => {
            "value_text"
        }
        (
            CustomDataType::Number | CustomDataType::Decimal | CustomDataType::Percent,
            CustomValue::Num(_),
        ) => "value_num",
        (CustomDataType::Date | CustomDataType::Datetime, CustomValue::Date(_)) => "value_date",
        (CustomDataType::Bool, CustomValue::Bool(_)) => "value_bool",
        (_, CustomValue::Empty) => "value_text",
        _ => return Err(AppError::validation("值类型与字段 data_type 不匹配")),
    };
    Ok(col)
}

// ---------------------------------------------------------------------------
// BR-06 缺省值 / M-04 概率
// ---------------------------------------------------------------------------

pub fn default_probability(stage: OppStage, manual: Option<i32>) -> (i32, bool) {
    if let Some(p) = manual {
        if !(0..=100).contains(&p) {
            return (stage_weight(stage), true);
        }
        return (p, false);
    }
    (stage_weight(stage), false)
}

pub fn win_loss_reason_or_default(reason: Option<String>) -> String {
    match reason {
        Some(r) if !r.trim().is_empty() => r,
        _ => "未填写".to_string(),
    }
}

// ---------------------------------------------------------------------------
// 合并
// ---------------------------------------------------------------------------

pub fn merge_field_decision(
    target: &Map<String, Value>,
    source: &Map<String, Value>,
) -> (Map<String, Value>, Vec<Value>) {
    let mut merged = target.clone();
    let mut decisions = Vec::new();
    for (key, sv) in source {
        if key == "id" {
            continue;
        }
        let tv = target.get(key);
        let target_empty = tv
            .map(|v| v.is_null() || v.as_str() == Some(""))
            .unwrap_or(true);
        if target_empty && !sv.is_null() {
            merged.insert(key.clone(), sv.clone());
            decisions.push(json!({"field": key, "kept_from": "source", "discarded": null}));
        } else if tv != Some(sv) && !sv.is_null() && Some(sv) != tv {
            decisions.push(json!({"field": key, "kept_from": "target", "discarded": sv}));
        }
    }
    (merged, decisions)
}

pub fn merge_undo_allowed(now_iso: &str, undo_deadline: &str) -> Result<()> {
    let now = crate::foundation::parse_iso(now_iso)?;
    let deadline = crate::foundation::parse_iso(undo_deadline)?;
    if now > deadline {
        return Err(AppError::validation("合并已超过 7 天，不可撤销"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 视图
// ---------------------------------------------------------------------------

pub fn validate_view_scope(actor: &Actor, scope: ViewScope) -> Result<()> {
    if scope != ViewScope::Private
        && !matches!(
            actor.role,
            RoleCode::Admin | RoleCode::Director | RoleCode::Manager
        )
    {
        return Err(AppError::denied("共享视图仅 manager 及以上可建"));
    }
    Ok(())
}

pub fn view_columns_forbidden(columns: &[String], visible: &dyn Fn(&str) -> bool) -> Vec<String> {
    columns.iter().filter(|c| !visible(c)).cloned().collect()
}
