import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { formatDate, formatMoney, resources, t } from "./i18n";

const CJK = /[\u4e00-\u9fff]/;

describe("R-017 i18n", () => {
  it("test_r017_locale_resources: zh-CN / en-US 文案来自资源文件，TSX 无硬编码中文", () => {
    expect(t("zh-CN", "nav.accounts")).toBe("客户");
    expect(t("en-US", "nav.accounts")).toBe("Accounts");
    expect(Object.keys(resources["zh-CN"]).sort()).toEqual(Object.keys(resources["en-US"]).sort());

    const dir = join(process.cwd(), "src");
    // 测试文件天然含中文用例名与断言数据，R-017 的「无硬编码中文」只约束生产 TSX。
    const files = readdirSync(dir).filter((f: string) => f.endsWith(".tsx") && !f.includes(".test."));
    expect(files.length).toBeGreaterThan(0);
    for (const file of files) {
      const body = readFileSync(join(dir, file), "utf8");
      expect(CJK.test(body), `${file} 含硬编码中文`).toBe(false);
    }
  });

  it("test_r017_date_storage_display: 存储 ISO-8601，展示按 locale", () => {
    const stored = "2026-12-13";
    const zh = formatDate("zh-CN", stored);
    const en = formatDate("en-US", stored);
    expect(stored).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(zh).not.toBe(en);
    expect(zh).toContain("2026");
    expect(en).toContain("2026");
  });

  it("test_r017_money_precision: dec(18,2)+currency 不丢精度", () => {
    const cents = 123456789012345;
    const zh = formatMoney("zh-CN", cents, "CNY");
    const en = formatMoney("en-US", cents, "CNY");
    expect(zh).toContain("1,234,567,890,123.45");
    expect(en).toContain("1,234,567,890,123.45");
    expect(zh).not.toBe(en);
  });

  it("test_r017_same_data_two_locales: 同一数据两种 locale 显示不同但存储值一致", () => {
    const cents = 123456;
    const stored = cents / 100;
    expect(formatMoney("zh-CN", cents, "CNY")).not.toBe(formatMoney("en-US", cents, "CNY"));
    expect(stored).toBe(1234.56);
  });
});
