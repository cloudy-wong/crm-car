import { useCallback, useEffect, useState } from "react";
import {
  ApiClient,
  ApiError,
  type AdminAudit,
  type AdminDevice,
  type AdminRole,
  type AdminSession,
  type AdminTeam,
  type AdminUser,
} from "./api";
import { formatDate, t, type Locale } from "./i18n";

type ModalState =
  | { kind: "password"; title: string; password: string; revokedSessions?: number }
  | { kind: "edit"; user: AdminUser }
  | { kind: "sessions"; user: AdminUser; sessions: AdminSession[] }
  | { kind: "devices"; user: AdminUser; devices: AdminDevice[] }
  | { kind: "audit"; user: AdminUser; items: AdminAudit[] }
  | { kind: "delete"; user: AdminUser }
  | null;

interface FilterState {
  q: string;
  status: string;
  team_id: string;
}

interface CreateState {
  login: string;
  display_name: string;
  email: string;
  role_id: string;
  team_id: string;
  manager_id: string;
  locale: "zh-CN" | "en-US";
}

const EMPTY_FILTER: FilterState = { q: "", status: "", team_id: "" };
const EMPTY_CREATE: CreateState = {
  login: "",
  display_name: "",
  email: "",
  role_id: "",
  team_id: "",
  manager_id: "",
  locale: "zh-CN",
};

function reasonOf(details: unknown): string {
  if (details && typeof details === "object" && "reason" in details) {
    const value = (details as Record<string, unknown>).reason;
    if (typeof value === "string" && value.length > 0) return value;
  }
  return "";
}

function errorText(error: unknown, locale: Locale): string {
  const prefix = t(locale, "admin.errorPrefix");
  if (error instanceof ApiError) {
    const parts = [prefix, error.code, error.message];
    const reason = reasonOf(error.details);
    if (reason) parts.push(reason);
    return parts.join(" · ");
  }
  return `${prefix} · ${String(error)}`;
}

function PasswordDialog({
  locale,
  title,
  password,
  revokedSessions,
}: {
  locale: Locale;
  title: string;
  password: string;
  revokedSessions?: number;
}) {
  const [copyState, setCopyState] = useState<"idle" | "ok" | "manual">("idle");
  const copy = async () => {
    try {
      const clipboard = typeof navigator !== "undefined" ? navigator.clipboard : undefined;
      if (!clipboard || typeof clipboard.writeText !== "function") throw new Error("clipboard-unavailable");
      await clipboard.writeText(password);
      setCopyState("ok");
    } catch {
      setCopyState("manual");
    }
  };
  return (
    <div className="admin-password">
      <h3>{title}</h3>
      <p>{t(locale, "admin.tempPassword.once")}</p>
      <code className="admin-temp-password" data-testid="admin-temp-password">
        {password}
      </code>
      {revokedSessions !== undefined && (
        <p data-testid="admin-revoked-sessions">{t(locale, "admin.revokedSessions", { n: revokedSessions })}</p>
      )}
      <div className="admin-actions">
        <button data-testid="admin-copy" onClick={() => void copy()}>
          {copyState === "ok" ? t(locale, "admin.copied") : t(locale, "admin.copy")}
        </button>
      </div>
      {copyState === "manual" && <p data-testid="admin-copy-manual">{t(locale, "admin.copyManual")}</p>}
    </div>
  );
}

function EditUserDialog({
  api,
  locale,
  user,
  roles,
  teams,
  users,
  onSaved,
  onError,
}: {
  api: ApiClient;
  locale: Locale;
  user: AdminUser;
  roles: AdminRole[];
  teams: AdminTeam[];
  users: AdminUser[];
  onSaved: () => void;
  onError: (error: unknown) => void;
}) {
  const [form, setForm] = useState({
    display_name: user.display_name,
    email: user.email,
    role_id: user.role_id,
    team_id: user.team_id,
    manager_id: user.manager_id ?? "",
    locale: user.locale,
  });
  const [saving, setSaving] = useState(false);
  const save = async () => {
    setSaving(true);
    try {
      await api.updateUser(user.id, {
        display_name: form.display_name,
        email: form.email,
        role_id: form.role_id,
        team_id: form.team_id,
        manager_id: form.manager_id ? form.manager_id : null,
        locale: form.locale,
      });
      onSaved();
    } catch (error) {
      onError(error);
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="admin-edit">
      <h3>{t(locale, "admin.edit.title")}</h3>
      <label>
        {t(locale, "admin.field.displayName")}
        <input data-testid="admin-edit-display-name" value={form.display_name} onChange={(e) => setForm({ ...form, display_name: e.target.value })} />
      </label>
      <label>
        {t(locale, "admin.field.email")}
        <input data-testid="admin-edit-email" value={form.email} onChange={(e) => setForm({ ...form, email: e.target.value })} />
      </label>
      <label>
        {t(locale, "admin.field.role")}
        <select data-testid="admin-edit-role" value={form.role_id} onChange={(e) => setForm({ ...form, role_id: e.target.value })}>
          {roles.map((role) => (
            <option key={role.id} value={role.id}>
              {role.code}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t(locale, "admin.field.team")}
        <select data-testid="admin-edit-team" value={form.team_id} onChange={(e) => setForm({ ...form, team_id: e.target.value })}>
          {teams.map((team) => (
            <option key={team.id} value={team.id}>
              {team.path}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t(locale, "admin.field.manager")}
        <select data-testid="admin-edit-manager" value={form.manager_id} onChange={(e) => setForm({ ...form, manager_id: e.target.value })}>
          <option value="">{t(locale, "admin.field.managerNone")}</option>
          {users.map((item) => (
            <option key={item.id} value={item.id}>
              {item.display_name}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t(locale, "admin.field.locale")}
        <select data-testid="admin-edit-locale" value={form.locale} onChange={(e) => setForm({ ...form, locale: e.target.value as "zh-CN" | "en-US" })}>
          <option value="zh-CN">zh-CN</option>
          <option value="en-US">en-US</option>
        </select>
      </label>
      <div className="admin-actions">
        <button data-testid="admin-edit-save" disabled={saving} onClick={() => void save()}>
          {t(locale, "admin.edit.save")}
        </button>
      </div>
    </div>
  );
}

function SessionsDialog({
  api,
  locale,
  user,
  sessions,
  onChanged,
  onError,
}: {
  api: ApiClient;
  locale: Locale;
  user: AdminUser;
  sessions: AdminSession[];
  onChanged: () => void;
  onError: (error: unknown) => void;
}) {
  const [items, setItems] = useState<AdminSession[]>(sessions);
  const reload = async () => {
    try {
      const detail = await api.getUser(user.id);
      setItems(detail.sessions);
      onChanged();
    } catch (error) {
      onError(error);
    }
  };
  const revokeAll = async () => {
    try {
      await api.revokeSessions(user.id, { all: true });
      await reload();
    } catch (error) {
      onError(error);
    }
  };
  const revokeOne = async (sessionId: string) => {
    try {
      await api.revokeSessions(user.id, { session_id: sessionId });
      await reload();
    } catch (error) {
      onError(error);
    }
  };
  return (
    <div className="admin-sessions">
      <h3>{t(locale, "admin.sessions.title")}</h3>
      {items.length === 0 && <p>{t(locale, "admin.sessions.empty")}</p>}
      {items.length > 0 && (
        <div className="table-scroll">
        <table className="admin-table">
          <thead>
            <tr>
              <th>{t(locale, "admin.sessions.device")}</th>
              <th>{t(locale, "admin.sessions.created")}</th>
              <th>{t(locale, "admin.sessions.lastSeen")}</th>
              <th>{t(locale, "admin.sessions.state")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {items.map((session) => (
              <tr key={session.id}>
                <td>{session.device_id ?? "—"}</td>
                <td>{formatDate(locale, session.created_at)}</td>
                <td>{session.last_seen_at ? formatDate(locale, session.last_seen_at) : "—"}</td>
                <td>{session.active ? t(locale, "admin.sessions.active") : t(locale, "admin.sessions.revoked")}</td>
                <td>
                  {session.active && (
                    <button data-testid={`admin-revoke-session-${session.id}`} onClick={() => void revokeOne(session.id)}>
                      {t(locale, "admin.revokeSessions")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        </div>
      )}
      <div className="admin-actions">
        <button data-testid="admin-revoke-all-sessions" onClick={() => void revokeAll()}>
          {t(locale, "admin.sessions.revokeAll")}
        </button>
      </div>
    </div>
  );
}

function DevicesDialog({
  api,
  locale,
  user,
  devices,
  onChanged,
  onError,
}: {
  api: ApiClient;
  locale: Locale;
  user: AdminUser;
  devices: AdminDevice[];
  onChanged: () => void;
  onError: (error: unknown) => void;
}) {
  const [items, setItems] = useState<AdminDevice[]>(devices);
  const reload = async () => {
    try {
      const detail = await api.getUser(user.id);
      setItems(detail.devices);
      onChanged();
    } catch (error) {
      onError(error);
    }
  };
  const revoke = async (deviceId: string) => {
    try {
      await api.revokeDevice(user.id, deviceId);
      await reload();
    } catch (error) {
      onError(error);
    }
  };
  return (
    <div className="admin-devices">
      <h3>{t(locale, "admin.devices.title")}</h3>
      {items.length === 0 && <p>{t(locale, "admin.devices.empty")}</p>}
      {items.length > 0 && (
        <div className="table-scroll">
        <table className="admin-table">
          <thead>
            <tr>
              <th>{t(locale, "admin.devices.name")}</th>
              <th>{t(locale, "admin.devices.platform")}</th>
              <th>{t(locale, "admin.devices.registered")}</th>
              <th>{t(locale, "admin.devices.state")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {items.map((device) => (
              <tr key={device.id}>
                <td>{device.name}</td>
                <td>{device.platform}</td>
                <td>{formatDate(locale, device.registered_at)}</td>
                <td>{device.revoked_at ? t(locale, "admin.devices.revoked") : t(locale, "admin.devices.active")}</td>
                <td>
                  {!device.revoked_at && (
                    <button data-testid={`admin-revoke-device-${device.id}`} onClick={() => void revoke(device.id)}>
                      {t(locale, "admin.devices.revoke")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        </div>
      )}
    </div>
  );
}

function AuditDialog({ locale, user, items }: { locale: Locale; user: AdminUser; items: AdminAudit[] }) {
  return (
    <div className="admin-audit">
      <h3>
        {t(locale, "admin.audit.title")} · {user.login}
      </h3>
      {items.length === 0 && <p>{t(locale, "admin.audit.empty")}</p>}
      {items.length > 0 && (
        <div className="table-scroll">
        <table className="admin-table">
          <thead>
            <tr>
              <th>{t(locale, "admin.audit.at")}</th>
              <th>{t(locale, "admin.audit.action")}</th>
              <th>{t(locale, "admin.audit.result")}</th>
              <th>{t(locale, "admin.audit.reason")}</th>
            </tr>
          </thead>
          <tbody>
            {items.map((item) => (
              <tr key={item.id}>
                <td>{formatDate(locale, item.at)}</td>
                <td>{item.action}</td>
                <td>{item.result}</td>
                <td>{item.reason ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
        </div>
      )}
    </div>
  );
}

function DeleteDialog({
  locale,
  user,
  onConfirm,
  onCancel,
}: {
  locale: Locale;
  user: AdminUser;
  onConfirm: (user: AdminUser) => void;
  onCancel: () => void;
}) {
  return (
    <div className="admin-delete">
      <h3>{t(locale, "admin.delete.title")}</h3>
      <p>{t(locale, "admin.delete.confirm", { login: user.login })}</p>
      <div className="admin-actions">
        <button data-testid="admin-delete-confirm-yes" onClick={() => onConfirm(user)}>
          {t(locale, "admin.delete.yes")}
        </button>
        <button data-testid="admin-delete-confirm-no" onClick={onCancel}>
          {t(locale, "admin.delete.no")}
        </button>
      </div>
    </div>
  );
}

export function AdminUsers({ api, locale }: { api: ApiClient; locale: Locale }) {
  const isAdmin = api.cachedRole === "admin";
  const [users, setUsers] = useState<AdminUser[]>([]);
  const [teams, setTeams] = useState<AdminTeam[]>([]);
  const [roles, setRoles] = useState<AdminRole[]>([]);
  const [deviceCounts, setDeviceCounts] = useState<Record<string, number | null>>({});
  const [activeAdminIds, setActiveAdminIds] = useState<string[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [pageCursors, setPageCursors] = useState<Array<string | undefined>>([undefined]);
  const [draft, setDraft] = useState<FilterState>(EMPTY_FILTER);
  const [filter, setFilter] = useState<FilterState>(EMPTY_FILTER);
  const [loading, setLoading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const [modal, setModal] = useState<ModalState>(null);
  const [createForm, setCreateForm] = useState<CreateState>(EMPTY_CREATE);
  const [refreshKey, setRefreshKey] = useState(0);

  const cursor = pageCursors[pageCursors.length - 1];
  const canPrev = pageCursors.length > 1;

  const report = useCallback(
    (error: unknown) => {
      setErrors((prev) => [...prev, errorText(error, locale)]);
    },
    [locale],
  );

  const refresh = useCallback(() => {
    setRefreshKey((key) => key + 1);
  }, []);

  useEffect(() => {
    if (!isAdmin) return;
    let alive = true;
    Promise.all([api.listTeams(), api.listRoles()])
      .then(([teamItems, roleItems]) => {
        if (!alive) return;
        setTeams(teamItems);
        setRoles(roleItems);
      })
      .catch((error) => {
        if (alive) report(error);
      });
    return () => {
      alive = false;
    };
  }, [api, isAdmin, report]);

  useEffect(() => {
    if (!isAdmin) return;
    let alive = true;
    void (async () => {
      setLoading(true);
      setErrors([]);
      try {
        const [page, active] = await Promise.all([
          api.listUsers({
            q: filter.q || undefined,
            status: filter.status || undefined,
            team_id: filter.team_id || undefined,
            limit: 50,
            cursor,
          }),
          api.listUsers({ status: "active", limit: 200 }),
        ]);
        if (!alive) return;
        setUsers(page.items);
        setNextCursor(page.next_cursor);
        setActiveAdminIds(active.items.filter((item) => item.role_code === "admin").map((item) => item.id));
        const counts = await Promise.all(
          page.items.map(async (user) => {
            try {
              const detail = await api.getUser(user.id);
              return [user.id, detail.devices.filter((device) => !device.revoked_at).length] as const;
            } catch {
              return [user.id, null] as const;
            }
          }),
        );
        if (!alive) return;
        setDeviceCounts(Object.fromEntries(counts));
      } catch (error) {
        if (alive) report(error);
      } finally {
        if (alive) setLoading(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [api, isAdmin, filter, cursor, refreshKey, report]);

  useEffect(() => {
    setCreateForm((prev) => ({
      ...prev,
      role_id: prev.role_id || roles[0]?.id || "",
      team_id: prev.team_id || teams[0]?.id || "",
    }));
  }, [roles, teams]);

  const activeAdminCount = activeAdminIds.length;
  const lastAdmin = (user: AdminUser) => user.role_code === "admin" && user.status === "active" && activeAdminCount <= 1;

  const applyFilter = () => {
    setFilter({ q: draft.q.trim(), status: draft.status, team_id: draft.team_id });
    setPageCursors([undefined]);
    setRefreshKey((key) => key + 1);
  };

  const submitCreate = async () => {
    setErrors([]);
    try {
      const out = await api.createUser({
        login: createForm.login.trim(),
        display_name: createForm.display_name.trim(),
        email: createForm.email.trim(),
        role_id: createForm.role_id || roles[0]?.id || "",
        team_id: createForm.team_id || teams[0]?.id || "",
        manager_id: createForm.manager_id || undefined,
        locale: createForm.locale,
      });
      setCreateForm(EMPTY_CREATE);
      setModal({ kind: "password", title: t(locale, "admin.tempPassword.createTitle"), password: out.temp_password });
      refresh();
    } catch (error) {
      report(error);
    }
  };

  const toggleStatus = async (user: AdminUser) => {
    try {
      await api.setUserStatus(user.id, user.status === "active" ? "disabled" : "active");
      refresh();
    } catch (error) {
      report(error);
    }
  };

  const demote = async (user: AdminUser) => {
    const target = roles.find((role) => role.code !== "admin");
    if (!target) {
      setErrors((prev) => [...prev, t(locale, "admin.error.demoteUnavailable")]);
      return;
    }
    try {
      await api.updateUser(user.id, { role_id: target.id });
      refresh();
    } catch (error) {
      report(error);
    }
  };

  const unlock = async (user: AdminUser) => {
    try {
      await api.unlockUser(user.id);
      refresh();
    } catch (error) {
      report(error);
    }
  };

  const resetPassword = async (user: AdminUser) => {
    try {
      const out = await api.resetPassword(user.id);
      setModal({
        kind: "password",
        title: t(locale, "admin.tempPassword.resetTitle"),
        password: out.temp_password,
        revokedSessions: out.revoked_sessions,
      });
      refresh();
    } catch (error) {
      report(error);
    }
  };

  const openSessions = async (user: AdminUser) => {
    try {
      const detail = await api.getUser(user.id);
      setModal({ kind: "sessions", user, sessions: detail.sessions });
    } catch (error) {
      report(error);
    }
  };

  const openDevices = async (user: AdminUser) => {
    try {
      const detail = await api.getUser(user.id);
      setModal({ kind: "devices", user, devices: detail.devices });
    } catch (error) {
      report(error);
    }
  };

  const openAudit = async (user: AdminUser) => {
    try {
      const page = await api.listAudit({ entity_type: "user", limit: 50 });
      setModal({ kind: "audit", user, items: page.items.filter((item) => item.entity_id === user.id) });
    } catch (error) {
      report(error);
    }
  };

  const confirmDelete = async (user: AdminUser) => {
    setModal(null);
    try {
      await api.deleteUser(user.id);
      refresh();
    } catch (error) {
      report(error);
    }
  };

  if (!isAdmin) {
    return (
      <div className="admin-forbidden" role="alert" data-testid="admin-forbidden">
        <p>{t(locale, "admin.forbidden")}</p>
      </div>
    );
  }

  const createReady =
    createForm.login.trim().length > 0 &&
    createForm.display_name.trim().length > 0 &&
    createForm.email.trim().length > 0 &&
    Boolean(createForm.role_id || roles[0]?.id) &&
    Boolean(createForm.team_id || teams[0]?.id);

  return (
    <div className="admin-users">
      <div className="admin-head">
        <h3>{t(locale, "admin.title")}</h3>
        <button data-testid="admin-refresh" onClick={refresh}>
          {t(locale, "admin.refresh")}
        </button>
      </div>

      {errors.length > 0 && (
        <div className="admin-error" role="alert" data-testid="admin-error">
          {errors.map((item, index) => (
            <p key={`${index}-${item}`}>{item}</p>
          ))}
        </div>
      )}

      <div className="toolbar admin-filters">
        <input
          data-testid="admin-filter-q"
          aria-label={t(locale, "admin.filter.q")}
          placeholder={t(locale, "admin.filter.q")}
          value={draft.q}
          onChange={(event) => setDraft({ ...draft, q: event.target.value })}
          onKeyDown={(event) => {
            if (event.key === "Enter") applyFilter();
          }}
        />
        <select
          data-testid="admin-filter-status"
          aria-label={t(locale, "admin.filter.status")}
          value={draft.status}
          onChange={(event) => setDraft({ ...draft, status: event.target.value })}
        >
          <option value="">{t(locale, "admin.filter.allStatus")}</option>
          <option value="active">{t(locale, "admin.status.active")}</option>
          <option value="disabled">{t(locale, "admin.status.disabled")}</option>
          <option value="locked">{t(locale, "admin.status.locked")}</option>
        </select>
        <select
          data-testid="admin-filter-team"
          aria-label={t(locale, "admin.filter.team")}
          value={draft.team_id}
          onChange={(event) => setDraft({ ...draft, team_id: event.target.value })}
        >
          <option value="">{t(locale, "admin.filter.allTeams")}</option>
          {teams.map((team) => (
            <option key={team.id} value={team.id}>
              {team.path}
            </option>
          ))}
        </select>
        <button data-testid="admin-apply-filter" onClick={applyFilter}>
          {t(locale, "admin.filter.apply")}
        </button>
      </div>

      <div className="admin-form">
        <h4>{t(locale, "admin.create.title")}</h4>
        <input
          data-testid="admin-create-login"
          aria-label={t(locale, "admin.field.login")}
          placeholder={t(locale, "admin.field.login")}
          value={createForm.login}
          onChange={(event) => setCreateForm({ ...createForm, login: event.target.value })}
        />
        <input
          data-testid="admin-create-display-name"
          aria-label={t(locale, "admin.field.displayName")}
          placeholder={t(locale, "admin.field.displayName")}
          value={createForm.display_name}
          onChange={(event) => setCreateForm({ ...createForm, display_name: event.target.value })}
        />
        <input
          data-testid="admin-create-email"
          aria-label={t(locale, "admin.field.email")}
          placeholder={t(locale, "admin.field.email")}
          value={createForm.email}
          onChange={(event) => setCreateForm({ ...createForm, email: event.target.value })}
        />
        <select
          data-testid="admin-create-role"
          aria-label={t(locale, "admin.field.role")}
          value={createForm.role_id}
          onChange={(event) => setCreateForm({ ...createForm, role_id: event.target.value })}
        >
          {roles.map((role) => (
            <option key={role.id} value={role.id}>
              {role.code}
            </option>
          ))}
        </select>
        <select
          data-testid="admin-create-team"
          aria-label={t(locale, "admin.field.team")}
          value={createForm.team_id}
          onChange={(event) => setCreateForm({ ...createForm, team_id: event.target.value })}
        >
          {teams.map((team) => (
            <option key={team.id} value={team.id}>
              {team.path}
            </option>
          ))}
        </select>
        <select
          data-testid="admin-create-manager"
          aria-label={t(locale, "admin.field.manager")}
          value={createForm.manager_id}
          onChange={(event) => setCreateForm({ ...createForm, manager_id: event.target.value })}
        >
          <option value="">{t(locale, "admin.field.managerNone")}</option>
          {users.map((user) => (
            <option key={user.id} value={user.id}>
              {user.display_name}
            </option>
          ))}
        </select>
        <select
          data-testid="admin-create-locale"
          aria-label={t(locale, "admin.field.locale")}
          value={createForm.locale}
          onChange={(event) => setCreateForm({ ...createForm, locale: event.target.value as "zh-CN" | "en-US" })}
        >
          <option value="zh-CN">zh-CN</option>
          <option value="en-US">en-US</option>
        </select>
        <button data-testid="admin-create-submit" disabled={!createReady} onClick={() => void submitCreate()}>
          {t(locale, "admin.create.submit")}
        </button>
      </div>

      {loading && users.length === 0 && <p data-testid="admin-loading">{t(locale, "admin.loading")}</p>}
      {!loading && users.length === 0 && <p data-testid="admin-empty">{t(locale, "admin.empty")}</p>}

      {users.length > 0 && (
        <div className="table-scroll">
        <table className="admin-table">
          <thead>
            <tr>
              <th>{t(locale, "admin.col.login")}</th>
              <th>{t(locale, "admin.col.displayName")}</th>
              <th>{t(locale, "admin.col.role")}</th>
              <th>{t(locale, "admin.col.team")}</th>
              <th>{t(locale, "admin.col.status")}</th>
              <th>{t(locale, "admin.col.lastLogin")}</th>
              <th>{t(locale, "admin.col.devices")}</th>
              <th>{t(locale, "admin.col.actions")}</th>
            </tr>
          </thead>
          <tbody>
            {users.map((user) => {
              const guarded = lastAdmin(user);
              return (
                <tr key={user.id}>
                  <td>{user.login}</td>
                  <td>{user.display_name}</td>
                  <td>{user.role_code}</td>
                  <td>{user.team_path}</td>
                  <td>{t(locale, `admin.status.${user.status}`)}</td>
                  <td>{user.last_login_at ? formatDate(locale, user.last_login_at) : "—"}</td>
                  <td data-testid={`admin-device-count-${user.id}`}>{deviceCounts[user.id] ?? "—"}</td>
                  <td className="admin-row-actions">
                    <button data-testid={`admin-edit-${user.id}`} onClick={() => setModal({ kind: "edit", user })}>
                      {t(locale, "admin.edit")}
                    </button>
                    <button data-testid={`admin-reset-${user.id}`} onClick={() => void resetPassword(user)}>
                      {t(locale, "admin.reset")}
                    </button>
                    <button
                      data-testid={`admin-status-${user.id}`}
                      disabled={guarded}
                      title={guarded ? "E_LAST_ADMIN" : undefined}
                      onClick={() => void toggleStatus(user)}
                    >
                      {user.status === "active" ? t(locale, "admin.disable") : t(locale, "admin.enable")}
                    </button>
                    <button
                      data-testid={`admin-demote-${user.id}`}
                      disabled={guarded || user.role_code !== "admin"}
                      title={guarded ? "E_LAST_ADMIN" : undefined}
                      onClick={() => void demote(user)}
                    >
                      {t(locale, "admin.demote")}
                    </button>
                    <button
                      data-testid={`admin-delete-${user.id}`}
                      disabled={guarded}
                      title={guarded ? "E_LAST_ADMIN" : undefined}
                      onClick={() => setModal({ kind: "delete", user })}
                    >
                      {t(locale, "admin.delete")}
                    </button>
                    <button data-testid={`admin-unlock-${user.id}`} onClick={() => void unlock(user)}>
                      {t(locale, "admin.unlock")}
                    </button>
                    <button data-testid={`admin-sessions-${user.id}`} onClick={() => void openSessions(user)}>
                      {t(locale, "admin.revokeSessions")}
                    </button>
                    <button data-testid={`admin-devices-${user.id}`} onClick={() => void openDevices(user)}>
                      {t(locale, "admin.revokeDevice")}
                    </button>
                    <button data-testid={`admin-audit-${user.id}`} onClick={() => void openAudit(user)}>
                      {t(locale, "admin.audit.view")}
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        </div>
      )}

      <div className="admin-pager">
        <button
          data-testid="admin-prev"
          disabled={!canPrev || loading}
          onClick={() => setPageCursors((prev) => (prev.length > 1 ? prev.slice(0, -1) : prev))}
        >
          {t(locale, "admin.prev")}
        </button>
        <button
          data-testid="admin-next"
          disabled={!nextCursor || loading}
          onClick={() => setPageCursors((prev) => (nextCursor ? [...prev, nextCursor] : prev))}
        >
          {t(locale, "admin.next")}
        </button>
      </div>

      {modal !== null && (
        <div className="modal-backdrop" data-testid="admin-modal-backdrop">
          <div className="modal" role="dialog" aria-modal="true">
            <button className="modal-close" data-testid="admin-modal-close" onClick={() => setModal(null)}>
              {t(locale, "admin.close")}
            </button>
            {modal.kind === "password" && (
              <PasswordDialog key={modal.password} locale={locale} title={modal.title} password={modal.password} revokedSessions={modal.revokedSessions} />
            )}
            {modal.kind === "edit" && (
              <EditUserDialog
                api={api}
                locale={locale}
                user={modal.user}
                roles={roles}
                teams={teams}
                users={users}
                onSaved={() => {
                  setModal(null);
                  refresh();
                }}
                onError={report}
              />
            )}
            {modal.kind === "sessions" && (
              <SessionsDialog api={api} locale={locale} user={modal.user} sessions={modal.sessions} onChanged={refresh} onError={report} />
            )}
            {modal.kind === "devices" && (
              <DevicesDialog api={api} locale={locale} user={modal.user} devices={modal.devices} onChanged={refresh} onError={report} />
            )}
            {modal.kind === "audit" && <AuditDialog locale={locale} user={modal.user} items={modal.items} />}
            {modal.kind === "delete" && (
              <DeleteDialog locale={locale} user={modal.user} onConfirm={(user) => void confirmDelete(user)} onCancel={() => setModal(null)} />
            )}
          </div>
        </div>
      )}
    </div>
  );
}
