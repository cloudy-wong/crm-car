use crm_core::models::*;
use crm_core::store::{self, NewCustomField};
use crm_core::testkit::*;
use serde_json::json;

struct Def {
    key: &'static str,
    data_type: CustomDataType,
    indexed: bool,
    value: serde_json::Value,
}

fn defs() -> Vec<Def> {
    vec![
        Def {
            key: "f_text",
            data_type: CustomDataType::Text,
            indexed: true,
            value: json!("hello"),
        },
        Def {
            key: "f_multiline",
            data_type: CustomDataType::Multiline,
            indexed: false,
            value: json!("line1\nline2"),
        },
        Def {
            key: "f_number",
            data_type: CustomDataType::Number,
            indexed: true,
            value: json!(42),
        },
        Def {
            key: "f_decimal",
            data_type: CustomDataType::Decimal,
            indexed: false,
            value: json!("12.34"),
        },
        Def {
            key: "f_date",
            data_type: CustomDataType::Date,
            indexed: true,
            value: json!("2026-12-13"),
        },
        Def {
            key: "f_datetime",
            data_type: CustomDataType::Datetime,
            indexed: false,
            value: json!("2026-12-13T00:00:00Z"),
        },
        Def {
            key: "f_bool",
            data_type: CustomDataType::Bool,
            indexed: false,
            value: json!(true),
        },
        Def {
            key: "f_enum",
            data_type: CustomDataType::Enum,
            indexed: true,
            value: json!("A"),
        },
        Def {
            key: "f_url",
            data_type: CustomDataType::Url,
            indexed: false,
            value: json!("https://example.com"),
        },
        Def {
            key: "f_percent",
            data_type: CustomDataType::Percent,
            indexed: false,
            value: json!("12.5"),
        },
        Def {
            key: "f_user",
            data_type: CustomDataType::RefUser,
            indexed: false,
            value: json!(crm_core::Id::new().as_str()),
        },
        Def {
            key: "f_account",
            data_type: CustomDataType::RefAccount,
            indexed: false,
            value: json!(crm_core::Id::new().as_str()),
        },
    ]
}

fn define(fx: &mut Fixture, admin: &Actor, d: &Def, now: &str) -> crm_core::Id {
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

#[test]
fn test_r001_custom_field_all_types() {
    let mut fx = fixture();
    let admin = fx.admin.clone();
    let now = fx.now.clone();
    let account = insert_account(&mut fx, &admin, "自定义字段客户", AccountStatus::Active).unwrap();
    for d in defs() {
        let id = define(&mut fx, &admin, &d, &now);
        let value = match d.key {
            "f_user" => json!(admin.user_id.as_str()),
            "f_account" => json!(account.id.as_str()),
            _ => d.value.clone(),
        };
        store::set_custom_value(&mut fx.db, &admin, &now, &id, &account.id, value).unwrap();
    }
    let count: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM custom_field_def WHERE entity_type='account'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 12, "12 种自定义字段类型全部可建");
    let stored: i64 = fx
        .db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM custom_field_value WHERE entity_id=?1",
            [account.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 12);
    for row in fx
        .db
        .conn()
        .prepare("SELECT value_text, value_num, value_date, value_bool FROM custom_field_value")
        .unwrap()
        .query_map([], |r| {
            let text: Option<String> = r.get(0)?;
            let num: Option<i64> = r.get(1)?;
            let date: Option<String> = r.get(2)?;
            let boolean: Option<i64> = r.get(3)?;
            let filled = [
                text.is_some(),
                num.is_some(),
                date.is_some(),
                boolean.is_some(),
            ]
            .iter()
            .filter(|v| **v)
            .count();
            Ok(filled)
        })
        .unwrap()
    {
        assert_eq!(row.unwrap(), 1, "每行只填一个 value_* 列");
    }
}

#[test]
fn test_r001_saved_view_persists() {
    let mut fx = fixture();
    let rep = fx.rep.clone();
    let now = fx.now.clone();
    let view = store::create_saved_view(
        &mut fx.db,
        &rep,
        &now,
        "活跃客户视图",
        "account",
        ViewScope::Private,
        json!({"conditions": [{"field": "status", "op": "eq", "value": "active"}]}),
        json!({"field": "name", "direction": "asc"}),
        json!(["name", "status", "internal_note"]),
    )
    .unwrap();
    assert!(
        !view
            .columns
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c.as_str() == Some("internal_note")),
        "无权列自动剔除"
    );

    // 重登（新连接）后仍可复现
    let key = test_key();
    let db2 = crm_core::Db::open(&fx.path(), &key).unwrap();
    let reloaded = store::get_saved_view(db2.conn(), &view.id).unwrap();
    assert_eq!(reloaded.filter["conditions"][0]["value"], "active");
    assert_eq!(reloaded.sort["field"], "name");
    assert_eq!(reloaded.columns.as_array().unwrap().len(), 2);
    assert!(!reloaded.is_invalid);
}

#[test]
fn test_r001_custom_filter_limit_and_index() {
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

    let ok = json!({"custom_fields": [{"key": "f_text"}, {"key": "f_number"}, {"key": "f_date"}]});
    let view = store::create_saved_view(
        &mut fx.db,
        &admin,
        &now,
        "三字段视图",
        "account",
        ViewScope::Private,
        ok,
        json!({}),
        json!(["name"]),
    )
    .unwrap();
    assert!(!view.is_invalid);
}
