import type { Account, User } from "./api";

const HIDDEN_FIELDS: Record<User["role"], string[]> = {
  admin: [],
  director: [],
  manager: [],
  rep: ["internal_note"],
  viewer: ["internal_note"],
};

export function maskTail4(raw: string | undefined): string {
  if (!raw) return "";
  const chars = Array.from(raw);
  if (chars.length <= 4) return "********";
  return `********${chars.slice(-4).join("")}`;
}

export type PermissionFields = Record<string, PermissionFieldMode>;

/**
 * 前端防御性裁剪：服务端已经裁剪过，这里只处理"服务端误发"与本地缓存旧权限。
 * 传入快照 `fields` 时按其口径（full/tail4/masked/hidden/owner_full_*），
 * 未传入时退回角色默认值（兼容无快照的旧 server 与既有单测）。
 */
export function sanitizeAccount(
  account: Account,
  role: User["role"],
  fields?: PermissionFields | null,
): Account {
  const out: Account = { ...account };
  if (isFieldHidden("internal_note", role, fields)) {
    delete out.internal_note;
  }
  if (typeof out.tax_no === "string") {
    const mode = fields?.tax_no;
    if (mode === "hidden") {
      delete out.tax_no;
    } else if (mode === "masked") {
      out.tax_no = "********";
    } else if (mode === "tail4") {
      if (!out._masked?.includes("tax_no")) out.tax_no = maskTail4(out.tax_no);
    } else if (!mode) {
      // 无快照：保持既有角色默认值。
      if (role === "viewer") out.tax_no = "********";
      else if (role === "rep" && !out._masked?.includes("tax_no")) out.tax_no = maskTail4(out.tax_no);
    }
  }
  // account.phone 是客户字段，不是联系人 mobile：不得套用 `fields.mobile`。
  // server 行带 `_masked` 时保持其值不变（不二次裁剪、不误解锁）；否则原样展示。
  // 详情表单保存时只提交用户实际改动的字段（见 AccountDetail），避免把掩码写回。
  return out;
}

export function maskMobile(
  mobile: string | undefined,
  role: User["role"],
  ownerFullAllowed: boolean,
  fields?: PermissionFields | null,
): string {
  if (!mobile) return "";
  const masked = applyMaskMode(mobile, fields?.mobile, role, ownerFullAllowed);
  if (masked === undefined) return "********";
  return masked;
}

/**
 * owner_full* 判定：必须是本人负责 **且** 记录在 scope 内（复刻 server `scope_allows`）。
 * team_tree 本地没有团队 path，只能确认同 team；子树记录按保守值处理（不放宽）。
 */
export function ownerFullAllowed(
  account: Pick<Account, "owner_id" | "team_id">,
  user: Pick<User, "id" | "scope" | "team_id"> | null | undefined,
): boolean {
  if (!user || account.owner_id !== user.id) return false;
  switch (user.scope) {
    case "all":
    case "self":
      return true;
    case "team":
    case "team_tree":
      return account.team_id === user.team_id;
    default:
      return false;
  }
}

function isFieldHidden(field: string, role: User["role"], fields?: PermissionFields | null): boolean {
  const mode = fields?.[field];
  if (mode) return mode === "hidden";
  return HIDDEN_FIELDS[role]?.includes(field) ?? false;
}

/**
 * 按快照能力位裁剪一个值；返回 undefined 表示字段应整体移除。
 * 无法用单值表达的实体差异（合同金额 vs 商机金额）由 `local_field_mode`/实体规则处理。
 */
function applyMaskMode(
  raw: string,
  mode: PermissionFieldMode | undefined,
  role: User["role"],
  ownerFullAllowed: boolean,
): string | undefined {
  if (mode === "hidden") return undefined;
  if (mode === "masked") return "********";
  if (mode === "tail4") return maskTail4(raw);
  if (mode === "full") return raw;
  if (mode === "owner_full_otherwise_tail4") return ownerFullAllowed ? raw : maskTail4(raw);
  if (mode === "owner_full_otherwise_hidden") return ownerFullAllowed ? raw : undefined;

  // 无快照：既有角色默认值（viewer 手机为全掩码，历史口径）。
  if (role === "viewer") return "********";
  if (role === "rep" && !ownerFullAllowed) return maskTail4(raw);
  return raw;
}

export function columnVisible(column: string, role: User["role"], fields?: PermissionFields | null): boolean {
  if (column === "internal_note") return !isFieldHidden("internal_note", role, fields);
  return true;
}

export function renderAccountCell(
  account: Account,
  column: string,
  role: User["role"],
  fields?: PermissionFields | null,
): string {
  if (column === "internal_note" && isFieldHidden("internal_note", role, fields)) return "";
  const safe = sanitizeAccount(account, role, fields);
  const value = safe[column];
  if (value === undefined || value === null) return "";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

export function permissionFieldsOf(
  user: UserWithPermissions | null | undefined,
): PermissionFields | null {
  return permissionSnapshotOf(user)?.permissions.fields ?? null;
}

// ---------------------------------------------------------------------------
// S9.A5 权限快照与刷新
//
// `/auth/me` 是唯一真源：Web/桌面读同一份 `permissions`，不各自硬编码。
// 字段能力位取值见 core/src/rules.rs::field_permissions：
// full / tail4 / masked / hidden / owner_full_otherwise_tail4 / owner_full_otherwise_hidden。
// ---------------------------------------------------------------------------

export type PermissionFieldMode =
  | "full"
  | "tail4"
  | "masked"
  | "hidden"
  | "owner_full_otherwise_tail4"
  | "owner_full_otherwise_hidden";

export interface PermissionSnapshot {
  role: User["role"];
  scope: User["scope"];
  permissions_epoch: number;
  identity_epoch: number;
  permissions: {
    modules_hash: string;
    fields: Record<string, PermissionFieldMode>;
  };
}

/**
 * 权限刷新触发点（登录、401、DENIED、窗口聚焦 ≥5min）。
 * epoch 不一致不单独触发刷新：每次 `/auth/me` 成功后由 `permissionsChanged` 比较检测。
 */
export type PermissionRefreshTrigger = "login" | "refresh_401" | "denied" | "focus";

export const FOCUS_REFRESH_MS = 5 * 60 * 1000;

type UserWithPermissions = User & {
  permissions_epoch?: number;
  identity_epoch?: number;
  permissions?: PermissionSnapshot["permissions"];
};

/** 从 `/auth/me`/登录响应提取统一快照；缺 `permissions` 时返回 null（旧 server）。 */
export function permissionSnapshotOf(user: UserWithPermissions | null | undefined): PermissionSnapshot | null {
  if (!user?.permissions) return null;
  const epoch = user.permissions_epoch ?? user.identity_epoch ?? 0;
  return {
    role: user.role,
    scope: user.scope,
    permissions_epoch: epoch,
    identity_epoch: user.identity_epoch ?? epoch,
    permissions: user.permissions,
  };
}

/** epoch / modules_hash / 字段能力位任一变化即视为快照过期，需要重渲染。 */
export function permissionsChanged(prev: PermissionSnapshot | null, next: PermissionSnapshot | null): boolean {
  if (!prev || !next) return prev !== next;
  return (
    prev.permissions_epoch !== next.permissions_epoch ||
    prev.identity_epoch !== next.identity_epoch ||
    prev.role !== next.role ||
    prev.scope !== next.scope ||
    prev.permissions.modules_hash !== next.permissions.modules_hash ||
    JSON.stringify(prev.permissions.fields) !== JSON.stringify(next.permissions.fields)
  );
}

/**
 * 是否应当刷新权限快照。
 * 登录/401/DENIED 立即刷新；窗口聚焦只在距上次刷新 ≥5 分钟时刷新。
 */
export function shouldRefreshPermissions(
  trigger: PermissionRefreshTrigger,
  lastRefreshMs: number,
  nowMs: number = Date.now(),
): boolean {
  if (trigger === "focus") return nowMs - lastRefreshMs >= FOCUS_REFRESH_MS;
  return true;
}

/**
 * 包一层 fetch：401 与 403(DENIED) 后通知调用方刷新快照，不改变原响应。
 * `/auth/me`、`/auth/refresh`、`/auth/login` 自身不触发，避免刷新回环。
 */
export function permissionAwareFetch(
  onRefresh: (trigger: PermissionRefreshTrigger) => void,
  inner: typeof fetch = globalThis.fetch.bind(globalThis),
): typeof fetch {
  return (async (input: RequestInfo | URL, init?: RequestInit) => {
    const res = await inner(input, init);
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (isAuthRefreshSource(url)) return res;
    if (res.status === 401) queueMicrotask(() => onRefresh("refresh_401"));
    else if (res.status === 403) queueMicrotask(() => onRefresh("denied"));
    return res;
  }) as typeof fetch;
}

function isAuthRefreshSource(url: string): boolean {
  const path = url.split("?")[0];
  return (
    path.endsWith("/auth/me") ||
    path.endsWith("/auth/refresh") ||
    path.endsWith("/auth/login")
  );
}
