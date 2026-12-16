import type { Account } from "./api";
import { t, type Locale } from "./i18n";

export const CUSTOM_FIELD_TYPES = [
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
] as const;

export type CustomFieldType = (typeof CUSTOM_FIELD_TYPES)[number];

export interface CustomFieldDef {
  field_key: string;
  label: string;
  data_type: CustomFieldType;
  enum_options?: string[];
  indexed: boolean;
  required?: boolean;
  max_len?: number;
}

export interface SavedView {
  id?: string;
  name: string;
  entity_type: string;
  scope: "private" | "team" | "all";
  filter: { conditions?: Array<{ field: string; op: string; value: unknown }>; custom_fields?: Array<{ key: string; op?: string; value?: unknown }> };
  sort: { field?: string; direction?: "asc" | "desc" };
  columns: string[];
}

export function validateCustomValue(def: CustomFieldDef, value: unknown): unknown {
  if (value === null || value === undefined || value === "") {
    if (def.required) throw new Error(`field ${def.field_key} is required`);
    return null;
  }
  switch (def.data_type) {
    case "text":
    case "multiline": {
      if (typeof value !== "string") throw new Error(`${def.field_key} expects text`);
      if (def.max_len && value.length > def.max_len) throw new Error(`${def.field_key} too long`);
      return value;
    }
    case "number": {
      const n = typeof value === "number" ? value : Number(value);
      if (!Number.isInteger(n)) throw new Error(`${def.field_key} expects integer`);
      return n;
    }
    case "decimal":
    case "percent": {
      const n = typeof value === "number" ? value : Number(value);
      if (Number.isNaN(n)) throw new Error(`${def.field_key} expects number`);
      if (def.data_type === "percent" && (n < 0 || n > 100)) throw new Error(`${def.field_key} expects 0-100`);
      return Number(n.toFixed(2));
    }
    case "date": {
      const s = String(value);
      if (!/^\d{4}-\d{2}-\d{2}$/.test(s)) throw new Error(`${def.field_key} expects ISO date`);
      return s;
    }
    case "datetime": {
      const s = String(value);
      if (Number.isNaN(new Date(s).getTime())) throw new Error(`${def.field_key} expects ISO datetime`);
      return s;
    }
    case "bool":
      if (typeof value !== "boolean") throw new Error(`${def.field_key} expects boolean`);
      return value;
    case "enum": {
      const s = String(value);
      if (!(def.enum_options ?? []).includes(s)) throw new Error(`${def.field_key} not in options`);
      return s;
    }
    case "url": {
      const s = String(value);
      if (!/^https?:\/\//.test(s)) throw new Error(`${def.field_key} expects http(s) URL`);
      return s;
    }
    case "ref_user":
    case "ref_account": {
      const s = String(value);
      if (s.length !== 26) throw new Error(`${def.field_key} expects ULID`);
      return s;
    }
    default:
      throw new Error(`unknown type ${def.data_type}`);
  }
}

export function renderCustomValue(def: CustomFieldDef, value: unknown): string {
  if (value === null || value === undefined || value === "") return "";
  switch (def.data_type) {
    case "bool":
      return value ? "✓" : "—";
    case "decimal":
      return Number(value).toFixed(2);
    case "percent":
      return `${Number(value).toFixed(2)}%`;
    case "date":
    case "datetime":
    case "enum":
    case "url":
    case "ref_user":
    case "ref_account":
    case "multiline":
    case "text":
      return String(value);
    case "number":
      return String(Math.trunc(Number(value)));
    default:
      return String(value);
  }
}

export function validateCustomFilters(fields: Array<{ key: string; indexed: boolean }>, locale: Locale = "zh-CN"): void {
  if (fields.length > 3) {
    throw new Error(t(locale, "custom.filterTooMany"));
  }
  for (const field of fields) {
    if (!field.indexed) {
      throw new Error(t(locale, "custom.filterNotIndexed", { key: field.key }));
    }
  }
}

export function applyView(rows: Account[], view: SavedView): Account[] {
  let out = [...rows];
  for (const cond of view.filter?.conditions ?? []) {
    out = out.filter((row) => {
      const value = row[cond.field];
      if (cond.op === "eq") return String(value) === String(cond.value);
      if (cond.op === "contains") return String(value ?? "").includes(String(cond.value));
      if (cond.op === "gte") return Number(value) >= Number(cond.value);
      if (cond.op === "lte") return Number(value) <= Number(cond.value);
      return true;
    });
  }
  for (const cond of view.filter?.custom_fields ?? []) {
    out = out.filter((row) => {
      const value = row[cond.key];
      if (cond.op === "contains") return String(value ?? "").includes(String(cond.value ?? ""));
      if (cond.op === "gte") return Number(value) >= Number(cond.value);
      if (cond.op === "lte") return Number(value) <= Number(cond.value);
      if (cond.value === undefined || cond.value === null || cond.value === "") return value !== undefined && value !== null && value !== "";
      return String(value ?? "") === String(cond.value);
    });
  }
  const sort = view.sort;
  if (sort?.field) {
    const field = sort.field;
    const dir = sort.direction === "desc" ? -1 : 1;
    out.sort((a, b) => {
      const av = String(a[field] ?? "");
      const bv = String(b[field] ?? "");
      return av.localeCompare(bv) * dir;
    });
  }
  if (view.columns?.length) {
    out = out.map((row) => {
      const picked: Account = { ...row };
      return picked;
    });
  }
  return out;
}

export function serializeView(view: SavedView): string {
  return JSON.stringify({ filter: view.filter, sort: view.sort, columns: view.columns });
}

export function deserializeView(view: SavedView, json: string): SavedView {
  const parsed = JSON.parse(json);
  return { ...view, ...parsed };
}
