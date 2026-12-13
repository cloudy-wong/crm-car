import { describe, expect, it, vi } from "vitest";
import { ApiClient, type Account } from "./api";
import { applyView, type SavedView } from "./views";

function textResponse(body: string, status = 200): Response {
  return new Response(body, { status, headers: { "Content-Type": "application/json" } });
}

const ULID = "01HX0000000000000000000001";

describe("S7 web 扩展治理接线", () => {
  it("test_s7_web_search_uses_server_endpoint: 搜索走服务端 /search，不在前端全量过滤", async () => {
    const calls: string[] = [];
    const fetcher = vi.fn(async (input: RequestInfo | URL) => {
      calls.push(String(input));
      return textResponse(JSON.stringify({ items: [], degraded: true, took_ms: 509, hint: "按标签/自定义字段精确查询" }));
    });
    const api = new ApiClient("http://test", fetcher as unknown as typeof fetch);
    api.accessToken = "t";
    const out = await api.searchAccounts("Alpha 科技");
    expect(calls[0]).toContain("/search?q=Alpha%20%E7%A7%91%E6%8A%80");
    expect(out.degraded).toBe(true);
  });

  it("test_s7_web_view_scope_and_custom_filter: 视图带 custom_fields，前端复现过滤", () => {
    const rows: Account[] = [
      { id: ULID, name: "A", industry: "制造", level: "A", status: "active", owner_id: "u1", team_id: "t1", custom_tier: "A", row_version: 1, updated_at: "2026-01-01T00:00:00Z" },
      { id: "01HX0000000000000000000002", name: "B", industry: "金融", level: "B", status: "active", owner_id: "u1", team_id: "t1", custom_tier: "B", row_version: 1, updated_at: "2026-01-02T00:00:00Z" },
    ];
    const view: SavedView = {
      name: "A 级",
      entity_type: "account",
      scope: "private",
      filter: { custom_fields: [{ key: "custom_tier", op: "eq", value: "A" }] },
      sort: { field: "name", direction: "asc" },
      columns: ["name", "custom_tier"],
    };
    const out = applyView(rows, view);
    expect(out).toHaveLength(1);
    expect(out[0].name).toBe("A");
    expect(out[0].custom_tier).toBe("A");
  });

  it("test_s7_web_import_and_export_endpoints: 导入预检/提交/错误行与导出确认参数", async () => {
    const calls: Array<{ url: string; init?: RequestInit }> = [];
    const fetcher = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ url: String(input), init });
      const url = String(input);
      if (url.includes("/import/preview")) return textResponse(JSON.stringify({ batch_id: ULID, total_rows: 1, ok_rows: 1, error_rows: 0, errors: [], reused_mapping: false, aborted: false, message: "ok" }));
      if (url.includes("/import/") && url.endsWith("/commit")) return textResponse(JSON.stringify({ status: "committed", created: 1 }));
      if (url.includes("/errors.csv")) return textResponse("row_no,error_code\n2,E_REQUIRED\n");
      if (url.includes("/export/accounts.csv")) {
        return new Response(new Uint8Array([0xef, 0xbb, 0xbf, ...new TextEncoder().encode("name\nA\n")]), { status: 200 });
      }
      return textResponse(JSON.stringify({ ok: true }));
    });
    const api = new ApiClient("http://test", fetcher as unknown as typeof fetch);
    api.accessToken = "t";
    const preview = await api.importPreview({ file_name: "a.csv", file_hash: "h", entity_type: "account", csv_base64: "bmFtZQ==", mapping: { columns: { name: "name" } } });
    expect(preview.batch_id).toBe(ULID);
    await api.importCommit(ULID, "bmFtZQ==");
    const errors = await api.importErrors(ULID);
    expect(errors).toContain("E_REQUIRED");
    const csv = await api.downloadAccountsCsv("v1", false, true);
    const bytes = await new Promise<Uint8Array>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
      reader.onerror = () => reject(reader.error);
      reader.readAsArrayBuffer(csv);
    });
    expect(Array.from(bytes.slice(0, 3))).toEqual([0xef, 0xbb, 0xbf]);
    expect(new TextDecoder().decode(bytes)).toContain("name");
    expect(calls.some((c) => c.url.includes("confirm=1"))).toBe(true);
  });
});
