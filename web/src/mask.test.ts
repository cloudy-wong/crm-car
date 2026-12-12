import { describe, expect, it, vi } from "vitest";
import { ApiClient, type LoginResponse } from "./api";
import { maskMobile, renderAccountCell, sanitizeAccount } from "./mask";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

const baseUser = {
  id: "01HX0000000000000000000001",
  login: "rep",
  display_name: "Rep",
  role: "rep" as const,
  scope: "self" as const,
  team_id: "01HX0000000000000000000002",
  locale: "zh-CN" as const,
};

describe("R-016 permission cache and masking", () => {
  it("test_r016_cache_stale_until_relogin: 已登录本地缓存旧权限，重新拉取后才刷新", async () => {
    let serverRole: "rep" | "viewer" = "rep";
    const fetcher = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.endsWith("/auth/login")) {
        return jsonResponse({ access_token: "a", refresh_token: "r", expires_in: 900, must_change_pwd: false, user: { ...baseUser, role: serverRole } } satisfies LoginResponse);
      }
      if (url.endsWith("/auth/me")) {
        return jsonResponse({ ...baseUser, role: serverRole, permissions_epoch: 2 });
      }
      return jsonResponse({ items: [] });
    });
    const api = new ApiClient("http://test", fetcher as unknown as typeof fetch);
    await api.login("rep", "Passw0rd!123");
    expect(api.cachedRole).toBe("rep");

    serverRole = "viewer"; // 管理员改权限，服务端立即生效
    expect(api.cachedRole).toBe("rep"); // 本地缓存仍是旧值

    await api.reloadProfile();
    expect(api.cachedRole).toBe("viewer");
  });

  it("test_r016_demoted_field_masked: 被降权后服务端/前端都不再返回内部备注与完整税号", async () => {
    const account = {
      id: "01HX0000000000000000000003",
      name: "Acme",
      industry: "制造",
      level: "C",
      status: "active",
      owner_id: "u1",
      team_id: "t1",
      tax_no: "91310000123456789X",
      internal_note: "secret",
      row_version: 1,
      updated_at: "2026-12-13T00:00:00Z",
    };
    const viewer = sanitizeAccount(account, "viewer");
    expect(viewer.internal_note).toBeUndefined();
    expect(viewer.tax_no).toBe("********");
    expect(viewer.tax_no).not.toContain("56789");
    expect(renderAccountCell(account, "internal_note", "viewer")).toBe("");

    const rep = sanitizeAccount(account, "rep");
    expect(rep.internal_note).toBeUndefined();
    expect(rep.tax_no).toBe("********789X");

    const admin = sanitizeAccount(account, "admin");
    expect(admin.internal_note).toBe("secret");
    expect(admin.tax_no).toBe("91310000123456789X");
  });

  it("test_r016_same_team_masking: rep 看他人客户手机号只留后 4 位", () => {
    expect(maskMobile("13800001234", "rep", true)).toBe("13800001234");
    expect(maskMobile("13800001234", "rep", false)).toBe("********1234");
    expect(maskMobile("13800001234", "viewer", true)).toBe("********");
  });
});
