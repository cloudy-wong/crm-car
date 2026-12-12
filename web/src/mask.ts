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
