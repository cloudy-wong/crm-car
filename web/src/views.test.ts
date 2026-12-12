import { describe, expect, it } from "vitest";
import type { Account } from "./api";
import {
  CUSTOM_FIELD_TYPES,
  applyView,
  deserializeView,
  renderCustomValue,
  serializeView,
  validateCustomFilters,
  validateCustomValue,
  type CustomFieldDef,
  type SavedView,
} from "./views";

const ULID = "01HX0000000000000000000001";

const defs: CustomFieldDef[] = [
  { field_key: "f_text", label: "Text", data_type: "text", indexed: true },
  { field_key: "f_multiline", label: "Multiline", data_type: "multiline", indexed: false },
  { field_key: "f_number", label: "Number", data_type: "number", indexed: true },
  { field_key: "f_decimal", label: "Decimal", data_type: "decimal", indexed: false },
  { field_key: "f_date", label: "Date", data_type: "date", indexed: true },
  { field_key: "f_datetime", label: "Datetime", data_type: "datetime", indexed: false },
  { field_key: "f_bool", label: "Bool", data_type: "bool", indexed: false },
  { field_key: "f_enum", label: "Enum", data_type: "enum", indexed: true, enum_options: ["A", "B"] },
  { field_key: "f_url", label: "Url", data_type: "url", indexed: false },
  { field_key: "f_percent", label: "Percent", data_type: "percent", indexed: false },
  { field_key: "f_user", label: "User", data_type: "ref_user", indexed: false },
  { field_key: "f_account", label: "Account", data_type: "ref_account", indexed: false },
];

const validValues: unknown[] = ["hello", "line1\nline2", 42, 12.34, "2026-12-13", "2026-12-13T00:00:00Z", true, "A", "https://example.com", 12.5, ULID, ULID];

const rows: Account[] = [
  { id: ULID, name: "Alpha", industry: "制造", level: "A", status: "active", owner_id: "u1", team_id: "t1", row_version: 1, updated_at: "2026-01-01T00:00:00Z" },
  { id: "01HX0000000000000000000002", name: "Beta", industry: "金融", level: "B", status: "lead", owner_id: "u1", team_id: "t1", row_version: 1, updated_at: "2026-02-01T00:00:00Z" },
];

describe("R-001 custom fields and saved views", () => {
  it("test_r001_custom_field_all_types: 12 种类型均可校验与显示", () => {
    expect(CUSTOM_FIELD_TYPES.length).toBe(12);
    expect(defs.length).toBe(12);
    defs.forEach((def, idx) => {
      const value = validValues[idx];
      expect(() => validateCustomValue(def, value)).not.toThrow();
      expect(renderCustomValue(def, value).length).toBeGreaterThan(0);
    });
    expect(() => validateCustomValue(defs[1], "x")).not.toThrow();
    expect(() => validateCustomValue(defs[3], "abc")).toThrow();
    expect(() => validateCustomValue(defs[7], "C")).toThrow();
    expect(() => validateCustomValue(defs[8], "ftp://x")).toThrow();
    expect(() => validateCustomValue(defs[9], 101)).toThrow();
    expect(() => validateCustomValue(defs[10], "short")).toThrow();
  });

  it("test_r001_saved_view_persists: 保存 filter/sort/columns，重登（序列化往返）后仍可复现", () => {
    const view: SavedView = {
      name: "My active accounts",
      entity_type: "account",
      scope: "private",
      filter: { conditions: [{ field: "status", op: "eq", value: "active" }] },
      sort: { field: "name", direction: "desc" },
      columns: ["name", "status"],
    };
    const persisted = serializeView(view);
    const reloaded = deserializeView(view, persisted);
    const out = applyView(rows, reloaded);
    expect(out).toHaveLength(1);
    expect(out[0].name).toBe("Alpha");
    expect(reloaded.columns).toEqual(["name", "status"]);
    expect(applyView(rows, reloaded)).toEqual(out);
  });

  it("test_r001_custom_filter_limit_and_index: 第 4 个自定义过滤条件提示减少；未建索引不可过滤", () => {
    expect(() =>
      validateCustomFilters([
        { key: "a", indexed: true },
        { key: "b", indexed: true },
        { key: "c", indexed: true },
      ]),
    ).not.toThrow();
    expect(() =>
      validateCustomFilters([
        { key: "a", indexed: true },
        { key: "b", indexed: true },
        { key: "c", indexed: true },
        { key: "d", indexed: true },
      ]),
    ).toThrow(/请减少自定义字段条件/);
    expect(() => validateCustomFilters([{ key: "x", indexed: false }])).toThrow(/未建索引/);
  });
});
