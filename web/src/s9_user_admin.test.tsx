import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { ApiClient, ApiError, type AdminRole, type AdminTeam, type AdminUser } from "./api";
import { AdminUsers } from "./AdminUsers";
import { resources, t } from "./i18n";

function makeUser(overrides: Partial<AdminUser> = {}): AdminUser {
  return {
    id: "u-admin",
    login: "admin",
    display_name: "Admin User",
    email: "admin@example.com",
    role_id: "r-admin",
    role_code: "admin",
    team_id: "t-root",
    team_path: "/Root",
    manager_id: null,
    status: "active",
    must_change_pwd: false,
    locale: "zh-CN",
    last_login_at: "2026-12-01T00:00:00Z",
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
    row_version: 1,
    ...overrides,
  };
}

function makeTeam(overrides: Partial<AdminTeam> = {}): AdminTeam {
  return {
    id: "t-root",
    name: "Root",
    parent_id: null,
    leader_id: null,
    path: "/Root",
    active: true,
    depth: 1,
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
    row_version: 1,
    ...overrides,
  };
}

function makeRole(overrides: Partial<AdminRole> = {}): AdminRole {
  return {
    id: "r-admin",
    code: "admin",
    name: "Admin",
    scope: "all",
    is_system: true,
    ...overrides,
  };
}

function makeApi(
  options: {
    pageItems?: AdminUser[];
    activeItems?: AdminUser[];
    nextCursor?: string | null;
    overrides?: Record<string, unknown>;
  } = {},
) {
  const pageItems = options.pageItems ?? [makeUser()];
  const activeItems = options.activeItems ?? pageItems;
  return {
    cachedRole: "admin",
    listUsers: vi.fn(async (params: { status?: string; cursor?: string } = {}) => {
      if (params.status === "active") return { items: activeItems, next_cursor: null };
      return { items: pageItems, next_cursor: options.nextCursor ?? null };
    }),
    listTeams: vi.fn(async () => [makeTeam()]),
    listRoles: vi.fn(async () => [makeRole(), makeRole({ id: "r-rep", code: "rep", name: "Rep", scope: "self", is_system: false })]),
    getUser: vi.fn(async (id: string) => ({
      user: pageItems.find((item) => item.id === id) ?? makeUser({ id }),
      sessions: [],
      devices: [],
      last_audit: null,
    })),
    createUser: vi.fn(async () => ({
      user: makeUser({ id: "u-new", login: "newrep", display_name: "New Rep" }),
      temp_password: "TempPass12345678",
      must_change_pwd: true,
    })),
    updateUser: vi.fn(async () => ({ user: makeUser(), permissions_epoch: 2 })),
    setUserStatus: vi.fn(async () => ({ user: makeUser({ status: "disabled" }), permissions_epoch: 2 })),
    resetPassword: vi.fn(async () => ({ temp_password: "ResetPass1234567", must_change_pwd: true, revoked_sessions: 3 })),
    unlockUser: vi.fn(async () => ({ user: makeUser(), permissions_epoch: 2 })),
    revokeSessions: vi.fn(async () => ({ revoked: 1 })),
    revokeDevice: vi.fn(async () => ({ revoked: 1 })),
    deleteUser: vi.fn(async () => ({ deleted: true, permissions_epoch: 2 })),
    listAudit: vi.fn(async () => ({ items: [], next_cursor: null })),
    ...options.overrides,
  };
}

type FakeApi = ReturnType<typeof makeApi>;

function renderAdmin(api: FakeApi, locale: "zh-CN" | "en-US" = "zh-CN") {
  return render(<AdminUsers api={api as unknown as ApiClient} locale={locale} />);
}

async function waitForRoles(api: FakeApi) {
  await waitFor(() => expect(api.listRoles).toHaveBeenCalled());
  await waitFor(() => expect((screen.getByTestId("admin-create-role") as HTMLSelectElement).options.length).toBe(2));
}

async function fillCreateForm() {
  fireEvent.change(screen.getByTestId("admin-create-login"), { target: { value: "newrep" } });
  fireEvent.change(screen.getByTestId("admin-create-display-name"), { target: { value: "New Rep" } });
  fireEvent.change(screen.getByTestId("admin-create-email"), { target: { value: "new@example.com" } });
  fireEvent.change(screen.getByTestId("admin-create-role"), { target: { value: "r-rep" } });
  fireEvent.change(screen.getByTestId("admin-create-team"), { target: { value: "t-root" } });
  await waitFor(() => expect(screen.getByTestId("admin-create-submit")).not.toBeDisabled());
  fireEvent.click(screen.getByTestId("admin-create-submit"));
}

describe("S9.A2 用户管理 UI", () => {
  it("s9_a2_admin_ui_ok: admin 列表渲染 7 列 + 建号成功弹层显示 temp_password", async () => {
    const api = makeApi({ pageItems: [makeUser()] });
    const { container } = renderAdmin(api);

    await waitFor(() => expect(api.listUsers).toHaveBeenCalled());
    await waitFor(() => expect(container.querySelectorAll("thead th").length).toBe(8));
    const headers = Array.from(container.querySelectorAll("thead th")).map((th) => th.textContent);
    expect(headers.slice(0, 7)).toEqual([
      t("zh-CN", "admin.col.login"),
      t("zh-CN", "admin.col.displayName"),
      t("zh-CN", "admin.col.role"),
      t("zh-CN", "admin.col.team"),
      t("zh-CN", "admin.col.status"),
      t("zh-CN", "admin.col.lastLogin"),
      t("zh-CN", "admin.col.devices"),
    ]);
    expect(container.querySelector(".admin-table tbody td")?.textContent).toBe("admin");
    expect(screen.getByTestId("admin-device-count-u-admin")).toBeTruthy();

    await waitForRoles(api);
    await fillCreateForm();
    await waitFor(() => expect(api.createUser).toHaveBeenCalled());
    expect(api.createUser).toHaveBeenCalledWith(
      expect.objectContaining({ login: "newrep", role_id: "r-rep", team_id: "t-root", locale: "zh-CN" }),
    );
    await waitFor(() => expect(screen.getByText("TempPass12345678")).toBeTruthy());
  });

  it("s9_a2_admin_ui_403: 非 admin 只渲染 403 alert 且不调用任何列表接口", async () => {
    const api = makeApi();
    api.cachedRole = "rep";
    renderAdmin(api);

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("403");
    expect(alert.textContent).toContain(t("zh-CN", "admin.forbidden"));
    await Promise.resolve();
    expect(api.listUsers).not.toHaveBeenCalled();
    expect(api.listTeams).not.toHaveBeenCalled();
    expect(api.listRoles).not.toHaveBeenCalled();
    expect(screen.queryByText("admin@example.com")).toBeNull();
  });

  it("create_temp_password_once: 关闭弹层后临时密码从 DOM 消失", async () => {
    const api = makeApi();
    renderAdmin(api);
    await waitForRoles(api);
    await fillCreateForm();
    const password = "TempPass12345678";
    await waitFor(() => expect(screen.getByText(password)).toBeTruthy());
    fireEvent.click(screen.getByTestId("admin-modal-close"));
    await waitFor(() => expect(screen.queryByText(password)).toBeNull());
    expect(screen.queryByTestId("admin-modal-backdrop")).toBeNull();
  });

  it("reset_revoke_modal: 重置密码弹层显示 revoked_sessions=3", async () => {
    const api = makeApi();
    renderAdmin(api);
    const resetButton = await screen.findByTestId("admin-reset-u-admin");
    fireEvent.click(resetButton);
    await waitFor(() => expect(api.resetPassword).toHaveBeenCalledWith("u-admin"));
    const revoked = await screen.findByTestId("admin-revoked-sessions");
    expect(revoked.textContent).toContain("3");
    const temp = screen.getByTestId("admin-temp-password");
    expect(temp.textContent).toBe("ResetPass1234567");
  });

  it("last_admin_disabled: 唯一 active admin 的禁用/降级/删除按钮 disabled 且 title=E_LAST_ADMIN", async () => {
    const admin = makeUser();
    const api = makeApi({ pageItems: [admin], activeItems: [admin] });
    renderAdmin(api);

    for (const action of ["admin-status", "admin-demote", "admin-delete"]) {
      const button = await screen.findByTestId(`${action}-u-admin`);
      await waitFor(() => expect(button).toBeDisabled());
      expect(button).toHaveAttribute("title", "E_LAST_ADMIN");
    }
  });

  it("last_admin_409_fallback: 服务端 409 兜底展示 details.reason=E_LAST_ADMIN", async () => {
    const admin = makeUser();
    const otherAdmin = makeUser({ id: "u-admin-2", login: "admin2" });
    const api = makeApi({
      pageItems: [admin],
      activeItems: [admin, otherAdmin],
      overrides: {
        setUserStatus: vi.fn(async () => {
          throw new ApiError(409, "CONFLICT", "cannot disable last admin", { reason: "E_LAST_ADMIN" });
        }),
      },
    });
    renderAdmin(api);

    const button = await screen.findByTestId("admin-status-u-admin");
    await waitFor(() => expect(button).not.toBeDisabled());
    fireEvent.click(button);
    await waitFor(() => expect(api.setUserStatus).toHaveBeenCalled());
    const banner = await screen.findByTestId("admin-error");
    expect(banner.textContent).toContain("CONFLICT");
    expect(banner.textContent).toContain("E_LAST_ADMIN");
  });

  it("errors_details_reason: 422 E_DUP_LOGIN 同时展示 error/message/reason", async () => {
    const api = makeApi({
      overrides: {
        createUser: vi.fn(async () => {
          throw new ApiError(422, "VALIDATION", "login already exists", { reason: "E_DUP_LOGIN" });
        }),
      },
    });
    renderAdmin(api);
    await waitForRoles(api);
    await fillCreateForm();
    const banner = await screen.findByTestId("admin-error");
    expect(banner.textContent).toContain("VALIDATION");
    expect(banner.textContent).toContain("login already exists");
    expect(banner.textContent).toContain("E_DUP_LOGIN");
  });

  it("list_filter: q/status 进入 listUsers 参数，下一页携带 cursor", async () => {
    const api = makeApi({ pageItems: [], nextCursor: "C2" });
    api.listUsers = vi.fn(async (params: { status?: string; limit?: number; cursor?: string } = {}) => {
      if (params.status === "active" && params.limit === 200) return { items: [], next_cursor: null };
      return { items: [], next_cursor: params.cursor ? null : "C2" };
    });
    renderAdmin(api);
    await waitFor(() => expect(api.listUsers).toHaveBeenCalled());

    fireEvent.change(screen.getByTestId("admin-filter-q"), { target: { value: "ali" } });
    fireEvent.change(screen.getByTestId("admin-filter-status"), { target: { value: "active" } });
    fireEvent.click(screen.getByTestId("admin-apply-filter"));

    await waitFor(() =>
      expect(api.listUsers).toHaveBeenCalledWith(expect.objectContaining({ q: "ali", status: "active", limit: 50 })),
    );
    const next = screen.getByTestId("admin-next");
    await waitFor(() => expect(next).not.toBeDisabled());
    fireEvent.click(next);
    await waitFor(() => expect(api.listUsers).toHaveBeenCalledWith(expect.objectContaining({ cursor: "C2" })));
  });

  it("i18n_zh_en: admin.* 键 zh/en 均存在且不同；en-US 渲染英文", async () => {
    const keys = [
      "admin.title",
      "admin.tabUsers",
      "admin.tabCustomFields",
      "admin.forbidden",
      "admin.col.login",
      "admin.col.role",
      "admin.filter.apply",
      "admin.create.title",
      "admin.create.submit",
      "admin.edit.title",
      "admin.edit.save",
      "admin.disable",
      "admin.enable",
      "admin.demote",
      "admin.delete",
      "admin.unlock",
      "admin.reset",
      "admin.copy",
      "admin.close",
      "admin.delete.confirm",
      "admin.revokedSessions",
    ];
    for (const key of keys) {
      expect(resources["zh-CN"][key]).toBeTruthy();
      expect(resources["en-US"][key]).toBeTruthy();
      expect(resources["zh-CN"][key]).not.toBe(resources["en-US"][key]);
    }
    const api = makeApi();
    renderAdmin(api, "en-US");
    await waitFor(() => expect(screen.getByText("User management")).toBeTruthy());
    expect(screen.getByText("Create user")).toBeTruthy();
    expect(screen.getByText(t("en-US", "admin.col.devices"))).toBeTruthy();
  });

  it("no_direct_sql_fetch: 组件无 fetch/SQL，api.ts 的 admin 路径全走 this.request", () => {
    const root = join(process.cwd(), "src");
    const selectToken = ["SEL", "ECT"].join("");
    for (const file of ["AdminUsers.tsx", "App.tsx"]) {
      const source = readFileSync(join(root, file), "utf8");
      expect(source, `${file} calls fetch`).not.toMatch(/fetch\s*\(/);
      expect(source, `${file} uses XMLHttpRequest`).not.toContain("XMLHttpRequest");
      expect(source, `${file} embeds ${selectToken}`).not.toMatch(new RegExp(`${selectToken}\\s`));
      expect(source.toLowerCase(), `${file} mentions sqlite`).not.toContain("sqlite");
    }

    const apiSource = readFileSync(join(root, "api.ts"), "utf8");
    const start = apiSource.indexOf("async listUsers");
    const region = apiSource.slice(start, apiSource.lastIndexOf("}"));
    expect(start).toBeGreaterThan(-1);
    expect(region).not.toMatch(/fetch\s*\(/);
    expect(region).not.toContain("this.fetcher");
    const methods = [
      "listUsers",
      "createUser",
      "getUser",
      "updateUser",
      "setUserStatus",
      "resetPassword",
      "unlockUser",
      "revokeSessions",
      "revokeDevice",
      "deleteUser",
      "listTeams",
      "createTeam",
      "updateTeam",
      "listRoles",
      "listAudit",
    ];
    const starts = methods.map((name) => region.indexOf(`async ${name}(`));
    for (let index = 0; index < methods.length; index += 1) {
      expect(starts[index], `${methods[index]} missing`).toBeGreaterThan(-1);
      const end = index + 1 < methods.length ? starts[index + 1] : region.length;
      expect(region.slice(starts[index], end)).toContain("this.request");
    }
    for (const path of ["/admin/users", "/admin/teams", "/admin/roles", "/admin/audit"]) {
      expect(region).toContain(path);
    }
  });
});
