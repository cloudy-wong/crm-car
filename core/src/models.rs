use crate::foundation::{Currency, Id, Locale, Money};
use serde::{Deserialize, Serialize};

macro_rules! string_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            pub fn as_str(&self) -> &'static str {
                match self {
                    $( $name::$variant => $text, )+
                }
            }

            pub fn parse(raw: &str) -> crate::foundation::Result<Self> {
                match raw {
                    $( $text => Ok($name::$variant), )+
                    other => Err(crate::foundation::AppError::validation(format!(
                        "非法枚举值 {}：{}", stringify!($name), other
                    ))),
                }
            }

            pub fn all() -> &'static [&'static str] {
                &[ $( $text ),+ ]
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

string_enum!(RoleCode {
    Admin => "admin",
    Director => "director",
    Manager => "manager",
    Rep => "rep",
    Viewer => "viewer",
});

string_enum!(Scope {
    SelfOnly => "self",
    Team => "team",
    TeamTree => "team_tree",
    All => "all",
});

string_enum!(AccountStatus {
    Lead => "lead",
    Active => "active",
    Customer => "customer",
    Dormant => "dormant",
    Churned => "churned",
    Merged => "merged",
});

string_enum!(OppStage {
    S0 => "S0",
    S1 => "S1",
    S2 => "S2",
    S3 => "S3",
    W => "W",
    L => "L",
});

string_enum!(ContractStatus {
    Draft => "draft",
    PendingApproval => "pending_approval",
    Effective => "effective",
    Performing => "performing",
    Completed => "completed",
    Terminated => "terminated",
});

string_enum!(TaskStatus {
    Open => "open",
    Done => "done",
    Cancelled => "cancelled",
    Expired => "expired",
});

string_enum!(ContactStatus {
    Active => "active",
    Left => "left",
    Invalid => "invalid",
    Merged => "merged",
});

string_enum!(DecisionRole {
    DecisionMaker => "决策者",
    Influencer => "影响者",
    User => "使用者",
    Gatekeeper => "守门人",
    Unknown => "未知",
});

string_enum!(Industry {
    Manufacturing => "制造",
    IT => "信息技术",
    Wholesale => "批发零售",
    Construction => "建筑",
    Pharma => "医药",
    Finance => "金融",
    Education => "教育",
    Government => "政府",
    Other => "其他",
});

string_enum!(Scale {
    S1 => "1-50",
    S2 => "51-200",
    S3 => "201-1000",
    S4 => "1000+",
});

string_enum!(AccountSource {
    SelfBuilt => "自建",
    ExcelImport => "Excel导入",
    Referral => "转介绍",
    Exhibition => "展会",
    Website => "官网",
    Phone => "电话",
    Other => "其他",
});

string_enum!(Level {
    A => "A",
    B => "B",
    C => "C",
    D => "D",
});

string_enum!(ActivityType {
    Phone => "电话",
    Visit => "拜访",
    Email => "邮件",
    Wechat => "微信",
    Meeting => "会议",
    Demo => "演示",
    Other => "其他",
});

string_enum!(ActivityResult {
    Valid => "有效",
    Invalid => "无效",
    Pending => "待跟进",
    Won => "已成交",
    Rejected => "已拒绝",
});

string_enum!(TaskType {
    FollowUp => "回访",
    Quote => "报价",
    Contract => "合同",
    Internal => "内部",
    Other => "其他",
});

string_enum!(Urgency {
    Low => "low",
    Normal => "normal",
    High => "high",
});

string_enum!(RelatedType {
    Account => "account",
    Contact => "contact",
    Opportunity => "opportunity",
    Contract => "contract",
});

string_enum!(UserStatus {
    Active => "active",
    Disabled => "disabled",
    Locked => "locked",
});

string_enum!(ImportStatus {
    Pending => "pending",
    Running => "running",
    Committed => "committed",
    Failed => "failed",
    RolledBack => "rolled_back",
});

string_enum!(DupStrategy {
    Skip => "skip",
    Update => "update",
    Create => "create",
});

string_enum!(ImportErrorCode {
    Dup => "E_DUP",
    Required => "E_REQUIRED",
    Enum => "E_ENUM",
    Type => "E_TYPE",
    Ref => "E_REF",
    TooLong => "E_TOO_LONG",
    Rule => "E_RULE",
});

string_enum!(CustomDataType {
    Text => "text",
    Multiline => "multiline",
    Number => "number",
    Decimal => "decimal",
    Date => "date",
    Datetime => "datetime",
    Bool => "bool",
    Enum => "enum",
    Url => "url",
    Percent => "percent",
    RefUser => "ref_user",
    RefAccount => "ref_account",
});

string_enum!(ViewScope {
    Private => "private",
    Team => "team",
    All => "all",
});

string_enum!(AuditAction {
    Create => "create",
    Update => "update",
    Delete => "delete",
    Restore => "restore",
    Merge => "merge",
    MergeUndo => "merge_undo",
    Export => "export",
    Import => "import",
    Batch => "batch",
    Login => "login",
    LoginFail => "login_fail",
    PermissionChange => "permission_change",
    Notify => "notify",
    Query => "query",
});

string_enum!(AuditResult {
    Success => "success",
    Denied => "denied",
    Error => "error",
});

string_enum!(ChangeOp {
    Upsert => "upsert",
    Delete => "delete",
});

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Team {
    pub id: Id,
    pub name: String,
    pub parent_id: Option<Id>,
    pub leader_id: Option<Id>,
    pub path: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Role {
    pub id: Id,
    pub code: RoleCode,
    pub name: String,
    pub scope: Scope,
    pub permissions: serde_json::Value,
    pub is_system: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    pub id: Id,
    pub login: String,
    pub display_name: String,
    pub email: String,
    pub role_id: Id,
    pub role_code: RoleCode,
    pub scope: Scope,
    pub team_id: Id,
    pub team_path: String,
    pub manager_id: Option<Id>,
    pub status: UserStatus,
    pub must_change_pwd: bool,
    pub locale: Locale,
    pub password_hash: String,
    pub failed_attempts: i32,
    pub locked_until: Option<String>,
}

/// 请求上下文中的身份（来自 token / 桌面登录态，禁止客户端自报）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Actor {
    pub user_id: Id,
    pub display_name: String,
    pub role: RoleCode,
    pub scope: Scope,
    pub team_id: Id,
    pub team_path: String,
    pub device_id: String,
    pub locale: Locale,
}

impl Actor {
    pub fn is_admin(&self) -> bool {
        self.role == RoleCode::Admin
    }

    pub fn is_director_or_admin(&self) -> bool {
        matches!(self.role, RoleCode::Admin | RoleCode::Director)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub id: Id,
    pub name: String,
    pub norm_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_no: Option<String>,
    pub industry: Industry,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub province: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub source: AccountSource,
    pub level: Level,
    pub status: AccountStatus,
    pub owner_id: Id,
    pub team_id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_into_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_follow_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub churn_reason: Option<String>,
    pub depth: i32,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub row_version: i64,
    pub origin_device_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

impl Account {
    pub fn owner_scope(&self) -> (&Id, &Id) {
        (&self.owner_id, &self.team_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contact {
    pub id: Id,
    pub account_id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dept: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mobile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wechat: Option<String>,
    pub is_primary: bool,
    pub decision_role: DecisionRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birthday: Option<String>,
    pub status: ContactStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_contact_at: Option<String>,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub row_version: i64,
    pub origin_device_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Opportunity {
    pub id: Id,
    pub code: String,
    pub name: String,
    pub account_id: Id,
    pub stage: OppStage,
    pub amount_cents: i64,
    pub currency: Currency,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probability: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_close_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_close_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win_loss_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub competitor: Option<String>,
    pub owner_id: Id,
    pub team_id: Id,
    pub source: String,
    pub stage_entered_at: String,
    pub is_stale: bool,
    pub frozen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage_weight: Option<i32>,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub row_version: i64,
    pub origin_device_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

impl Opportunity {
    pub fn amount(&self) -> Money {
        Money::new(self.amount_cents, self.currency)
    }

    pub fn owner_scope(&self) -> (&Id, &Id) {
        (&self.owner_id, &self.team_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contract {
    pub id: Id,
    pub contract_no: String,
    pub title: String,
    pub account_id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opportunity_id: Option<Id>,
    pub amount_cents: i64,
    pub currency: Currency,
    pub sign_date: String,
    pub start_date: String,
    pub end_date: String,
    pub status: ContractStatus,
    pub payment_terms: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<Id>,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub row_version: i64,
    pub origin_device_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContractLineInput {
    #[serde(default)]
    pub product_id: Option<Id>,
    pub item_name: String,
    pub qty_milli: i64,
    pub unit_price_cents: i64,
    #[serde(default)]
    pub discount_bp: i64,
}

impl ContractLineInput {
    pub fn amount_cents(&self) -> i64 {
        let gross = self.qty_milli as i128 * self.unit_price_cents as i128;
        let discounted = gross * (10_000 - self.discount_bp as i128) / 10_000;
        let cents = (discounted + 500) / 1000;
        cents as i64
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContractLine {
    pub id: Id,
    pub contract_id: Id,
    pub seq: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<Id>,
    pub item_name: String,
    pub qty_milli: i64,
    pub unit_price_cents: i64,
    pub discount_bp: i64,
    pub amount_cents: i64,
    pub row_version: i64,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct NewAccount {
    pub name: String,
    #[serde(default)]
    pub short_name: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub tax_no: Option<String>,
    #[serde(default)]
    pub industry: Option<Industry>,
    #[serde(default)]
    pub scale: Option<Scale>,
    #[serde(default)]
    pub province: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub source: Option<AccountSource>,
    #[serde(default)]
    pub level: Option<Level>,
    #[serde(default)]
    pub owner_id: Option<Id>,
    #[serde(default)]
    pub parent_id: Option<Id>,
    #[serde(default)]
    pub internal_note: Option<String>,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AccountPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub short_name: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub tax_no: Option<String>,
    #[serde(default)]
    pub industry: Option<Industry>,
    #[serde(default)]
    pub scale: Option<Scale>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub level: Option<Level>,
    #[serde(default)]
    pub internal_note: Option<String>,
    #[serde(default)]
    pub parent_id: Option<Id>,
    #[serde(default)]
    pub status: Option<AccountStatus>,
    #[serde(default)]
    pub loss_reason: Option<String>,
    #[serde(default)]
    pub churn_reason: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewOpportunity {
    pub name: String,
    pub account_id: Id,
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub currency: Currency,
    #[serde(default)]
    pub probability: Option<i32>,
    #[serde(default)]
    pub expected_close_date: Option<String>,
    #[serde(default)]
    pub owner_id: Option<Id>,
    #[serde(default)]
    pub competitor: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Activity {
    pub id: Id,
    pub activity_type: ActivityType,
    pub subject: String,
    pub account_id: Id,
    pub contact_id: Option<Id>,
    pub opportunity_id: Option<Id>,
    pub contract_id: Option<Id>,
    pub occurred_at: String,
    pub duration_min: Option<i32>,
    pub content: String,
    pub result: ActivityResult,
    pub next_action: Option<String>,
    pub source: String,
    pub is_backfill: bool,
    pub row_version: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: Id,
    pub title: String,
    pub task_type: TaskType,
    pub due_at: String,
    pub remind_at: Option<String>,
    pub status: TaskStatus,
    pub urgency: Urgency,
    pub owner_id: Id,
    pub related_type: RelatedType,
    pub related_id: Id,
    pub rule_key: Option<String>,
    pub source: String,
    pub completed_at: Option<String>,
    pub row_version: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomFieldDef {
    pub id: Id,
    pub entity_type: String,
    pub field_key: String,
    pub label: String,
    pub data_type: CustomDataType,
    pub enum_options: Option<Vec<String>>,
    pub required: bool,
    pub default_value: Option<String>,
    pub max_len: Option<i32>,
    pub min_value_cents: Option<i64>,
    pub max_value_cents: Option<i64>,
    pub visible_roles: Vec<String>,
    pub editable_roles: Vec<String>,
    pub indexed: bool,
    pub sort_order: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedView {
    pub id: Id,
    pub name: String,
    pub entity_type: String,
    pub owner_id: Id,
    pub scope: ViewScope,
    pub filter: serde_json::Value,
    pub sort: serde_json::Value,
    pub columns: serde_json::Value,
    pub is_invalid: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateCandidate {
    pub account_id: Id,
    pub name: String,
    pub owner_id: Id,
    pub hit_keys: Vec<String>,
    pub score: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergeOutcome {
    pub merge_id: Id,
    pub target_id: Id,
    pub source_ids: Vec<Id>,
    pub undo_deadline: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub seq: i64,
    pub entity: String,
    pub entity_id: String,
    pub op: ChangeOp,
    pub row_version: i64,
    pub fields: serde_json::Value,
    pub deleted_at: Option<String>,
    pub at: String,
    pub device_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushChange {
    pub change_id: Id,
    pub entity: String,
    pub entity_id: Id,
    pub op: ChangeOp,
    #[serde(default)]
    pub base_row_version: Option<i64>,
    #[serde(default)]
    pub fields: serde_json::Map<String, serde_json::Value>,
    /// 客户端 base 版本的字段快照（协议 v1 的可选扩展，用于字段级不相交合并）。
    #[serde(default)]
    pub base_fields: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PushStatus {
    Applied,
    Merged,
    Conflict,
    Rejected,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushResult {
    pub change_id: Id,
    pub status: PushStatus,
    pub row_version: i64,
    #[serde(default)]
    pub conflict_fields: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConflictRecord {
    pub id: Id,
    pub entity: String,
    pub entity_id: String,
    pub server_row_version: i64,
    pub client_row_version: i64,
    pub conflict_fields: Vec<String>,
    pub server_fields: serde_json::Value,
    pub client_fields: serde_json::Value,
    pub created_at: String,
}
