//! S7 扩展治理：自定义字段 12 型、BR-16、视图、搜索、附件、导入、批量。
//! 这些用例先于实现落盘，覆盖正例与反例；修复点见报告 §7。

use crm_core::foundation::Id;
use crm_core::import;
use crm_core::models::*;
use crm_core::ports::{Files, MemoryFiles};
use crm_core::search;
use crm_core::store::{self, NewCustomField};
use crm_core::testkit::*;
use serde_json::json;

struct Def {
    key: &'static str,
    data_type: CustomDataType,
    indexed: bool,
    valid: serde_json::Value,
    invalid: serde_json::Value,
}

fn defs() -> Vec<Def> {
    vec![
        Def {
            key: "f_text",
            data_type: CustomDataType::Text,
            indexed: true,
            valid: json!("hello"),
            invalid: json!(42),
        },
        Def {
            key: "f_multiline",
            data_type: CustomDataType::Multiline,
            indexed: false,
            valid: json!("line1\nline2"),
            invalid: json!(42),
        },
        Def {
            key: "f_number",
            data_type: CustomDataType::Number,
            indexed: true,
            valid: json!(42),
            invalid: json!("4.2"),
        },
        Def {
            key: "f_decimal",
            data_type: CustomDataType::Decimal,
            indexed: false,
            valid: json!("12.34"),
            invalid: json!("12.345"),
        },
        Def {
            key: "f_date",
            data_type: CustomDataType::Date,
            indexed: true,
            valid: json!("2026-12-13"),
            invalid: json!("2026-13-01"),
        },
        Def {
            key: "f_datetime",
            data_type: CustomDataType::Datetime,
            indexed: false,
            valid: json!("2026-12-13T00:00:00Z"),
            invalid: json!("not-a-time"),
        },
        Def {
            key: "f_bool",
            data_type: CustomDataType::Bool,
            indexed: false,
            valid: json!(true),
            invalid: json!("true"),
        },
        Def {
            key: "f_enum",
            data_type: CustomDataType::Enum,
            indexed: true,
            valid: json!("A"),
            invalid: json!("C"),
        },
        Def {
            key: "f_url",
            data_type: CustomDataType::Url,
            indexed: false,
            valid: json!("https://example.com"),
            invalid: json!("ftp://example.com"),
        },
        Def {
            key: "f_percent",
            data_type: CustomDataType::Percent,
            indexed: false,
            valid: json!("12.5"),
            invalid: json!(101),
        },
        Def {
            key: "f_user",
            data_type: CustomDataType::RefUser,
            indexed: false,
            valid: json!(Id::new().as_str()),
            invalid: json!("short"),
        },
        Def {
            key: "f_account",
            data_type: CustomDataType::RefAccount,
            indexed: false,
            valid: json!(Id::new().as_str()),
            invalid: json!("not-a-ulid"),
        },
    ]
}

fn define(fx: &mut Fixture, admin: &Actor, d: &Def, now: &str) -> Id {
    store::define_custom_field(
        &mut fx.db,
        admin,
        now,
        NewCustomField {
            entity_type: "account".into(),
            field_key: d.key.into(),
            label: d.key.into(),
            data_type: d.data_type,
            enum_options: if d.data_type == CustomDataType::Enum {
                Some(vec!["A".into(), "B".into()])
            } else {
                None
            },
            required: false,
            max_len: Some(200),
            visible_roles: Some(vec!["admin".into()]),
            editable_roles: Some(vec!["admin".into()]),
            indexed: d.indexed,
        },
    )
    .unwrap()
    .id
}

fn define_raw(
    fx: &mut Fixture,
    admin: &Actor,
    now: &str,
    entity: &str,
    key: &str,
    data_type: CustomDataType,
    indexed: bool,
    visible_roles: Vec<&str>,
) -> Id {
    store::define_custom_field(
        &mut fx.db,
        admin,
        now,
        NewCustomField {
            entity_type: entity.into(),
            field_key: key.into(),
            label: key.into(),
            data_type,
            enum_options: if data_type == CustomDataType::Enum {
                Some(vec!["A".into(), "B".into()])
            } else {
                None
            },
            required: false,
            max_len: Some(200),
            visible_roles: Some(visible_roles.iter().map(|s| s.to_string()).collect()),
            editable_roles: Some(visible_roles.iter().map(|s| s.to_string()).collect()),
            indexed,
        },
    )
    .unwrap()
    .id
}

#[test]
fn test_s7_custom_field_type_validation_matrix() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "类型校验客户", AccountStatus::Active).unwrap();
    for d in defs() {
        let id = define(&mut fx, &admin, &d, &now);
        let valid = match d.key {
            "f_user" => json!(admin.user_id.as_str()),
            "f_account" => json!(account.id.as_str()),
            _ => d.valid.clone(),
        };
        store::set_custom_value(&mut fx.db, &admin, &now, &id, &account.id, valid)
            .unwrap_or_else(|e| panic!("{} 合法值应通过：{}", d.key, e.message));
        let err = store::set_custom_value(
            &mut fx.db,
            &admin,
            &now,
            &id,
            &account.id,
            d.invalid.clone(),
        )
        .unwrap_err();
        assert_eq!(
            err.code,
            crm_core::ErrorCode::Validation,
            "{} 非法值应被拒绝",
            d.key
        );
    }
    let fields = store::list_custom_fields(fx.db.conn(), "account").unwrap();
    assert_eq!(fields.len(), 12, "12 种 data_type 全部可建");
    let types: Vec<&str> = fields.iter().map(|f| f.data_type.as_str()).collect();
    for t in [
        "text",
        "multiline",
        "number",
        "decimal",
        "date",
        "datetime",
        "bool",
        "enum",
        "url",
        "percent",
        "ref_user",
        "ref_account",
    ] {
        assert!(types.contains(&t), "缺少类型 {t}");
    }

    // 商机实体也必须可建可用（R-001(1) account/opportunity）
    let opp = add_open_opportunity(&mut fx, &admin, &account.id, OppStage::S0).unwrap();
    let opp_def = define_raw(
        &mut fx,
        &admin,
        &now,
        "opportunity",
        "opp_code_ext",
        CustomDataType::Text,
        true,
        vec!["admin"],
    );
    store::set_custom_value(&mut fx.db, &admin, &now, &opp_def, &opp, json!("P-001")).unwrap();
    let n: i64 = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM custom_field_value WHERE entity_type='opportunity' AND entity_id=?1", [opp.as_str()], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn test_s7_custom_required_and_ref_existence() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "必填校验客户", AccountStatus::Active).unwrap();
    let required = store::define_custom_field(
        &mut fx.db,
        &admin,
        &now,
        NewCustomField {
            entity_type: "account".into(),
            field_key: "f_required".into(),
            label: "必填".into(),
            data_type: CustomDataType::Text,
            enum_options: None,
            required: true,
            max_len: None,
            visible_roles: None,
            editable_roles: None,
            indexed: false,
        },
    )
    .unwrap();
    let err = store::set_custom_value(
        &mut fx.db,
        &admin,
        &now,
        &required.id,
        &account.id,
        json!(null),
    )
    .unwrap_err();
    assert!(err.message.contains("必填"), "{}", err.message);

    let user_ref = define_raw(
        &mut fx,
        &admin,
        &now,
        "account",
        "f_ref_user",
        CustomDataType::RefUser,
        false,
        vec!["admin"],
    );
    let missing = Id::new();
    let err = store::set_custom_value(
        &mut fx.db,
        &admin,
        &now,
        &user_ref,
        &account.id,
        json!(missing.as_str()),
    )
    .unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::NotFound,
        "ref_user 必须校验用户存在"
    );

    let acc_ref = define_raw(
        &mut fx,
        &admin,
        &now,
        "account",
        "f_ref_account",
        CustomDataType::RefAccount,
        false,
        vec!["admin"],
    );
    let err = store::set_custom_value(
        &mut fx.db,
        &admin,
        &now,
        &acc_ref,
        &account.id,
        json!(Id::new().as_str()),
    )
    .unwrap_err();
    assert_eq!(
        err.code,
        crm_core::ErrorCode::NotFound,
        "ref_account 必须校验客户存在"
    );
}

#[test]
fn test_s7_br16_filter_limit_returns_available_fields() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    for d in defs() {
        define(&mut fx, &admin, &d, &now);
    }
    let four = json!({"custom_fields": [{"key": "f_text"}, {"key": "f_number"}, {"key": "f_date"}, {"key": "f_enum"}]});
    let err = store::create_saved_view(
        &mut fx.db,
        &admin,
        &now,
        "超限视图",
        "account",
        ViewScope::Private,
        four,
        json!({}),
        json!(["name"]),
    )
    .unwrap_err();
    assert!(
        err.message.contains("请减少自定义字段条件"),
        "{}",
        err.message
    );
    let available = err
        .details
        .as_ref()
        .and_then(|d| d.get("available_fields"))
        .and_then(|v| v.as_array())
        .expect("超限必须给可用字段清单");
    let keys: Vec<&str> = available.iter().filter_map(|v| v.as_str()).collect();
    assert!(
        keys.contains(&"f_text") && keys.contains(&"f_date"),
        "可用字段应只含 indexed=true：{keys:?}"
    );
    assert!(!keys.contains(&"f_url"), "未索引字段不能出现在可用清单");

    let unindexed = json!({"custom_fields": [{"key": "f_url"}]});
    let err = store::create_saved_view(
        &mut fx.db,
        &admin,
        &now,
        "未索引视图",
        "account",
        ViewScope::Private,
        unindexed,
        json!({}),
        json!(["name"]),
    )
    .unwrap_err();
    assert!(err.message.contains("未建索引"), "{}", err.message);
}

#[test]
fn test_s7_saved_view_scope_columns_and_field_delete_invalid() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let manager = fx.manager.clone();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    define_raw(
        &mut fx,
        &admin,
        &now,
        "account",
        "f_admin_only",
        CustomDataType::Text,
        true,
        vec!["admin"],
    );
    define_raw(
        &mut fx,
        &admin,
        &now,
        "account",
        "f_rep_visible",
        CustomDataType::Text,
        true,
        vec!["rep"],
    );

    // 无权列自动剔除：internal_note（rep 不可见）、f_admin_only（rep 不可见）被移除
    let view = store::create_saved_view(
        &mut fx.db,
        &rep,
        &now,
        "rep 视图",
        "account",
        ViewScope::Private,
        json!({"custom_fields": [{"key": "f_rep_visible"}]}),
        json!({"field": "name", "direction": "asc"}),
        json!(["name", "internal_note", "f_rep_visible", "f_admin_only"]),
    )
    .unwrap();
    let cols: Vec<&str> = view
        .columns
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(
        cols,
        vec!["name", "f_rep_visible"],
        "无权列自动剔除：{cols:?}"
    );

    // 共享视图仅 manager 及以上可建
    let err = store::create_saved_view(
        &mut fx.db,
        &rep,
        &now,
        "rep 共享",
        "account",
        ViewScope::Team,
        json!({}),
        json!({}),
        json!(["name"]),
    )
    .unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);
    let shared = store::create_saved_view(
        &mut fx.db,
        &manager,
        &now,
        "团队视图",
        "account",
        ViewScope::Team,
        json!({}),
        json!({}),
        json!(["name"]),
    )
    .unwrap();
    let all = store::create_saved_view(
        &mut fx.db,
        &admin,
        &now,
        "全员视图",
        "account",
        ViewScope::All,
        json!({}),
        json!({}),
        json!(["name"]),
    )
    .unwrap();

    // 私有视图只本人可见；team 视图对同团队成员可见
    let rep_views = store::list_saved_views(fx.db.conn(), &rep).unwrap();
    assert!(
        rep_views.iter().any(|v| v.id == view.id),
        "本人私有视图可见"
    );
    assert!(
        rep_views.iter().any(|v| v.id == shared.id),
        "同团队共享视图可见"
    );
    assert!(rep_views.iter().any(|v| v.id == all.id), "all 共享视图可见");
    let manager_views = store::list_saved_views(fx.db.conn(), &manager).unwrap();
    assert!(
        !manager_views.iter().any(|v| v.id == view.id),
        "私有视图不得被他人看到"
    );
    let err = store::get_visible_saved_view(fx.db.conn(), &manager, &view.id).unwrap_err();
    assert_eq!(err.code, crm_core::ErrorCode::Denied);

    // 视图引用的自定义字段被删除 → 视图置 invalid
    let def = store::list_custom_fields(fx.db.conn(), "account")
        .unwrap()
        .into_iter()
        .find(|d| d.field_key == "f_rep_visible")
        .unwrap();
    store::delete_custom_field(&mut fx.db, &admin, &now, &def.id).unwrap();
    let reloaded = store::get_saved_view(fx.db.conn(), &view.id).unwrap();
    assert!(reloaded.is_invalid, "引用字段删除后视图必须置 invalid");
}

fn add_activity(fx: &mut Fixture, account: &Id, occurred_at: &str) {
    let now = fx.now.clone();
    fx.db
        .conn()
        .execute(
            "INSERT INTO activity (id, type, subject, account_id, occurred_at, content, result, source, created_at, created_by, updated_at, updated_by, row_version, origin_device_id)
             VALUES (?1,'电话','回访',?2,?3,'内容','有效','手工',?4,'system',?4,'system',1,'system')",
            rusqlite::params![Id::new().as_str(), account.as_str(), occurred_at, now],
        )
        .unwrap();
}

#[test]
fn test_s7_search_prefix_contains_rank_and_limit() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let alpha = insert_account(&mut fx, &admin, "Alpha Tech", AccountStatus::Active).unwrap();
    let beta = insert_account(&mut fx, &admin, "Beta Alpha", AccountStatus::Active).unwrap();
    let gamma = insert_account(&mut fx, &admin, "Gamma", AccountStatus::Active).unwrap();
    add_contact(&mut fx, &gamma.id, "Alphonse", true).unwrap();
    add_activity(&mut fx, &alpha.id, "2026-05-30T00:00:00Z");
    add_activity(&mut fx, &beta.id, "2026-05-31T00:00:00Z");

    let out = search::search_accounts(fx.db.conn(), &admin, "Al", 50, 500).unwrap();
    let names: Vec<&str> = out.items.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert_eq!(
        names[0], "Alpha Tech",
        "字段权重优先：name 前缀 > 包含/联系人"
    );
    assert!(
        out.items.iter().any(|a| a.name == "Gamma"),
        "联系人姓名可命中"
    );
    assert!(
        out.items.iter().any(|a| a.name == "Beta Alpha"),
        "包含匹配可命中"
    );
    assert!(out.hint.is_none());

    // 单字符只做前缀，避免全表扫描
    let single = search::search_accounts(fx.db.conn(), &admin, "A", 50, 500).unwrap();
    let names: Vec<&str> = single.items.iter().map(|a| a.name.as_str()).collect();
    assert!(names.contains(&"Alpha Tech"));
    assert!(names.contains(&"Gamma"), "联系人 Alphonse 前缀命中");
    assert!(
        !names.contains(&"Beta Alpha"),
        "单字符不得做包含匹配：{names:?}"
    );

    // 前 50 条上限
    for i in 0..60 {
        insert_account(
            &mut fx,
            &admin,
            &format!("Limit{i:03}"),
            AccountStatus::Active,
        )
        .unwrap();
    }
    let limited = search::search_accounts(fx.db.conn(), &admin, "Limit", 50, 500).unwrap();
    assert_eq!(limited.items.len(), 50, "最多返回 50 条");
}

#[test]
fn test_s7_search_degrade_empty_and_no_result_hint() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    insert_account(&mut fx, &admin, "Alpha Tech", AccountStatus::Active).unwrap();
    insert_account(&mut fx, &admin, "Beta Alpha", AccountStatus::Active).unwrap();

    let degraded = search::search_accounts(fx.db.conn(), &admin, "Al", 50, 0).unwrap();
    assert!(degraded.degraded, "超过预算应降级为仅前缀");
    assert!(
        degraded.items.iter().all(|a| a.name.starts_with("Al")),
        "降级后只保留前缀命中"
    );

    let single = search::search_accounts(fx.db.conn(), &admin, "A", 50, 0).unwrap();
    assert!(!single.degraded, "单字符本来就是前缀，不应标记降级");

    let empty = search::search_accounts(fx.db.conn(), &admin, "", 50, 500).unwrap_err();
    assert_eq!(empty.code, crm_core::ErrorCode::Validation);

    let none = search::search_accounts(fx.db.conn(), &admin, "zzz", 50, 500).unwrap();
    assert!(none.items.is_empty());
    assert!(
        none.hint.as_deref().unwrap_or("").contains("自定义字段"),
        "无结果应提示精确查询入口"
    );
}

#[test]
fn test_s7_import_preview_writes_no_business_rows() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let csv = "name,phone\n预检客户,13800000001\n,13900000002\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone"}});
    let before = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "accounts.csv",
        &import::import_file_hash(csv.as_bytes()),
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Skip,
    )
    .unwrap();
    assert_eq!(preview.total_rows, 2);
    assert_eq!(preview.error_rows, 1);
    assert!(preview.message.contains("未写业务表"));
    let after = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(before, after, "预检不得写业务表");
    let batch = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM import_batch WHERE id=?1 AND dry_run=1",
        [preview.batch_id.as_str()],
    )
    .unwrap();
    assert_eq!(batch, 1, "预检只写 E20 批次");
    let err_rows = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM import_row_error WHERE batch_id=?1",
        [preview.batch_id.as_str()],
    )
    .unwrap();
    assert!(err_rows >= 1, "错误行进 E21");

    let errors = import::errors_csv(&fx.db, &preview.batch_id).unwrap();
    let text = String::from_utf8(errors).unwrap();
    assert!(text.contains("E_REQUIRED"));
    assert!(
        text.contains("填写客户名称"),
        "errors.csv 必须含建议值：{text}"
    );
    assert!(text.contains("13900000002"), "errors.csv 必须含原始行");
}

#[test]
fn test_s7_import_dedupe_by_domain_and_update() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let existing = insert_account(&mut fx, &admin, "四键去重客户", AccountStatus::Active).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET domain='dup.example.com', tax_no='91310000123456789X', phone='13800000001' WHERE id=?1",
            [existing.id.as_str()],
        )
        .unwrap();
    let csv = "name,phone,domain\n完全不同名称,13900000009,dup.example.com\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone", "domain": "domain"}});
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "dup.csv",
        &import::import_file_hash(csv.as_bytes()),
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Update,
    )
    .unwrap();
    assert_eq!(preview.ok_rows, 1);
    let before = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    let out =
        import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes()).unwrap();
    assert_eq!(out["updated"], 1, "domain 命中应走更新而非新建");
    let after = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(before, after);
    let (phone, name): (String, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT phone, name FROM account WHERE id=?1",
            [existing.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(phone, "13900000009");
    assert_eq!(name, "完全不同名称", "update 覆盖映射中的 name");
}

#[test]
fn test_s7_import_chunk_failure_rolls_back_earlier_chunks() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let mut csv = String::from("name\n");
    for i in 0..5000 {
        csv.push_str(&format!("块回滚客户{i:04}\n"));
    }
    csv.push_str("x\n"); // 第 5001 行 name 仅 1 字符，第二个 5000 块失败
    let mapping = json!({"columns": {"name": "name"}});
    let hash = import::import_file_hash(csv.as_bytes());
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "chunk.csv",
        &hash,
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Create,
    )
    .unwrap();
    assert_eq!(preview.total_rows, 5001);
    assert!(preview.error_rows >= 1);
    assert!(!preview.aborted, "1/5001 不应触发 >50% 中止");

    let err = import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes())
        .unwrap_err();
    assert!(err.message.contains("整批已回滚"), "{}", err.message);
    let accounts = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(accounts, 0, "第一块已写入的 5000 行也必须回滚");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM import_batch WHERE id=?1",
            [preview.batch_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "rolled_back");
}

#[test]
fn test_s7_import_update_preserves_owner_status_created_at() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let rep_b = fx.rep_b.clone();
    let now = fx.now.clone();
    let existing =
        insert_account(&mut fx, &rep_b, "保留字段客户", AccountStatus::Customer).unwrap();
    fx.db
        .conn()
        .execute(
            "UPDATE account SET created_at='2025-01-01T00:00:00Z' WHERE id=?1",
            [existing.id.as_str()],
        )
        .unwrap();
    // norm_name 相等（“有限公司”后缀被归一化），命中更新而非新建
    let csv = "name,phone\n保留字段客户有限公司,13900000008\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone"}});
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "keep.csv",
        &import::import_file_hash(csv.as_bytes()),
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Update,
    )
    .unwrap();
    import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes()).unwrap();
    let (owner, status, created_at, name): (String, String, String, String) = fx
        .db
        .conn()
        .query_row(
            "SELECT owner_id, status, created_at, name FROM account WHERE id=?1",
            [existing.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(owner, rep_b.user_id.as_str(), "update 不得覆盖 owner_id");
    assert_eq!(status, "customer", "update 不得覆盖 status");
    assert_eq!(
        created_at, "2025-01-01T00:00:00Z",
        "update 不得覆盖 created_at"
    );
    assert_eq!(name, "保留字段客户有限公司");
}

#[test]
fn test_s7_import_error_ratio_abort_and_mapping_reuse() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let csv = "name,phone\n,13800000001\n,13900000002\n";
    let mapping = json!({"columns": {"name": "name", "phone": "phone"}});
    let hash = import::import_file_hash(csv.as_bytes());
    let preview = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "bad.csv",
        &hash,
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Create,
    )
    .unwrap();
    assert!(preview.aborted, "错误行 >50% 必须中止");
    let status: String = fx
        .db
        .conn()
        .query_row(
            "SELECT status FROM import_batch WHERE id=?1",
            [preview.batch_id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "failed");
    assert!(
        import::commit_import(&mut fx.db, &admin, &now, &preview.batch_id, csv.as_bytes()).is_err()
    );
    let accounts = fx
        .db
        .conn()
        .query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(accounts, 0);

    // 同一文件哈希 24h 内复用映射
    let again = import::preview_import(
        &mut fx.db,
        &admin,
        &now,
        "bad.csv",
        &hash,
        "account",
        csv.as_bytes(),
        &mapping,
        DupStrategy::Create,
    )
    .unwrap();
    assert!(again.reused_mapping, "同 hash 24h 内应提示复用上次映射");
}

#[test]
fn test_s7_attachment_dedupe_size_guard_and_cleanup() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "附件清理客户", AccountStatus::Active).unwrap();
    let files = MemoryFiles::new();
    let key = test_key();
    let payload = b"same-bytes-for-dedupe";
    let first = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "a.pdf",
        "application/pdf",
        payload,
        false,
    )
    .unwrap();
    let second = store::upload_attachment(
        &mut fx.db,
        &files,
        &key,
        &admin,
        &now,
        "account",
        &account.id,
        "b.pdf",
        "application/pdf",
        payload,
        false,
    )
    .unwrap();
    assert_eq!(first.storage_key, second.storage_key);
    assert_eq!(second.ref_count, 2);
    let rows = store::get_i64(fx.db.conn(), "SELECT COUNT(*) FROM attachment", []).unwrap();
    assert_eq!(rows, 1, "同 hash 只存一条记录/一份 blob");
    assert!(files.exists(&first.storage_key));

    assert!(store::check_attachment_size(200 * 1024 * 1024).is_ok());
    assert!(store::check_attachment_size(200 * 1024 * 1024 + 1).is_err());

    // 软删超过 7 天且引用为 0 才物理清理
    fx.db
        .conn()
        .execute(
            "UPDATE attachment SET deleted_at='2026-05-20T00:00:00Z', ref_count=0 WHERE id=?1",
            [first.id.as_str()],
        )
        .unwrap();
    let purged = store::purge_attachments(&mut fx.db, &files, &now, 7).unwrap();
    assert_eq!(purged, 1);
    assert!(!files.exists(&first.storage_key), "清理必须删除 blob");
    let rows = store::get_i64(fx.db.conn(), "SELECT COUNT(*) FROM attachment", []).unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn test_s7_batch_add_tag_and_change_status() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let a = insert_account(&mut fx, &admin, "批量标签A", AccountStatus::Lead).unwrap();
    let b = insert_account(&mut fx, &admin, "批量标签B", AccountStatus::Lead).unwrap();
    let tag = Id::new();
    fx.db
        .conn()
        .execute(
            "INSERT INTO tag (id,name,scope,color,is_system,created_at,created_by,updated_at,updated_by,row_version,origin_device_id) VALUES (?1,'重点客户','account','#111111',0,?2,'system',?2,'system',1,'system')",
            rusqlite::params![tag.as_str(), now],
        )
        .unwrap();
    let out = store::run_batch(
        &mut fx.db,
        &admin,
        &now,
        &[a.id.clone(), b.id.clone()],
        store::BatchAction::AddTag {
            tag_id: tag.clone(),
        },
    )
    .unwrap();
    assert!(out.sync);
    assert_eq!(out.processed, 2);
    assert_eq!(out.failed, 0);
    let links = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM tag_link WHERE tag_id=?1",
        [tag.as_str()],
    )
    .unwrap();
    assert_eq!(links, 2);

    let out = store::run_batch(
        &mut fx.db,
        &admin,
        &now,
        &[a.id.clone(), b.id.clone()],
        store::BatchAction::ChangeStatus {
            to: "active".into(),
            reason: None,
        },
    )
    .unwrap();
    assert_eq!(out.failed, 0);
    let active = store::get_i64(
        fx.db.conn(),
        "SELECT COUNT(*) FROM account WHERE status='active' AND id IN (?1,?2)",
        rusqlite::params![a.id.as_str(), b.id.as_str()],
    )
    .unwrap();
    assert_eq!(active, 2);
}
