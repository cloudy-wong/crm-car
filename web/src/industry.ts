import { t, type Locale } from "./i18n";

/** 行业选项的稳定键；真正展示文案来自 i18n 资源（R-017）。 */
export const INDUSTRY_KEYS = [
  "industry.manufacturing",
  "industry.information",
  "industry.wholesale",
  "industry.construction",
  "industry.pharma",
  "industry.finance",
  "industry.education",
  "industry.government",
  "industry.other",
] as const;

/** 规范值沿用中文资源（与既有数据兼容），展示按当前 locale 取资源。 */
export function industryOptions(locale: Locale): Array<{ value: string; label: string }> {
  return INDUSTRY_KEYS.map((key) => ({ value: t("zh-CN", key), label: t(locale, key) }));
}

export function industryLabel(locale: Locale, value: string): string {
  const key = INDUSTRY_KEYS.find((item) => t("zh-CN", item) === value);
  return key ? t(locale, key) : value;
}
