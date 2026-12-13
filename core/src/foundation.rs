use chrono::{DateTime, NaiveDate, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::RwLock;
use ulid::Ulid;

/// 客户端生成的 ULID 主键（26 字符，禁自增）。
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(String);

impl Id {
    pub fn new() -> Self {
        Id(Ulid::new().to_string())
    }

    pub fn from_str_checked(raw: &str) -> crate::foundation::Result<Self> {
        let s = raw.trim().to_string();
        if s.len() != 26 || Ulid::from_string(&s).is_err() {
            return Err(AppError::validation("id 必须是 26 位 ULID"));
        }
        Ok(Id(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl Default for Id {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({})", self.0)
    }
}

impl From<Id> for String {
    fn from(v: Id) -> String {
        v.0
    }
}

impl AsRef<str> for Id {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum Currency {
    #[default]
    CNY,
    USD,
    EUR,
}

impl Currency {
    pub fn as_str(&self) -> &'static str {
        match self {
            Currency::CNY => "CNY",
            Currency::USD => "USD",
            Currency::EUR => "EUR",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        Self::from_str(raw)
    }

    pub fn from_str(raw: &str) -> Result<Self> {
        match raw {
            "CNY" => Ok(Currency::CNY),
            "USD" => Ok(Currency::USD),
            "EUR" => Ok(Currency::EUR),
            other => Err(AppError::validation(format!("未知币种：{other}"))),
        }
    }

    pub fn symbol(&self) -> &'static str {
        match self {
            Currency::CNY => "¥",
            Currency::USD => "$",
            Currency::EUR => "€",
        }
    }
}

/// 定点金额：`cents` 是 dec(18,2) × 100，币种与金额分离存储（R-017）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub cents: i64,
    pub currency: Currency,
}

impl Money {
    pub fn new(cents: i64, currency: Currency) -> Self {
        Money { cents, currency }
    }

    pub fn zero(currency: Currency) -> Self {
        Money { cents: 0, currency }
    }

    /// 解析 `dec(18,2)`：最多 2 位小数；拒绝科学计数法与超过 18 位整数部分。
    pub fn parse(raw: &str, currency: Currency) -> Result<Self> {
        let s = raw.trim().replace(',', "");
        if s.is_empty() {
            return Err(AppError::validation("金额不能为空"));
        }
        if s.contains('e') || s.contains('E') {
            return Err(AppError::validation("金额不支持科学计数法"));
        }
        let neg = s.starts_with('-');
        let body = s.trim_start_matches(['-', '+']);
        let mut parts = body.split('.');
        let int_part = parts.next().unwrap_or("");
        let frac_part = parts.next().unwrap_or("");
        if parts.next().is_some() {
            return Err(AppError::validation("金额格式错误"));
        }
        if int_part.is_empty() && frac_part.is_empty() {
            return Err(AppError::validation("金额格式错误"));
        }
        if !int_part.chars().all(|c| c.is_ascii_digit())
            || !frac_part.chars().all(|c| c.is_ascii_digit())
        {
            return Err(AppError::validation("金额只能包含数字与小数点"));
        }
        if int_part.len() > 16 {
            return Err(AppError::validation("金额超出 dec(18,2) 范围"));
        }
        if frac_part.len() > 2 {
            return Err(AppError::validation("金额最多 2 位小数"));
        }
        let frac = format!("{frac_part:0<2}");
        let int_value: i64 = if int_part.is_empty() {
            0
        } else {
            int_part
                .parse()
                .map_err(|_| AppError::validation("金额超出范围"))?
        };
        let cents = int_value
            .checked_mul(100)
            .and_then(|v| {
                v.checked_add(
                    frac.parse::<i64>()
                        .map_err(|_| AppError::validation("金额格式错误"))
                        .ok()?,
                )
            })
            .ok_or_else(|| AppError::validation("金额超出范围"))?;
        Ok(Money {
            cents: if neg { -cents } else { cents },
            currency,
        })
    }

    /// 解析"元"为 cents（性能脚本/导入用）。
    pub fn from_yuan_i64(yuan: i64, currency: Currency) -> Self {
        Money {
            cents: yuan * 100,
            currency,
        }
    }

    pub fn to_decimal_string(&self) -> String {
        let sign = if self.cents < 0 { "-" } else { "" };
        let abs = self.cents.unsigned_abs();
        format!("{sign}{}.{:02}", abs / 100, abs % 100)
    }

    pub fn to_display(&self, locale: Locale) -> String {
        let sign = if self.cents < 0 { "-" } else { "" };
        let abs = self.cents.unsigned_abs();
        let int_part = abs / 100;
        let frac = abs % 100;
        let grouped = group_thousands(int_part);
        match locale {
            Locale::ZhCn => format!("{sign}{}{grouped}.{frac:02}", self.currency.symbol()),
            Locale::EnUs => format!("{sign}{} {grouped}.{frac:02}", self.currency.as_str()),
        }
    }

    pub fn add(&self, other: &Money) -> Result<Money> {
        if self.currency != other.currency {
            return Err(AppError::validation("币种不同不能直接相加"));
        }
        Ok(Money {
            cents: self.cents + other.cents,
            currency: self.currency,
        })
    }

    pub fn sub(&self, other: &Money) -> Result<Money> {
        if self.currency != other.currency {
            return Err(AppError::validation("币种不同不能直接相减"));
        }
        Ok(Money {
            cents: self.cents - other.cents,
            currency: self.currency,
        })
    }

    pub fn abs(&self) -> Money {
        Money {
            cents: self.cents.abs(),
            currency: self.currency,
        }
    }
}

fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*b as char);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Locale {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en-US")]
    EnUs,
}

impl Locale {
    pub fn as_str(&self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::EnUs => "en-US",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "zh-CN" | "zh" => Ok(Locale::ZhCn),
            "en-US" | "en" => Ok(Locale::EnUs),
            other => Err(AppError::validation(format!("不支持 locale：{other}"))),
        }
    }
}

/// 时间端口（测试注入 FixedClock，禁止在领域层直接 `Utc::now()`）。
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

pub struct FixedClock {
    inner: RwLock<DateTime<Utc>>,
}

impl FixedClock {
    pub fn new(at: DateTime<Utc>) -> Self {
        FixedClock {
            inner: RwLock::new(at),
        }
    }

    pub fn set(&self, at: DateTime<Utc>) {
        *self.inner.write().expect("fixed clock lock") = at;
    }

    pub fn advance_secs(&self, secs: i64) {
        let mut w = self.inner.write().expect("fixed clock lock");
        *w = *w + chrono::Duration::seconds(secs);
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.inner.read().expect("fixed clock lock")
    }
}

pub fn utc_now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn parse_iso(raw: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| AppError::validation(format!("时间必须是 ISO-8601：{raw}")))
}

pub fn parse_date(raw: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| AppError::validation(format!("日期必须是 ISO-8601 date：{raw}")))
}

/// 日期展示：存储恒为 ISO-8601，展示按 locale（R-017）。
pub fn format_date(iso_date: &str, locale: Locale) -> Result<String> {
    let d = parse_date(iso_date)?;
    Ok(match locale {
        Locale::ZhCn => d.format("%Y年%m月%d日").to_string(),
        Locale::EnUs => d.format("%b %d, %Y").to_string(),
    })
}

pub fn format_datetime(iso_dt: &str, locale: Locale) -> Result<String> {
    let dt = parse_iso(iso_dt)?;
    Ok(match locale {
        Locale::ZhCn => dt.format("%Y年%m月%d日 %H:%M").to_string(),
        Locale::EnUs => dt.format("%b %d, %Y %H:%M UTC").to_string(),
    })
}

pub fn date_from_dt(dt: DateTime<Utc>) -> String {
    dt.date_naive().format("%Y-%m-%d").to_string()
}

pub fn utc_from_date(date: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    Validation,
    Denied,
    NotFound,
    Conflict,
    Unauthorized,
    Locked,
    Busy,
    Requirement,
    Internal,
}

impl ErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::Validation => "VALIDATION",
            ErrorCode::Denied => "DENIED",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::Conflict => "CONFLICT",
            ErrorCode::Unauthorized => "UNAUTHORIZED",
            ErrorCode::Locked => "LOCKED",
            ErrorCode::Busy => "DB_BUSY",
            ErrorCode::Requirement => "PASSWORD_CHANGE_REQUIRED",
            ErrorCode::Internal => "INTERNAL",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            ErrorCode::Validation | ErrorCode::Requirement => 422,
            ErrorCode::Denied => 403,
            ErrorCode::NotFound => 404,
            ErrorCode::Conflict => 409,
            ErrorCode::Unauthorized => 401,
            ErrorCode::Locked => 423,
            ErrorCode::Busy => 503,
            ErrorCode::Internal => 500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        AppError {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Validation, message)
    }

    pub fn denied(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Denied, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Conflict, message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unauthorized, message)
    }

    pub fn locked(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Locked, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::internal(format!("数据库错误：{err}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::internal(format!("JSON 错误：{err}"))
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

/// K1：拒绝任何绝对路径进入业务字段（附件只存 content_hash/storage_key）。
pub fn ensure_no_absolute_path(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    let looks_abs = trimmed.starts_with('/')
        || trimmed.starts_with("\\\\")
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[1] == b':'
            && matches!(trimmed.as_bytes()[2], b'\\' | b'/'));
    if looks_abs || trimmed.contains("/home/") || trimmed.contains("/mnt/") {
        return Err(AppError::validation("业务字段禁止绝对路径（K1）"));
    }
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn canonical_json(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_roundtrip_two_decimals() {
        let m = Money::parse("1234567890123456.78", Currency::CNY).unwrap();
        assert_eq!(m.to_decimal_string(), "1234567890123456.78");
        assert_eq!(
            Money::parse("0.5", Currency::CNY)
                .unwrap()
                .to_decimal_string(),
            "0.50"
        );
        assert!(Money::parse("1.234", Currency::CNY).is_err());
        assert!(Money::parse("1e3", Currency::CNY).is_err());
    }

    #[test]
    fn absolute_paths_rejected() {
        assert!(ensure_no_absolute_path("blob/ab/cd/hash").is_ok());
        assert!(ensure_no_absolute_path("/mnt/data/a.pdf").is_err());
        assert!(ensure_no_absolute_path("C:\\tmp\\a.pdf").is_err());
    }
}
