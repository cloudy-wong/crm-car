use crm_core::foundation::{format_date, format_datetime, parse_iso, Currency, Locale, Money};
use crm_core::models::*;

#[test]
fn test_r017_locale_resources() {
    assert_eq!(spell("zh-CN"), Locale::ZhCn);
    assert_eq!(spell("en-US"), Locale::EnUs);
    assert!(Locale::parse("fr-FR").is_err());
}

fn spell(raw: &str) -> Locale {
    Locale::parse(raw).unwrap()
}

#[test]
fn test_r017_date_storage_display() {
    let stored = "2026-12-13";
    let datetime = "2026-12-13T04:05:06Z";
    assert_eq!(
        parse_iso(datetime).unwrap().to_rfc3339(),
        "2026-12-13T04:05:06+00:00"
    );
    let zh = format_date(stored, Locale::ZhCn).unwrap();
    let en = format_date(stored, Locale::EnUs).unwrap();
    assert_eq!(zh, "2026年12月13日");
    assert_eq!(en, "Dec 13, 2026");
    assert_ne!(
        format_datetime(datetime, Locale::ZhCn).unwrap(),
        format_datetime(datetime, Locale::EnUs).unwrap()
    );
}

#[test]
fn test_r017_money_precision() {
    let money = Money::parse("1234567890123456.78", Currency::CNY).unwrap();
    assert_eq!(money.to_decimal_string(), "1234567890123456.78");
    assert_eq!(money.cents, 123456789012345678);
    let as_usd = Money::new(money.cents, Currency::USD);
    assert_eq!(as_usd.cents, money.cents, "切币种不丢精度");
    assert!(Money::parse("1.234", Currency::CNY).is_err());
    assert!(Money::parse("1e3", Currency::CNY).is_err());
}

#[test]
fn test_r017_same_data_two_locales() {
    let money = Money::parse("1234.56", Currency::CNY).unwrap();
    let zh = money.to_display(Locale::ZhCn);
    let en = money.to_display(Locale::EnUs);
    assert_eq!(zh, "¥1,234.56");
    assert_eq!(en, "CNY 1,234.56");
    assert_ne!(zh, en);
    assert_eq!(money.to_decimal_string(), "1234.56", "存储值一致");
}
