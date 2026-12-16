import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AccountDetail, AccountsPage, ConflictCard, LoginPage, NewAccountForm, PipelinePage } from "./App";
import type { Account, ApiClient, Conflict, CustomFieldDef } from "./api";

const ADMIN_USER = {
  id: "01HX0000000000000000000001",
  login: "admin",
  display_name: "管理员",
  role: "admin" as const,
  scope: "all" as const,
  team_id: "01HX0000000000000000000002",
  locale: "zh-CN" as const,
};

const ACCOUNT: Account = {
  id: "01HX0000000000000000000010",
  name: "性能客户000001",
  industry: "制造",
  level: "C",
  status: "active",
  owner_id: ADMIN_USER.id,
  team_id: ADMIN_USER.team_id,
  phone: "13800001234",
  tax_no: "91310000123456789X",
  row_version: 1,
  updated_at: "2026-06-01T00:00:00Z",
};

function fakeApi(overrides: Record<string, unknown> = {}) {
  return {
    cachedRole: "admin",
    cachedScope: "all",
    user: ADMIN_USER,
    listSavedViews: vi.fn(async () => []),
    listCustomFields: vi.fn(async () => []),
    listIdentityUsers: vi.fn(async () => [{ id: ADMIN_USER.id, login: "admin", display_name: "管理员" }]),
    listTags: vi.fn(async () => []),
    listAccounts: vi.fn(async () => []),
    searchAccounts: vi.fn(async () => ({ items: [], degraded: false, took_ms: 1 })),
    listAttachments: vi.fn(async () => []),
    listOpportunities: vi.fn(async () => []),
    listContracts: vi.fn(async () => []),
    ...overrides,
  } as unknown as ApiClient;
}

describe("UI quality remediation F1–F11", () => {
  it("test_f2_loading_then_empty: 请求中显示加载态，成功空数组才显示空态", async () => {
    const api = fakeApi();
    const { container } = render(<AccountsPage api={api} locale="zh-CN" />);
    expect(container.textContent).toContain("加载中");
    await waitFor(() => expect(container.textContent).toContain("暂无客户"));
    expect(container.textContent).not.toContain("加载客户失败");
  });

  it("test_f3_load_error_localized_retry: 请求失败显示本地化错误与重试，不显示原始异常", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const api = fakeApi({ listAccounts: vi.fn(async () => { throw new TypeError("Failed to fetch"); }) });
    const { container } = render(<AccountsPage api={api} locale="zh-CN" />);
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("加载客户失败"));
    expect(container.textContent).not.toContain("Failed to fetch");
    expect(screen.getByRole("button", { name: "重试" })).toBeTruthy();
    consoleError.mockRestore();
  });

  it("test_f4_empty_name_validation: 空名称提交显示字段错误且不调用创建接口", async () => {
    const createAccount = vi.fn(async () => ({ status: "created", account: ACCOUNT }));
    const api = fakeApi({ createAccount });
    render(<NewAccountForm api={api} locale="zh-CN" customFields={[]} onCreated={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: "新建客户" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("客户名称长度必须 2–200"));
    expect(createAccount).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText("客户名称"), { target: { value: "合法客户" } });
    fireEvent.click(screen.getByRole("button", { name: "新建客户" }));
    await waitFor(() => expect(createAccount).toHaveBeenCalledTimes(1));
  });

  it("test_f5_f6_detail_business_fields: 详情无原始 JSON/内部 ID，负责人与枚举可读", async () => {
    const api = fakeApi();
    const { container } = render(
      <AccountDetail
        api={api}
        account={ACCOUNT}
        locale="zh-CN"
        ownerNames={{ [ADMIN_USER.id]: "管理员" }}
        onClose={() => undefined}
      />,
    );
    expect(container.querySelector("pre")).toBeNull();
    const text = container.textContent ?? "";
    expect(text).not.toMatch(/owner_id|team_id|origin_device_id|row_version|created_by|updated_by/);
    expect(text).toContain("管理员");
    expect(text).toContain("C 级");
    expect(text).toContain("跟进中");
  });

  it("test_f6_list_readable: 列表负责人不显示 ULID，状态/分级本地化", async () => {
    const api = fakeApi({ listAccounts: vi.fn(async () => [ACCOUNT]) });
    render(<AccountsPage api={api} locale="zh-CN" />);
    await waitFor(() => expect(screen.getByText("性能客户000001")).toBeTruthy());
    await waitFor(() => expect(screen.getAllByText("管理员").length).toBeGreaterThan(0));
    expect(screen.queryByText(ADMIN_USER.id)).toBeNull();
    expect(screen.queryByText("active")).toBeNull();
    expect(screen.getByText("C 级")).toBeTruthy();
  });

  it("test_f9_login_form_enter: 登录是标准表单，提交按钮可触发 onSubmit", () => {
    const onSubmit = vi.fn();
    const { container } = render(<LoginPage locale="zh-CN" error="" onSubmit={onSubmit} />);
    const form = container.querySelector("form");
    expect(form).toBeTruthy();
    const password = container.querySelector('input[type="password"]') as HTMLInputElement;
    fireEvent.change(password, { target: { value: "secret-value" } });
    fireEvent.submit(form as HTMLFormElement);
    expect(onSubmit).toHaveBeenCalledWith("admin", "secret-value");
  });

  it("test_f11_pipeline_header_and_contracts: 商机列语义一致且页面有真实合同入口", async () => {
    const opportunity = {
      id: "01HX0000000000000000000020",
      code: "OPP-1",
      name: "性能商机1",
      account_id: ACCOUNT.id,
      stage: "S0" as const,
      currency: "CNY",
      amount_cents: 1000,
      row_version: 1,
    };
    const contract = {
      id: "01HX0000000000000000000021",
      contract_no: "HT-001",
      title: "年度合同",
      account_id: ACCOUNT.id,
      currency: "CNY",
      amount_cents: 1000,
      status: "draft",
      row_version: 1,
    };
    const api = fakeApi({
      listOpportunities: vi.fn(async () => [opportunity]),
      listContracts: vi.fn(async () => [contract]),
    });
    render(<PipelinePage api={api} locale="zh-CN" />);
    await waitFor(() => expect(screen.getByText("商机名称")).toBeTruthy());
    expect(screen.queryByText("客户名称")).toBeNull();
    expect(screen.getByText("合同")).toBeTruthy();
    expect(screen.getByText("年度合同")).toBeTruthy();
  });
});

describe("契约内缺口组件", () => {
  it("test_br07_field_level_conflict_ui: 展示字段级 diff 并提交逐字段 fields", async () => {
    const conflict: Conflict = {
      id: "01HX0000000000000000000030",
      entity: "account",
      entity_id: ACCOUNT.id,
      server_row_version: 2,
      client_row_version: 1,
      conflict_fields: ["name", "phone"],
      server_fields: { name: "Server Name", phone: "13800000001" },
      client_fields: { name: "Client Name", phone: "13900000002" },
      created_at: "2026-12-17T00:00:00Z",
    };
    const resolveConflict = vi.fn(async () => undefined);
    const api = fakeApi({ resolveConflict });
    render(<ConflictCard api={api} locale="zh-CN" conflict={conflict} onResolved={() => undefined} />);
    expect(screen.getByText("Server Name")).toBeTruthy();
    expect(screen.getByText("Client Name")).toBeTruthy();
    const selects = screen.getAllByRole("combobox");
    fireEvent.change(selects[0], { target: { value: "client" } });
    fireEvent.click(screen.getByRole("button", { name: "按逐字段选择提交" }));
    await waitFor(() =>
      expect(resolveConflict).toHaveBeenCalledWith("01HX0000000000000000000030", "fields", {
        name: "Client Name",
        phone: "13800000001",
      }),
    );
  });

  it("test_r001_custom_field_validation_and_save: 自定义字段按类型校验，合法值随创建保存", async () => {
    const def: CustomFieldDef = {
      id: "01HX0000000000000000000040",
      entity_type: "account",
      field_key: "tier",
      label: "等级",
      data_type: "number",
      enum_options: null,
      required: false,
      indexed: true,
      visible_roles: ["admin"],
      editable_roles: ["admin"],
    };
    const createAccount = vi.fn(async () => ({ status: "created", account: ACCOUNT }));
    const setCustomFieldValue = vi.fn(async () => undefined);
    const api = fakeApi({ createAccount, setCustomFieldValue });
    render(<NewAccountForm api={api} locale="zh-CN" customFields={[def]} onCreated={() => undefined} />);
    fireEvent.change(screen.getByLabelText("客户名称"), { target: { value: "自定义客户" } });
    fireEvent.change(screen.getByLabelText("等级"), { target: { value: "1.5" } });
    fireEvent.click(screen.getByRole("button", { name: "新建客户" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("等级"));
    expect(createAccount).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText("等级"), { target: { value: "3" } });
    fireEvent.click(screen.getByRole("button", { name: "新建客户" }));
    await waitFor(() => expect(setCustomFieldValue).toHaveBeenCalledWith(def.id, ACCOUNT.id, 3));
  });

  it("test_r008_viewer_export_entry_disabled: viewer 导出入口禁用", async () => {
    const api = fakeApi({ cachedRole: "viewer", cachedScope: "all" });
    render(<AccountsPage api={api} locale="zh-CN" />);
    await waitFor(() => expect(screen.getByRole("button", { name: "导出 CSV" })).toBeDisabled());
    expect(screen.getByRole("button", { name: "导出 XLSX" })).toBeDisabled();
  });

  it("test_r009_duplicate_candidates_and_reason: 展示候选差异，override 必填理由", async () => {
    const candidate = { account_id: ACCOUNT.id, name: "重复客户", owner_id: ADMIN_USER.id, hit_keys: ["name"], score: 1 };
    const createAccount = vi
      .fn()
      .mockResolvedValueOnce({ status: "duplicates", candidates: [candidate] })
      .mockResolvedValueOnce({ status: "created", account: ACCOUNT });
    const api = fakeApi({ createAccount });
    render(<NewAccountForm api={api} locale="zh-CN" customFields={[]} onCreated={() => undefined} />);
    fireEvent.change(screen.getByLabelText("客户名称"), { target: { value: "重复客户" } });
    fireEvent.click(screen.getByRole("button", { name: "新建客户" }));
    await waitFor(() => expect(screen.getByText("疑似重复候选（按命中键数降序）")).toBeTruthy());
    expect(screen.getByText("重复客户")).toBeTruthy();
    const override = screen.getByRole("button", { name: /强制新建/ });
    fireEvent.click(override);
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("强制新建必须填写理由"));
    expect(createAccount).toHaveBeenCalledTimes(1);
    fireEvent.change(screen.getByLabelText("强制新建理由"), { target: { value: "人工核实不存在重复" } });
    fireEvent.click(override);
    await waitFor(() => expect(createAccount).toHaveBeenCalledTimes(2));
    expect(createAccount.mock.calls[1][0]).toMatchObject({ override_reason: "人工核实不存在重复" });
  });
});
