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

/**
 * 前端防御性裁剪：服务端已经裁剪过，这里只处理"服务端误发"与本地缓存旧权限。
 * 任何情况下都不把内部备注渲染给 rep/viewer。
 */
export function sanitizeAccount(account: Account, role: User["role"]): Account {
  const out: Account = { ...account };
  for (const field of HIDDEN_FIELDS[role] ?? []) {
    delete out[field];
  }
  if (role === "viewer") {
    if (typeof out.tax_no === "string") out.tax_no = "********";
    if (typeof out.phone === "string") out.phone = "********";
  } else if (role === "rep" && typeof out.tax_no === "string" && !out._masked?.includes("tax_no")) {
    out.tax_no = maskTail4(out.tax_no);
  }
  return out;
}

export function maskMobile(mobile: string | undefined, role: User["role"], isOwner: boolean): string {
  if (!mobile) return "";
  if (role === "viewer") return "********";
  if (role === "rep" && !isOwner) return maskTail4(mobile);
  return mobile;
}

export function columnVisible(column: string, role: User["role"]): boolean {
  if (column === "internal_note") return !HIDDEN_FIELDS[role].includes("internal_note");
  return true;
}

export function renderAccountCell(account: Account, column: string, role: User["role"]): string {
  if (column === "internal_note" && HIDDEN_FIELDS[role].includes("internal_note")) return "";
  const safe = sanitizeAccount(account, role);
  const value = safe[column];
  if (value === undefined || value === null) return "";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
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

/** 权限刷新触发点（登录、401、DENIED、epoch 不一致、窗口聚焦 ≥5min）。 */
export type PermissionRefreshTrigger = "login" | "refresh_401" | "denied" | "epoch_mismatch" | "focus";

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
 * 登录/401/DENIED/epoch 不一致立即刷新；窗口聚焦只在距上次刷新 ≥5 分钟时刷新。
 */
export function shouldRefreshPermissions(
  trigger: PermissionRefreshTrigger,
  lastRefreshMs: number,
  nowMs: number = Date.now(),
): boolean {
  if (trigger === "focus") return nowMs - lastRefreshMs >= FOCUS_REFRESH_MS;
  return true;
}

/** 包一层 fetch：401 与 403(DENIED) 后通知调用方刷新快照，不改变原响应。 */
export function permissionAwareFetch(
  onRefresh: (trigger: PermissionRefreshTrigger) => void,
  inner: typeof fetch = globalThis.fetch.bind(globalThis),
): typeof fetch {
  return (async (input: RequestInfo | URL, init?: RequestInit) => {
    const res = await inner(input, init);
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url.endsWith("/auth/refresh")) return res;
    if (res.status === 401) queueMicrotask(() => onRefresh("refresh_401"));
    else if (res.status === 403) queueMicrotask(() => onRefresh("denied"));
    return res;
  }) as typeof fetch;
}
