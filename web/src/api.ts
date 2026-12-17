import { detectLocale, t } from "./i18n";

export const API_BASE_STORAGE_KEY = "crm_api_base";
const DEFAULT_API_BASE = "http://127.0.0.1:8787";

function trimBase(value: string): string {
  return value.trim().replace(/\/+$/, "");
}

/**
 * 解析 API 基地址：
 * 1. 宿主注入（桌面 Linux 内嵌服务、同源反代运行期配置）优先；
 * 2. Windows/Android 在线客户端把用户在登录页填写的地址保存在 localStorage；
 * 3. 最后回退到本机开发服务端。
 *
 * localStorage 只保存服务器地址，不保存 token；token 仍只在内存中。
 */
export function resolveApiBase(): string {
  const injected = (globalThis as { __CRM_API_BASE__?: string }).__CRM_API_BASE__;
  if (typeof injected === "string" && injected.trim()) return trimBase(injected);
  try {
    const saved = globalThis.localStorage?.getItem(API_BASE_STORAGE_KEY);
    if (typeof saved === "string" && saved.trim()) return trimBase(saved);
  } catch {
    // 无 localStorage 的运行环境回退到默认地址。
  }
  return DEFAULT_API_BASE;
}

/** 校验并保存在线客户端的服务器地址；只接受 http(s) URL。 */
export function saveApiBase(value: string): string {
  const normalized = trimBase(value);
  if (!normalized) throw new Error("empty api base");
  const parsed = new URL(normalized);
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error("unsupported api base protocol");
  }
  try {
    globalThis.localStorage?.setItem(API_BASE_STORAGE_KEY, normalized);
  } catch {
    // 保存失败不影响本次登录；下次启动回退默认地址。
  }
  return normalized;
}

/** 在线客户端（非 Linux 内嵌桌面、未被宿主注入地址）才需要/允许配置服务器地址。 */
export function isServerConfigurable(): boolean {
  const injected = (globalThis as { __CRM_API_BASE__?: string }).__CRM_API_BASE__;
  if (typeof injected === "string" && injected.trim()) return false;
  const internals = (globalThis as { __TAURI_INTERNALS__?: { invoke?: unknown } }).__TAURI_INTERNALS__;
  return !!internals && typeof internals.invoke === "function";
}

export interface User {
  id: string;
  login: string;
  display_name: string;
  role: "admin" | "director" | "manager" | "rep" | "viewer";
  scope: "self" | "team" | "team_tree" | "all";
  team_id: string;
  locale: "zh-CN" | "en-US";
  must_change_pwd?: boolean;
}

export interface LoginResponse {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  must_change_pwd: boolean;
  user: User;
}

export interface Account {
  id: string;
  name: string;
  industry: string;
  level: string;
  status: string;
  owner_id: string;
  team_id: string;
  tax_no?: string;
  phone?: string;
  email?: string;
  domain?: string;
  internal_note?: string;
  amount_cents?: number;
  row_version: number;
  updated_at: string;
  _masked?: string[];
  _hidden?: string[];
  [key: string]: unknown;
}

export interface Opportunity {
  id: string;
  code: string;
  name: string;
  account_id: string;
  stage: "S0" | "S1" | "S2" | "S3" | "W" | "L";
  amount_cents?: number;
  currency: string;
  expected_close_date?: string;
  row_version: number;
  _masked?: string[];
  _hidden?: string[];
  custom_values?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface SyncStatus {
  last_sync_at: string | null;
  pending_count: number;
  conflict_count: number;
  metrics_epoch: number;
  server_time: string;
}

export interface Conflict {
  id: string;
  entity: string;
  entity_id: string;
  server_row_version: number;
  client_row_version: number;
  conflict_fields: string[];
  server_fields: Record<string, unknown>;
  client_fields: Record<string, unknown>;
  created_at: string;
}

/** 本地离线写入被服务端拒绝的实体（桌面本地库 sync_entity.state='rejected'）。 */
export interface RejectedItem {
  entity: string;
  entity_id: string;
  state: "rejected";
  last_error: string | null;
  attempts: number;
  remote_row_version: number;
  updated_at: string;
  local_fields: Record<string, unknown>;
}

export type OwnerEntity = "account" | "opportunity" | "contract" | "task";

export interface OwnerTransferInput {
  owner_id: string;
  team_id?: string;
  reason?: string;
  base_row_version?: number;
}

export interface ChartResponse {
  code: string;
  series: unknown;
  [key: string]: unknown;
}

export interface CustomFieldDef {
  id: string;
  entity_type: string;
  field_key: string;
  label: string;
  data_type: string;
  enum_options?: string[] | null;
  required: boolean;
  max_len?: number | null;
  visible_roles: string[];
  editable_roles: string[];
  indexed: boolean;
}

export interface SavedView {
  id: string;
  name: string;
  entity_type: string;
  owner_id: string;
  scope: "private" | "team" | "all";
  filter: { conditions?: Array<{ field: string; op: string; value: unknown }>; custom_fields?: Array<{ key: string; op?: string; value?: unknown }> };
  sort: { field?: string; direction?: "asc" | "desc" };
  columns: string[];
  is_invalid: boolean;
}

export interface Contract {
  id: string;
  contract_no: string;
  title: string;
  account_id: string;
  amount_cents?: number;
  currency: string;
  sign_date?: string;
  status: string;
  row_version: number;
}

export interface DuplicateCandidate {
  account_id: string;
  name: string;
  owner_id: string;
  hit_keys: string[];
  score: number;
}

export interface IdentityUser {
  id: string;
  login: string;
  display_name: string;
}

export interface AttachmentMeta {
  id: string;
  file_name: string;
  mime: string;
  size_bytes: number;
  content_hash: string;
  storage_key: string;
  storage_kind: string;
  is_internal: boolean;
  created_at: string;
}

export interface BatchRowResult {
  id: string;
  ok: boolean;
  message: string;
}

export interface BatchOutcome {
  sync: boolean;
  job_id?: string | null;
  processed: number;
  failed: number;
  results: BatchRowResult[];
}

export type AdminUserStatus = "active" | "disabled" | "locked";
export type AdminLocale = "zh-CN" | "en-US";

/** S9.A1 用户投影（固定白名单，服务端不返回 password_hash 等敏感列）。 */
export interface AdminUser {
  id: string;
  login: string;
  display_name: string;
  email: string;
  role_id: string;
  role_code: string;
  team_id: string;
  team_path: string;
  manager_id: string | null;
  status: AdminUserStatus;
  must_change_pwd: boolean;
  locale: AdminLocale;
  last_login_at: string | null;
  created_at: string;
  updated_at: string;
  row_version: number;
}

export interface AdminSession {
  id: string;
  user_id: string;
  device_id: string | null;
  created_at: string;
  last_seen_at: string | null;
  access_expires_at: string;
  refresh_expires_at: string;
  revoked_at: string | null;
  active: boolean;
}

export interface AdminDevice {
  id: string;
  user_id: string;
  name: string;
  platform: string;
  registered_at: string;
  last_seen_at: string | null;
  revoked_at: string | null;
}

export interface AdminTeam {
  id: string;
  name: string;
  parent_id: string | null;
  leader_id: string | null;
  path: string;
  active: boolean;
  depth: number;
  created_at: string;
  updated_at: string;
  row_version: number;
}

export interface AdminRole {
  id: string;
  code: string;
  name: string;
  scope: "self" | "team" | "team_tree" | "all";
  is_system: boolean;
}

export interface AdminAudit {
  id: string;
  at: string;
  actor_id: string;
  actor_device: string;
  action: string;
  entity_type: string | null;
  entity_id: string | null;
  field_changes: unknown;
  result: string;
  reason: string | null;
}

export interface AdminCreateUserInput {
  login: string;
  display_name: string;
  email: string;
  role_id: string;
  team_id: string;
  manager_id?: string | null;
  locale?: AdminLocale;
}

export interface AdminUpdateUserPatch {
  display_name?: string;
  email?: string;
  locale?: AdminLocale;
  role_id?: string;
  team_id?: string;
  status?: AdminUserStatus;
  manager_id?: string | null;
}

export interface AdminCreateTeamInput {
  name: string;
  parent_id?: string | null;
  leader_id?: string | null;
  active?: boolean;
}

export interface AdminUpdateTeamPatch {
  name?: string;
  parent_id?: string | null;
  leader_id?: string | null;
  active?: boolean;
}

export class ApiError extends Error {
  status: number;
  code: string;
  details?: unknown;
  constructor(status: number, code: string, message: string, details?: unknown) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

/** Web 端只把 token 放内存（不写 localStorage），避免 XSS 持久化窃取。 */
export class ApiClient {
  baseUrl: string;
  accessToken: string | null = null;
  refreshToken: string | null = null;
  user: User | null = null;
  /** 本地权限缓存：服务端权限变更后不会自动刷新，必须重新登录（R-016）。 */
  cachedRole: User["role"] | null = null;
  cachedScope: User["scope"] | null = null;

  constructor(
    baseUrl = resolveApiBase(),
    private fetcher: typeof fetch = (input, init) => fetch(input, init),
  ) {
    this.baseUrl = baseUrl.replace(/\/$/, "");
  }

  async login(login: string, password: string): Promise<LoginResponse> {
    const res = await this.fetcher(`${this.baseUrl}/auth/login`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ login, password }),
    });
    const body = await res.json();
    if (!res.ok) throw new ApiError(res.status, body.error ?? "UNKNOWN", body.message ?? "login failed", body.details);
    const out = body as LoginResponse;
    this.accessToken = out.access_token;
    this.refreshToken = out.refresh_token;
    this.user = out.user;
    this.cachedRole = out.user.role;
    this.cachedScope = out.user.scope;
    return out;
  }

  /** 重新登录后刷新本地缓存；仅 token 刷新不刷新角色。 */
  async reloadProfile(): Promise<User> {
    const me = (await this.request("/auth/me")) as User & { permissions_epoch: number };
    this.user = me;
    this.cachedRole = me.role;
    this.cachedScope = me.scope;
    return me;
  }

  async request(path: string, init: RequestInit = {}, retry = true): Promise<unknown> {
    const headers = new Headers(init.headers ?? {});
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    if (init.body && !(init.body instanceof FormData) && !headers.has("Content-Type")) headers.set("Content-Type", "application/json");
    const res = await this.fetcher(`${this.baseUrl}${path}`, { ...init, headers });
    if (res.status === 401 && retry && this.refreshToken) {
      const refreshed = await this.tryRefresh();
      if (refreshed) return this.request(path, init, false);
    }
    const text = await res.text();
    const body = text ? JSON.parse(text) : {};
    if (!res.ok) throw new ApiError(res.status, body.error ?? "UNKNOWN", body.message ?? "request failed", body.details);
    return body;
  }

  async tryRefresh(): Promise<boolean> {
    try {
      const res = await this.fetcher(`${this.baseUrl}/auth/refresh`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ refresh_token: this.refreshToken }),
      });
      if (!res.ok) return false;
      const body = await res.json();
      this.accessToken = body.access_token;
      this.refreshToken = body.refresh_token;
      return true;
    } catch {
      return false;
    }
  }

  async logout(): Promise<void> {
    try {
      await this.request("/auth/logout", { method: "POST" });
    } finally {
      this.accessToken = null;
      this.refreshToken = null;
      this.user = null;
      this.cachedRole = null;
      this.cachedScope = null;
    }
  }

  async listAccounts(limit?: number): Promise<Account[]> {
    const query = limit ? `?limit=${encodeURIComponent(String(limit))}` : "";
    const body = (await this.request(`/accounts${query}`)) as { items: Account[] };
    return body.items;
  }

  async createAccount(input: Record<string, unknown>): Promise<{ status: string; account?: Account; candidates?: DuplicateCandidate[] }> {
    return (await this.request("/accounts", { method: "POST", body: JSON.stringify(input) })) as { status: string; account?: Account; candidates?: DuplicateCandidate[] };
  }

  async updateAccount(id: string, patch: Record<string, unknown>, expectedRowVersion?: number): Promise<Account> {
    return (await this.request(`/accounts/${id}`, {
      method: "PATCH",
      body: JSON.stringify({ patch, expected_row_version: expectedRowVersion }),
    })) as Account;
  }

  async listOpportunities(): Promise<Opportunity[]> {
    return ((await this.request("/opportunities")) as { items: Opportunity[] }).items;
  }

  async listContracts(): Promise<Contract[]> {
    return ((await this.request("/contracts")) as { items: Contract[] }).items;
  }

  async transitionContract(id: string, to: string, terminateReason?: string): Promise<Contract> {
    return (await this.request(`/contracts/${id}/transition`, {
      method: "POST",
      body: JSON.stringify({ to, terminate_reason: terminateReason }),
    })) as Contract;
  }

  /** 身份下行投影（任何已登录用户可读）：用于把 owner_id 显示为姓名。 */
  async listIdentityUsers(): Promise<IdentityUser[]> {
    const page = (await this.request("/sync/identity?since=0")) as {
      users?: Array<{ entity_id: string; fields?: { id?: string; login?: string; display_name?: string } }>;
    };
    const latest = new Map<string, IdentityUser>();
    for (const item of page.users ?? []) {
      const id = item.fields?.id ?? item.entity_id;
      if (!id) continue;
      latest.set(id, {
        id,
        login: String(item.fields?.login ?? ""),
        display_name: String(item.fields?.display_name ?? item.fields?.login ?? ""),
      });
    }
    return [...latest.values()];
  }

  async transitionOpportunity(id: string, to: string, reason?: string, winLossReason?: string): Promise<Opportunity> {
    return (await this.request(`/opportunities/${id}/transition`, {
      method: "POST",
      body: JSON.stringify({ to, reason, win_loss_reason: winLossReason }),
    })) as Opportunity;
  }

  async syncStatus(): Promise<SyncStatus> {
    return (await this.request("/sync/status")) as SyncStatus;
  }

  async listConflicts(): Promise<Conflict[]> {
    return ((await this.request("/conflicts")) as { items: Conflict[] }).items;
  }

  async resolveConflict(id: string, resolution: string, fields?: Record<string, unknown>): Promise<void> {
    await this.request(`/conflicts/${id}/resolve`, { method: "POST", body: JSON.stringify({ resolution, fields }) });
  }

  /** 归属转交：唯一可写 owner_id/team_id 的在线入口。 */
  async transferOwner(entity: OwnerEntity, id: string, input: OwnerTransferInput): Promise<Record<string, unknown>> {
    const segment = { account: "accounts", opportunity: "opportunities", contract: "contracts", task: "tasks" }[entity];
    return (await this.request(`/${segment}/${id}/owner`, { method: "PATCH", body: JSON.stringify(input) })) as Record<string, unknown>;
  }

  /** 被服务端拒绝的离线写入：可见、可重试、可放弃并拉 server 版本。 */
  async listRejected(): Promise<RejectedItem[]> {
    return ((await this.request("/sync/rejected")) as { items: RejectedItem[] }).items;
  }

  async retryRejected(entity: string, entityId: string): Promise<void> {
    await this.request(`/sync/rejected/${entity}/${entityId}/retry`, { method: "POST" });
  }

  async discardRejected(entity: string, entityId: string): Promise<void> {
    await this.request(`/sync/rejected/${entity}/${entityId}/discard`, { method: "POST" });
  }

  async metrics(start: string, end: string): Promise<unknown> {
    return this.request(`/metrics?start=${encodeURIComponent(start)}&end=${encodeURIComponent(end)}`);
  }

  async chart(code: string, start: string, end: string): Promise<ChartResponse> {
    return (await this.request(`/charts/${encodeURIComponent(code)}?start=${encodeURIComponent(start)}&end=${encodeURIComponent(end)}`)) as ChartResponse;
  }

  async changePassword(oldPassword: string, newPassword: string): Promise<void> {
    await this.request("/auth/change-password", { method: "POST", body: JSON.stringify({ old_password: oldPassword, new_password: newPassword }) });
  }

  async createSavedView(input: { name: string; entity_type: string; scope: string; filter: unknown; sort: unknown; columns: unknown }): Promise<unknown> {
    return this.request("/views", { method: "POST", body: JSON.stringify(input) });
  }

  async listSavedViews(entityType = "account"): Promise<SavedView[]> {
    return ((await this.request(`/views?entity_type=${encodeURIComponent(entityType)}`)) as { items: SavedView[] }).items;
  }

  async searchAccounts(q: string): Promise<{ items: Account[]; degraded: boolean; took_ms: number; hint?: string | null }> {
    return (await this.request(`/search?q=${encodeURIComponent(q)}`)) as { items: Account[]; degraded: boolean; took_ms: number; hint?: string | null };
  }

  async listCustomFields(entityType = "account"): Promise<CustomFieldDef[]> {
    return ((await this.request(`/custom-fields?entity_type=${encodeURIComponent(entityType)}`)) as { items: CustomFieldDef[] }).items;
  }

  async createCustomField(input: Record<string, unknown>): Promise<CustomFieldDef> {
    return (await this.request("/custom-fields", { method: "POST", body: JSON.stringify(input) })) as CustomFieldDef;
  }

  async deleteCustomField(id: string): Promise<void> {
    await this.request(`/custom-fields/${id}`, { method: "DELETE" });
  }

  async setCustomFieldValue(fieldId: string, entityId: string, value: unknown): Promise<void> {
    await this.request(`/custom-fields/${fieldId}/values`, { method: "POST", body: JSON.stringify({ entity_id: entityId, value }) });
  }

  async listAttachments(entityType: string, entityId: string): Promise<AttachmentMeta[]> {
    return ((await this.request(`/attachments?entity_type=${encodeURIComponent(entityType)}&entity_id=${encodeURIComponent(entityId)}`)) as { items: AttachmentMeta[] }).items;
  }

  async uploadAttachment(entityType: string, entityId: string, file: File, isInternal = false): Promise<AttachmentMeta> {
    const form = new FormData();
    form.set("entity_type", entityType);
    form.set("entity_id", entityId);
    form.set("file_name", file.name);
    form.set("mime", file.type || "application/octet-stream");
    form.set("is_internal", isInternal ? "1" : "0");
    form.set("file", file);
    return (await this.request("/blob", { method: "POST", body: form })) as AttachmentMeta;
  }

  async downloadAttachment(id: string): Promise<Blob> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/blob/${encodeURIComponent(id)}`, { headers });
    if (!res.ok) throw new ApiError(res.status, "BLOB_FAILED", t(detectLocale(), "error.blobFailed"));
    return res.blob();
  }

  async importPreview(input: { file_name: string; file_hash: string; entity_type: string; csv_base64: string; mapping: unknown; dup_strategy?: string }): Promise<{ batch_id: string; total_rows: number; ok_rows: number; error_rows: number; errors: unknown[]; reused_mapping: boolean; aborted: boolean; message: string }> {
    return (await this.request("/import/preview", { method: "POST", body: JSON.stringify(input) })) as { batch_id: string; total_rows: number; ok_rows: number; error_rows: number; errors: unknown[]; reused_mapping: boolean; aborted: boolean; message: string };
  }

  async importCommit(batchId: string, csvBase64: string): Promise<unknown> {
    return this.request(`/import/${encodeURIComponent(batchId)}/commit`, { method: "POST", body: JSON.stringify({ csv_base64: csvBase64 }) });
  }

  async importErrors(batchId: string): Promise<string> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/import/${encodeURIComponent(batchId)}/errors.csv`, { headers });
    if (!res.ok) throw new ApiError(res.status, "IMPORT_ERRORS_FAILED", t(detectLocale(), "error.importErrorsFailed"));
    return res.text();
  }

  async runBatch(ids: string[], action: Record<string, unknown>): Promise<BatchOutcome> {
    return (await this.request("/batch", { method: "POST", body: JSON.stringify({ ids, action }) })) as BatchOutcome;
  }

  async listTags(scope = "account"): Promise<Array<{ id: string; name: string; color: string }>> {
    return ((await this.request(`/tags?scope=${encodeURIComponent(scope)}`)) as { items: Array<{ id: string; name: string; color: string }> }).items;
  }

  /** 导出只拿裁剪后的 CSV；不在前端重新拼装敏感字段。
   * 返回 Blob 以保留服务端 UTF-8 BOM（`Response.text()` 会吞掉 BOM）。 */
  async downloadAccountsCsv(viewId: string, includeAttachments = false, confirmed = false): Promise<Blob> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/export/accounts.csv?view_id=${viewId}${includeAttachments ? "&include_attachments=1" : ""}${confirmed ? "&confirm=1" : ""}`, { headers });
    if (!res.ok) throw new ApiError(res.status, "EXPORT_FAILED", t(detectLocale(), "error.exportFailed"));
    return new Blob([await res.arrayBuffer()], { type: "text/csv;charset=utf-8" });
  }

  async downloadAccountsXlsx(viewId: string, includeAttachments = false, confirmed = false): Promise<Blob> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/export/accounts.xlsx?view_id=${viewId}${includeAttachments ? "&include_attachments=1" : ""}${confirmed ? "&confirm=1" : ""}`, { headers });
    if (!res.ok) throw new ApiError(res.status, "EXPORT_FAILED", t(detectLocale(), "error.exportFailed"));
    return new Blob([await res.arrayBuffer()], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
  }

  // -------------------------------------------------------------------------
  // S9.A1 admin API（全部走统一 this.request，UI 不直接 fetch/拼 SQL）
  // -------------------------------------------------------------------------

  async listUsers(params: { q?: string; status?: string; team_id?: string; limit?: number; cursor?: string } = {}): Promise<{ items: AdminUser[]; next_cursor: string | null }> {
    const qs = new URLSearchParams();
    if (params.q) qs.set("q", params.q);
    if (params.status) qs.set("status", params.status);
    if (params.team_id) qs.set("team_id", params.team_id);
    if (params.limit !== undefined) qs.set("limit", String(params.limit));
    if (params.cursor) qs.set("cursor", params.cursor);
    const query = qs.toString();
    return (await this.request(`/admin/users${query ? `?${query}` : ""}`)) as { items: AdminUser[]; next_cursor: string | null };
  }

  async createUser(input: AdminCreateUserInput): Promise<{ user: AdminUser; temp_password: string; must_change_pwd: boolean }> {
    return (await this.request("/admin/users", { method: "POST", body: JSON.stringify(input) })) as { user: AdminUser; temp_password: string; must_change_pwd: boolean };
  }

  async getUser(id: string): Promise<{ user: AdminUser; sessions: AdminSession[]; devices: AdminDevice[]; last_audit: AdminAudit | null }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}`)) as { user: AdminUser; sessions: AdminSession[]; devices: AdminDevice[]; last_audit: AdminAudit | null };
  }

  async updateUser(id: string, patch: AdminUpdateUserPatch): Promise<{ user: AdminUser; permissions_epoch: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}`, { method: "PATCH", body: JSON.stringify(patch) })) as { user: AdminUser; permissions_epoch: number };
  }

  async setUserStatus(id: string, status: "active" | "disabled"): Promise<{ user: AdminUser; permissions_epoch: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}/status`, { method: "POST", body: JSON.stringify({ status }) })) as { user: AdminUser; permissions_epoch: number };
  }

  async resetPassword(id: string): Promise<{ temp_password: string; must_change_pwd: boolean; revoked_sessions: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}/reset-password`, { method: "POST" })) as { temp_password: string; must_change_pwd: boolean; revoked_sessions: number };
  }

  async unlockUser(id: string): Promise<{ user: AdminUser; permissions_epoch: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}/unlock`, { method: "POST" })) as { user: AdminUser; permissions_epoch: number };
  }

  async revokeSessions(id: string, input: { session_id?: string; all?: boolean }): Promise<{ revoked: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}/sessions/revoke`, { method: "POST", body: JSON.stringify(input) })) as { revoked: number };
  }

  async revokeDevice(id: string, deviceId: string): Promise<{ revoked: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}/devices/${encodeURIComponent(deviceId)}`, { method: "DELETE" })) as { revoked: number };
  }

  async deleteUser(id: string): Promise<{ deleted: boolean; permissions_epoch: number }> {
    return (await this.request(`/admin/users/${encodeURIComponent(id)}`, { method: "DELETE" })) as { deleted: boolean; permissions_epoch: number };
  }

  async listTeams(): Promise<AdminTeam[]> {
    return ((await this.request("/admin/teams")) as { items: AdminTeam[] }).items;
  }

  async createTeam(input: AdminCreateTeamInput): Promise<{ team: AdminTeam; path: string }> {
    return (await this.request("/admin/teams", { method: "POST", body: JSON.stringify(input) })) as { team: AdminTeam; path: string };
  }

  async updateTeam(id: string, patch: AdminUpdateTeamPatch): Promise<{ team: AdminTeam; path: string }> {
    return (await this.request(`/admin/teams/${encodeURIComponent(id)}`, { method: "PATCH", body: JSON.stringify(patch) })) as { team: AdminTeam; path: string };
  }

  async listRoles(): Promise<AdminRole[]> {
    return ((await this.request("/admin/roles")) as { items: AdminRole[] }).items;
  }

  async listAudit(params: { actor_id?: string; action?: string; entity_type?: string; from?: string; to?: string; limit?: number; cursor?: string } = {}): Promise<{ items: AdminAudit[]; next_cursor: string | null }> {
    const qs = new URLSearchParams();
    if (params.actor_id) qs.set("actor_id", params.actor_id);
    if (params.action) qs.set("action", params.action);
    if (params.entity_type) qs.set("entity_type", params.entity_type);
    if (params.from) qs.set("from", params.from);
    if (params.to) qs.set("to", params.to);
    if (params.limit !== undefined) qs.set("limit", String(params.limit));
    if (params.cursor) qs.set("cursor", params.cursor);
    const query = qs.toString();
    return (await this.request(`/admin/audit${query ? `?${query}` : ""}`)) as { items: AdminAudit[]; next_cursor: string | null };
  }
}
