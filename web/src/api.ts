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
    baseUrl = (globalThis as { __CRM_API_BASE__?: string }).__CRM_API_BASE__ ?? "http://127.0.0.1:8787",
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

  async listAccounts(): Promise<Account[]> {
    const body = (await this.request("/accounts")) as { items: Account[] };
    return body.items;
  }

  async createAccount(input: Record<string, unknown>): Promise<{ status: string; account?: Account; candidates?: unknown[] }> {
    return (await this.request("/accounts", { method: "POST", body: JSON.stringify(input) })) as { status: string; account?: Account; candidates?: unknown[] };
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
    if (!res.ok) throw new ApiError(res.status, "BLOB_FAILED", "附件下载失败");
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
    if (!res.ok) throw new ApiError(res.status, "IMPORT_ERRORS_FAILED", "错误行下载失败");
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
    if (!res.ok) throw new ApiError(res.status, "EXPORT_FAILED", "export failed");
    return new Blob([await res.arrayBuffer()], { type: "text/csv;charset=utf-8" });
  }

  async downloadAccountsXlsx(viewId: string, includeAttachments = false, confirmed = false): Promise<Blob> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/export/accounts.xlsx?view_id=${viewId}${includeAttachments ? "&include_attachments=1" : ""}${confirmed ? "&confirm=1" : ""}`, { headers });
    if (!res.ok) throw new ApiError(res.status, "EXPORT_FAILED", "export failed");
    return new Blob([await res.arrayBuffer()], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
  }
}
