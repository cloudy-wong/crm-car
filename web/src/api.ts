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

  constructor(baseUrl = "http://127.0.0.1:8787", private fetcher: typeof fetch = fetch) {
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
    if (init.body && !headers.has("Content-Type")) headers.set("Content-Type", "application/json");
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

  async changePassword(oldPassword: string, newPassword: string): Promise<void> {
    await this.request("/auth/change-password", { method: "POST", body: JSON.stringify({ old_password: oldPassword, new_password: newPassword }) });
  }

  async createSavedView(input: { name: string; entity_type: string; scope: string; filter: unknown; sort: unknown; columns: unknown }): Promise<unknown> {
    return this.request("/views", { method: "POST", body: JSON.stringify(input) });
  }

  /** 导出只拿裁剪后的 CSV；不在前端重新拼装敏感字段。 */
  async downloadAccountsCsv(viewId: string, includeAttachments = false): Promise<string> {
    const headers = new Headers();
    if (this.accessToken) headers.set("Authorization", `Bearer ${this.accessToken}`);
    const res = await this.fetcher(`${this.baseUrl}/export/accounts.csv?view_id=${viewId}${includeAttachments ? "&include_attachments=1" : ""}`, { headers });
    if (!res.ok) throw new ApiError(res.status, "EXPORT_FAILED", "export failed");
    return res.text();
  }
}
