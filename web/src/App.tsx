import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ApiClient, ApiError, isServerConfigurable, resolveApiBase, saveApiBase, type Account, type AttachmentMeta, type BatchOutcome, type Conflict, type Contract, type CustomFieldDef, type DuplicateCandidate, type Opportunity, type RejectedItem, type SavedView as ApiSavedView, type SyncStatus } from "./api";
import { AdminUsers } from "./AdminUsers";
import { detectLocale, formatDate, t, type Locale } from "./i18n";
import {
  permissionAwareFetch,
  permissionFieldsOf,
  permissionSnapshotOf,
  permissionsChanged,
  renderAccountCell,
  sanitizeAccount,
  shouldRefreshPermissions,
  type PermissionRefreshTrigger,
} from "./mask";
import { CUSTOM_FIELD_TYPES, applyView, renderCustomValue, validateCustomValue, type SavedView } from "./views";
import { industryLabel, industryOptions } from "./industry";
import { downloadBlob, downloadText } from "./download";
import { CHART_CODES, chartCsv, chartPoints, chartSvg, exportSvgAsPng, metricText, type ChartCode } from "./charts";

type Page = "accounts" | "pipeline" | "dashboard" | "import" | "conflicts" | "settings";
type Drill = { code: ChartCode; label?: string } | null;

export default function App() {
  const refreshRef = useRef<(trigger: PermissionRefreshTrigger) => void>(() => undefined);
  const [api] = useState(
    () =>
      new ApiClient(
        undefined,
        permissionAwareFetch((trigger) => refreshRef.current(trigger)),
      ),
  );
  const [locale, setLocale] = useState<Locale>(detectLocale);
  const [page, setPage] = useState<Page>("accounts");
  const [logged, setLogged] = useState(false);
  const [mustChange, setMustChange] = useState(false);
  const [error, setError] = useState("");
  const [serverConfigurable] = useState(isServerConfigurable);
  const [serverUrl, setServerUrl] = useState(() => (serverConfigurable ? resolveApiBase() : ""));
  const [drill, setDrill] = useState<Drill>(null);
  const [permissionSeq, setPermissionSeq] = useState(0);
  const refreshingRef = useRef(false);
  const refreshBlockedUntilRef = useRef(0);

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const clearSession = useCallback(() => {
    // Session revoked/disabled: clear in-memory tokens and return to login.
    // Server-side unsent queue (desktop) is untouched; Web keeps nothing in storage.
    api.accessToken = null;
    api.refreshToken = null;
    api.user = null;
    api.cachedRole = null;
    api.cachedScope = null;
    setLogged(false);
    setMustChange(false);
  }, [api]);

  const refreshPermissions = useCallback(
    async (trigger: PermissionRefreshTrigger) => {
      if (!api.accessToken) return;
      // Single-flight: a 401/denied burst must not spawn parallel /auth/me calls.
      if (refreshingRef.current || Date.now() < refreshBlockedUntilRef.current) return;
      refreshingRef.current = true;
      const prev = permissionSnapshotOf(api.user);
      try {
        const me = await api.reloadProfile();
        const next = permissionSnapshotOf(me);
        if (permissionsChanged(prev, next)) {
          setPermissionSeq((n) => n + 1);
        }
        refreshBlockedUntilRef.current = 0;
      } catch (e) {
        if (e instanceof ApiError && (e.status === 401 || e.status === 403)) {
          clearSession();
        } else {
          // Offline / 5xx: keep the old snapshot and back off briefly to avoid retry storms.
          refreshBlockedUntilRef.current = Date.now() + 5000;
        }
      } finally {
        refreshingRef.current = false;
      }
    },
    [api, clearSession],
  );

  useEffect(() => {
    refreshRef.current = (trigger) => {
      void refreshPermissions(trigger);
    };
  }, [refreshPermissions]);

  useEffect(() => {
    if (logged) void refreshPermissions("login");
  }, [logged, refreshPermissions]);

  useEffect(() => {
    let last = Date.now();
    const maybeRefresh = () => {
      if (shouldRefreshPermissions("focus", last)) {
        last = Date.now();
        void refreshPermissions("focus");
      }
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible") maybeRefresh();
    };
    window.addEventListener("focus", maybeRefresh);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("focus", maybeRefresh);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [refreshPermissions]);

  const onLogin = useCallback(async (login: string, password: string) => {
    setError("");
    try {
      if (serverConfigurable) {
        try {
          api.baseUrl = saveApiBase(serverUrl);
        } catch {
          setError(t(locale, "auth.serverInvalid"));
          return;
        }
      }
      const out = await api.login(login, password);
      setLogged(true);
      setMustChange(out.must_change_pwd);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  }, [api, locale, serverConfigurable, serverUrl]);

  if (!logged) {
    return (
      <LoginPage
        locale={locale}
        error={error}
        onSubmit={onLogin}
        serverUrl={serverConfigurable ? serverUrl : undefined}
        onServerChange={serverConfigurable ? setServerUrl : undefined}
      />
    );
  }
  if (mustChange) {
    return (
      <ChangePasswordPage
        locale={locale}
        onChange={async (oldPwd, newPwd) => {
          await api.changePassword(oldPwd, newPwd);
          setMustChange(false);
        }}
      />
    );
  }
  return (
    <div className="layout">
      <aside className="sidebar">
        <h1>{t(locale, "app.title")}</h1>
        <nav>
          {(["accounts", "pipeline", "dashboard", "import", "conflicts", "settings"] as Page[]).map((p) => (
            <button key={p} className={page === p ? "active" : ""} onClick={() => { setDrill(null); setPage(p); }}>
              {t(locale, navKey(p))}
            </button>
          ))}
        </nav>
        <div className="locale-switch">
          <button onClick={() => setLocale("zh-CN")}>ZH</button>
          <button onClick={() => setLocale("en-US")}>EN</button>
        </div>
        <button className="logout" onClick={() => { void api.logout().then(() => setLogged(false)); }}>
          {t(locale, "auth.logout")}
        </button>
      </aside>
      <main className="content" data-permissions-epoch={permissionSeq}>
        {/* Permission change remounts the pages so cached rows are re-fetched under the new masks (R-016). */}
        <div key={permissionSeq}>
          <SyncBadge api={api} locale={locale} />
          {page === "accounts" && <AccountsPage api={api} locale={locale} drill={drill} />}
          {page === "pipeline" && <PipelinePage api={api} locale={locale} drill={drill} />}
          {page === "dashboard" && (
            <DashboardPage
              api={api}
              locale={locale}
              onDrill={(next) => {
                setDrill(next);
                setPage(["C-08", "C-09", "C-10", "C-04", "C-05"].includes(next.code) ? "accounts" : "pipeline");
              }}
            />
          )}
          {page === "import" && <ImportPage api={api} locale={locale} onGoAccounts={() => setPage("accounts")} />}
          {page === "conflicts" && <ConflictsPage api={api} locale={locale} />}
          {page === "settings" && <SettingsPage api={api} locale={locale} />}
        </div>
      </main>
    </div>
  );
}

function navKey(page: Page): string {
  if (page === "import") return "nav.importExport";
  return `nav.${page}`;
}

export function LoginPage({
  locale,
  error,
  onSubmit,
  serverUrl,
  onServerChange,
}: {
  locale: Locale;
  error: string;
  onSubmit: (login: string, password: string) => void;
  serverUrl?: string;
  onServerChange?: (value: string) => void;
}) {
  const [login, setLogin] = useState("admin");
  const [password, setPassword] = useState("");
  return (
    <form
      className="login"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit(login, password);
      }}
    >
      <h1>{t(locale, "app.title")}</h1>
      <p>{t(locale, "app.subtitle")}</p>
      {serverUrl !== undefined && onServerChange && (
        <label>
          {t(locale, "auth.server")}
          <input
            type="text"
            inputMode="url"
            value={serverUrl}
            onChange={(e) => onServerChange(e.target.value)}
            placeholder="https://crm.example.com/api"
            autoComplete="url"
            spellCheck={false}
          />
        </label>
      )}
      <label>
        {t(locale, "auth.login")}
        <input value={login} onChange={(e) => setLogin(e.target.value)} autoComplete="username" />
      </label>
      <label>
        {t(locale, "auth.password")}
        <input
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              onSubmit(login, password);
            }
          }}
          autoComplete="current-password"
        />
      </label>
      <button type="submit">{t(locale, "auth.submit")}</button>
      {error && <p role="alert">{error}</p>}
    </form>
  );
}

function ChangePasswordPage({ locale, onChange }: { locale: Locale; onChange: (oldPwd: string, newPwd: string) => Promise<void> }) {
  const [oldPwd, setOldPwd] = useState("");
  const [newPwd, setNewPwd] = useState("");
  const [error, setError] = useState("");
  const submit = () => {
    setError("");
    void onChange(oldPwd, newPwd).catch((err) => setError(err instanceof ApiError ? err.message : String(err)));
  };
  return (
    <form
      className="login"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <h1>{t(locale, "auth.changePassword")}</h1>
      <p>{t(locale, "auth.mustChange")}</p>
      <label>
        {t(locale, "auth.oldPassword")}
        <input type="password" value={oldPwd} onChange={(e) => setOldPwd(e.target.value)} />
      </label>
      <label>
        {t(locale, "auth.newPassword")}
        <input
          type="password"
          value={newPwd}
          onChange={(e) => setNewPwd(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              submit();
            }
          }}
        />
      </label>
      <button type="submit">{t(locale, "common.save")}</button>
      {error && <p role="alert">{error}</p>}
    </form>
  );
}

function SyncBadge({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () => {
      api.syncStatus().then((s) => alive && setStatus(s)).catch(() => undefined);
    };
    load();
    const timer = setInterval(load, 15000);
    return () => { alive = false; clearInterval(timer); };
  }, [api]);
  if (!status) return null;
  return (
    <div className="sync-badge">
      <span>{t(locale, "sync.online")}</span>
      <span>{t(locale, "sync.lastSync")}: {status.last_sync_at ? formatDate(locale, status.last_sync_at) : "—"}</span>
      <span>{t(locale, "sync.pending")}: {status.pending_count}</span>
      <span className={status.conflict_count > 0 ? "warn" : ""}>{t(locale, "sync.conflicts")}: {status.conflict_count}</span>
    </div>
  );
}

export function AccountsPage({ api, locale, drill }: { api: ApiClient; locale: Locale; drill?: Drill }) {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<Account | null>(null);
  const [error, setError] = useState("");
  const [loadError, setLoadError] = useState("");
  const [loading, setLoading] = useState(true);
  const [degraded, setDegraded] = useState(false);
  const [tookMs, setTookMs] = useState(0);
  const [customFields, setCustomFields] = useState<CustomFieldDef[]>([]);
  const [ownerNames, setOwnerNames] = useState<Record<string, string>>({});
  const [views, setViews] = useState<Array<SavedView & { id?: string; is_invalid?: boolean }>>([]);
  const [viewId, setViewId] = useState("");
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [batchResult, setBatchResult] = useState<{ message: string; outcome: BatchOutcome } | null>(null);
  const [tags, setTags] = useState<Array<{ id: string; name: string }>>([]);
  const role = api.cachedRole ?? "rep";
  const permissionFields = permissionFieldsOf(api.user);
  const view = views.find((v) => v.id === viewId);
  const defaultColumns = useMemo(
    () => ["name", "status", "industry", "level", "owner_id", "updated_at", ...customFields.map((f) => f.field_key)],
    [customFields],
  );
  const columns = useMemo(() => (view?.columns?.length ? view.columns : defaultColumns), [view, defaultColumns]);
  const canExport = api.cachedRole !== "viewer";

  const loadViews = useCallback(() => {
    api
      .listSavedViews("account")
      .then((items) => {
        setViews(items.map(toUiView));
        setViewId((current) => (current || items.find((v) => !v.is_invalid)?.id || ""));
      })
      .catch(() => undefined);
  }, [api]);
  useEffect(loadViews, [loadViews]);
  useEffect(() => {
    api.listCustomFields("account").then(setCustomFields).catch(() => undefined);
  }, [api]);
  useEffect(() => {
    const base: Record<string, string> = {};
    if (api.user) base[api.user.id] = api.user.display_name;
    setOwnerNames(base);
    api
      .listIdentityUsers()
      .then((users) => {
        setOwnerNames((prev) => {
          const next = { ...prev };
          for (const user of users) {
            if (user.display_name) next[user.id] = user.display_name;
          }
          return next;
        });
      })
      .catch(() => undefined);
  }, [api]);

  const load = useCallback(
    (query: string) => {
      setLoadError("");
      setLoading(true);
      const request = query.trim()
        ? api.searchAccounts(query).then((out) => ({ items: out.items, degraded: out.degraded, tookMs: out.took_ms }))
        : api.listAccounts(500).then((items) => ({ items, degraded: false, tookMs: 0 }));
      request
        .then((out) => {
          setAccounts(out.items);
          setDegraded(out.degraded);
          setTookMs(out.tookMs);
        })
        .catch((e) => {
          // 原始异常只进 console；用户看到本地化说明与重试入口。
          console.error("load accounts failed", e);
          setLoadError(t(locale, "accounts.loadFailed"));
        })
        .finally(() => setLoading(false));
    },
    [api, locale],
  );
  useEffect(() => {
    const timer = setTimeout(() => load(search), 250);
    return () => clearTimeout(timer);
  }, [search, load]);
  useEffect(() => {
    api.listTags("account").then(setTags).catch(() => undefined);
  }, [api]);

  const rows = useMemo(() => {
    let base = view ? applyView(accounts, view) : accounts;
    if (drill?.label && drill.code === "C-08") base = base.filter((a) => a.level === drill.label);
    if (drill?.label && drill.code === "C-09") base = base.filter((a) => a.industry === drill.label);
    return base;
  }, [accounts, view, drill]);

  const exportCsv = () => {
    if (!canExport) {
      setError(t(locale, "accounts.exportDenied"));
      return;
    }
    if (!view?.id) {
      setError(t(locale, "views.needSave"));
      return;
    }
    api
      .downloadAccountsCsv(view.id)
      .then((csv) => downloadBlob(`${view.name || "accounts"}.csv`, csv))
      .catch((e) => setError(e instanceof ApiError ? e.message : t(locale, "error.exportFailed")));
  };

  const exportXlsx = () => {
    if (!canExport) {
      setError(t(locale, "accounts.exportDenied"));
      return;
    }
    if (!view?.id) {
      setError(t(locale, "views.needSave"));
      return;
    }
    api
      .downloadAccountsXlsx(view.id)
      .then((blob) => downloadBlob(`${view.name || "accounts"}.xlsx`, blob))
      .catch((e) => setError(e instanceof ApiError ? e.message : t(locale, "error.exportFailed")));
  };

  const toggleOne = (id: string) => {
    setSelectedIds((ids) => (ids.includes(id) ? ids.filter((x) => x !== id) : [...ids, id]));
  };

  const cellText = (account: Account, column: string): string => {
    if (column === "updated_at") return formatDate(locale, account.updated_at);
    if (column === "status") return accountStatusLabel(locale, account.status);
    if (column === "level") return accountLevelLabel(locale, account.level);
    if (column === "owner_id") return ownerNames[account.owner_id] || t(locale, "accounts.ownerUnknown");
    if (column === "industry") return industryLabel(locale, String(account.industry ?? ""));
    const def = customFields.find((field) => field.field_key === column);
    if (def) {
      const value = account[column] ?? (account.custom_values as Record<string, unknown> | undefined)?.[column];
      return renderCustomValue(def as Parameters<typeof renderCustomValue>[0], value);
    }
    return renderAccountCell(account, column, role, permissionFields);
  };

  return (
    <section>
      <h2>{t(locale, "accounts.title")}</h2>
      {drill && <p className="drill-banner" data-testid="drill-banner">{t(locale, "dashboard.drill")}: {drill.code}{drill.label ? ` · ${drill.label}` : ""}</p>}
      <div className="toolbar">
        <input
          aria-label={t(locale, "accounts.search")}
          placeholder={t(locale, "accounts.search")}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        <select value={viewId} onChange={(e) => setViewId(e.target.value)} aria-label={t(locale, "views.title")}>
          <option value="">{t(locale, "views.default")}</option>
          {views.map((v) => (
            <option key={v.id} value={v.id}>
              {v.name}
              {v.is_invalid ? ` · ${t(locale, "views.invalidShort")}` : ""}
            </option>
          ))}
        </select>
        <button disabled={!canExport} title={!canExport ? t(locale, "accounts.exportDenied") : undefined} onClick={exportCsv}>
          {t(locale, "views.export")}
        </button>
        <button disabled={!canExport} title={!canExport ? t(locale, "accounts.exportDenied") : undefined} onClick={exportXlsx}>
          {t(locale, "views.exportXlsx")}
        </button>
        <NewAccountForm api={api} locale={locale} customFields={customFields} onCreated={() => load(search)} />
      </div>
      {degraded && (
        <p className="warn">
          {t(locale, "accounts.degraded")}（{tookMs} ms）
        </p>
      )}
      {view?.is_invalid && <p className="warn">{t(locale, "views.invalid")}</p>}
      <BatchBar
        api={api}
        locale={locale}
        ids={selectedIds}
        tags={tags}
        onDone={(result) => {
          setBatchResult(result);
          setSelectedIds([]);
          load(search);
        }}
      />
      {batchResult && (
        <div className="batch-result" role="status" data-testid="batch-result">
          <p>{batchResult.message}</p>
          {batchResult.outcome.job_id && (
            <>
              <p>
                {t(locale, "batch.backgroundJob")} · {t(locale, "batch.jobId")}: {batchResult.outcome.job_id}
              </p>
              <p>
                {t(locale, "batch.progress")}: {batchResult.outcome.processed}/{batchResult.outcome.processed} · {t(locale, "batch.failedCount")}: {batchResult.outcome.failed} · {t(locale, "batch.jobDone")}
              </p>
              <progress max={batchResult.outcome.processed || 1} value={batchResult.outcome.processed} aria-label={t(locale, "batch.progress")} />
            </>
          )}
          <h4>{t(locale, "batch.failureList")}</h4>
          {batchResult.outcome.results.some((r) => !r.ok) ? (
            <ul>
              {batchResult.outcome.results.filter((r) => !r.ok).map((r) => (
                <li key={r.id}>{r.id}: {r.message}</li>
              ))}
            </ul>
          ) : (
            <p>{t(locale, "batch.noFailures")}</p>
          )}
        </div>
      )}
      {loadError && (
        <div className="error-box" role="alert">
          <p>{loadError}</p>
          <button onClick={() => load(search)}>{t(locale, "accounts.retry")}</button>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      {loading && <p role="status" aria-busy="true">{t(locale, "common.loading")}</p>}
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>
                <input
                  type="checkbox"
                  checked={rows.length > 0 && selectedIds.length === rows.length}
                  onChange={(e) => setSelectedIds(e.target.checked ? rows.map((a) => a.id) : [])}
                  aria-label={t(locale, "batch.selectAll")}
                />
              </th>
              {columns.map((c) => <th key={c}>{columnLabel(locale, c, customFields)}</th>)}
            </tr>
          </thead>
          <tbody>
            {rows.map((account) => (
              <tr
                key={account.id}
                onClick={() =>
                  setSelected(sanitizeAccount(account, role, permissionFields))
                }
              >
                <td onClick={(e) => e.stopPropagation()}>
                  <input
                    type="checkbox"
                    aria-label={t(locale, "accounts.selectRow", { name: account.name })}
                    checked={selectedIds.includes(account.id)}
                    onChange={() => toggleOne(account.id)}
                  />
                </td>
                {columns.map((c) => (
                  <td key={c}>{cellText(account, c)}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {!loading && !loadError && rows.length === 0 && <p>{t(locale, "accounts.empty")}</p>}
      {selected && (
        <AccountDetail
          key={selected.id}
          api={api}
          account={selected}
          locale={locale}
          ownerNames={ownerNames}
          onClose={() => setSelected(null)}
          onSaved={(updated) => {
            setSelected(sanitizeAccount(updated, role, permissionFields));
            load(search);
          }}
        />
      )}
      <ViewEditor api={api} locale={locale} onSaved={() => { loadViews(); load(search); }} />
    </section>
  );
}

function toUiView(view: ApiSavedView): SavedView & { id?: string; is_invalid?: boolean } {
  return {
    id: view.id,
    name: view.name,
    entity_type: view.entity_type,
    scope: view.scope,
    filter: view.filter,
    sort: view.sort,
    columns: view.columns,
    is_invalid: view.is_invalid,
  };
}

function accountStatusLabel(locale: Locale, status: string): string {
  const key = `accounts.status.${status}`;
  const label = t(locale, key);
  return label === key ? status : label;
}

function accountLevelLabel(locale: Locale, level: string): string {
  const key = `accounts.level.${String(level).toUpperCase()}`;
  const label = t(locale, key);
  return label === key ? String(level) : label;
}

function BatchBar({ api, locale, ids, tags, onDone }: { api: ApiClient; locale: Locale; ids: string[]; tags: Array<{ id: string; name: string }>; onDone: (result: { message: string; outcome: BatchOutcome }) => void }) {
  const [action, setAction] = useState("owner");
  const [targetUser, setTargetUser] = useState("");
  const [tagId, setTagId] = useState("");
  const [status, setStatus] = useState("active");
  const [reason, setReason] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    if (!tagId && tags[0]) setTagId(tags[0].id);
  }, [tags, tagId]);
  if (ids.length === 0) return null;
  const run = async () => {
    setError("");
    if (action === "owner" && !targetUser.trim()) {
      setError(t(locale, "batch.ownerRequired"));
      return;
    }
    try {
      const payload =
        action === "owner"
          ? { kind: "change_owner", target_user: targetUser.trim() }
          : action === "tag"
            ? { kind: "add_tag", tag_id: tagId }
            : action === "status"
              ? { kind: "change_status", to: status, reason: reason || undefined }
              : { kind: "soft_delete" };
      const out = await api.runBatch(ids, payload);
      onDone({
        outcome: out,
        message:
          `${t(locale, "batch.done")}: ${out.processed} / ${t(locale, "batch.failed")} ${out.failed}` +
          (out.sync ? "" : ` · ${t(locale, "batch.background")} ${out.job_id ?? ""}`),
      });
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <div className="batch-bar">
      <strong>
        {t(locale, "batch.selected")}: {ids.length}
      </strong>
      <select value={action} onChange={(e) => setAction(e.target.value)} aria-label={t(locale, "batch.action")}>
        <option value="owner">{t(locale, "batch.owner")}</option>
        <option value="tag">{t(locale, "batch.tag")}</option>
        <option value="status">{t(locale, "batch.status")}</option>
        <option value="delete">{t(locale, "batch.delete")}</option>
      </select>
      {action === "owner" && (
        <input
          aria-label={t(locale, "batch.targetUser")}
          placeholder={t(locale, "batch.targetUser")}
          value={targetUser}
          onChange={(e) => setTargetUser(e.target.value)}
        />
      )}
      {action === "tag" && (
        <select value={tagId} onChange={(e) => setTagId(e.target.value)} aria-label={t(locale, "batch.tag")}>
          {tags.map((tag) => <option key={tag.id} value={tag.id}>{tag.name}</option>)}
        </select>
      )}
      {action === "status" && (
        <>
          <select value={status} onChange={(e) => setStatus(e.target.value)} aria-label={t(locale, "batch.status")}>
            {["lead", "active", "customer", "dormant", "churned"].map((s) => (
              <option key={s} value={s}>{accountStatusLabel(locale, s)}</option>
            ))}
          </select>
          <input
            aria-label={t(locale, "pipeline.reason")}
            placeholder={t(locale, "pipeline.reason")}
            value={reason}
            onChange={(e) => setReason(e.target.value)}
          />
        </>
      )}
      <button onClick={() => void run()}>{t(locale, "batch.run")}</button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

function columnLabel(locale: Locale, column: string, customFields?: CustomFieldDef[]): string {
  const def = customFields?.find((field) => field.field_key === column);
  if (def) return def.label;
  const map: Record<string, string> = {
    name: "accounts.name",
    status: "accounts.status",
    industry: "accounts.industry",
    level: "accounts.level",
    owner_id: "accounts.owner",
    updated_at: "accounts.updatedAt",
    tax_no: "accounts.taxNo",
    phone: "accounts.phone",
    internal_note: "accounts.internalNote",
  };
  return t(locale, map[column] ?? column);
}

function normalizeCustomValue(def: CustomFieldDef, raw: unknown): unknown {
  if (raw === null || raw === undefined) return null;
  if (def.data_type === "bool") return Boolean(raw);
  if (typeof raw === "string" && raw.trim() === "") return null;
  switch (def.data_type) {
    case "number":
    case "decimal":
    case "percent": {
      const n = Number(raw);
      return Number.isFinite(n) ? n : raw;
    }
    case "datetime": {
      const d = new Date(String(raw));
      return Number.isNaN(d.getTime()) ? raw : d.toISOString();
    }
    default:
      return raw;
  }
}

function customControlValue(def: CustomFieldDef, value: unknown): string {
  if (def.data_type === "datetime" && typeof value === "string" && value.includes("T")) {
    const d = new Date(value);
    if (!Number.isNaN(d.getTime())) return d.toISOString().slice(0, 16);
  }
  return value === null || value === undefined ? "" : String(value);
}

function CustomFieldInput({ def, value, locale, onChange }: { def: CustomFieldDef; value: unknown; locale: Locale; onChange: (value: unknown) => void }) {
  const label = `${def.label}${def.required ? " *" : ""}`;
  let control;
  if (def.data_type === "bool") {
    control = (
      <input
        type="checkbox"
        checked={Boolean(value)}
        aria-required={def.required}
        onChange={(e) => onChange(e.target.checked)}
      />
    );
  } else if (def.data_type === "enum") {
    control = (
      <select value={customControlValue(def, value)} aria-label={label} aria-required={def.required} onChange={(e) => onChange(e.target.value)}>
        <option value="">—</option>
        {(def.enum_options ?? []).map((option) => <option key={option} value={option}>{option}</option>)}
      </select>
    );
  } else if (def.data_type === "multiline") {
    control = (
      <textarea rows={2} aria-label={label} aria-required={def.required} value={customControlValue(def, value)} onChange={(e) => onChange(e.target.value)} />
    );
  } else {
    const type =
      def.data_type === "number" || def.data_type === "decimal" || def.data_type === "percent"
        ? "number"
        : def.data_type === "date"
          ? "date"
          : def.data_type === "datetime"
            ? "datetime-local"
            : def.data_type === "url"
              ? "url"
              : "text";
    const step = def.data_type === "number" ? 1 : 0.01;
    control = (
      <input
        type={type}
        step={def.data_type === "number" || def.data_type === "decimal" || def.data_type === "percent" ? step : undefined}
        min={def.data_type === "percent" ? 0 : undefined}
        max={def.data_type === "percent" ? 100 : undefined}
        aria-label={label}
        aria-required={def.required}
        value={customControlValue(def, value)}
        onChange={(e) => onChange(e.target.value)}
      />
    );
  }
  return (
    <label className="custom-field">
      <span>{label}</span>
      {control}
    </label>
  );
}

export function NewAccountForm({ api, locale, customFields, onCreated }: { api: ApiClient; locale: Locale; customFields: CustomFieldDef[]; onCreated: () => void }) {
  const options = useMemo(() => industryOptions(locale), [locale]);
  const [name, setName] = useState("");
  const [industry, setIndustry] = useState<string>(() => t("zh-CN", "industry.other"));
  const [customValues, setCustomValues] = useState<Record<string, unknown>>({});
  const [duplicates, setDuplicates] = useState<DuplicateCandidate[]>([]);
  const [reason, setReason] = useState("");
  const [error, setError] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const submit = async (override = false) => {
    setError("");
    const trimmedName = name.trim();
    if (trimmedName.length < 2 || trimmedName.length > 200) {
      setError(t(locale, "accounts.nameRequired"));
      return;
    }
    if (override && duplicates.length > 0 && !reason.trim()) {
      setError(t(locale, "accounts.overrideReasonRequired"));
      return;
    }
    const values: Record<string, unknown> = {};
    for (const def of customFields) {
      const raw = customValues[def.field_key];
      const value = raw === undefined ? null : normalizeCustomValue(def, raw);
      try {
        validateCustomValue(def as Parameters<typeof validateCustomValue>[0], value);
      } catch (e) {
        console.error("custom field validation failed", e);
        setError(t(locale, "custom.invalidValue", { label: def.label }));
        return;
      }
      if (value !== null && value !== "") values[def.field_key] = value;
    }
    setSubmitting(true);
    try {
      const res = await api.createAccount({
        name: trimmedName,
        industry,
        override_reason: override ? reason.trim() : undefined,
      });
      if (res.status === "duplicates") {
        setDuplicates(res.candidates ?? []);
        return;
      }
      const created = res.account;
      if (created) {
        for (const def of customFields) {
          if (!(def.field_key in values)) continue;
          await api.setCustomFieldValue(def.id, created.id, values[def.field_key]);
        }
      }
      setDuplicates([]);
      setName("");
      setReason("");
      setCustomValues({});
      onCreated();
    } catch (e) {
      console.error("create account failed", e);
      setError(e instanceof ApiError ? e.message : t(locale, "accounts.createFailed"));
    } finally {
      setSubmitting(false);
    }
  };
  const hitLabel = (key: string) => {
    const label = t(locale, `accounts.hit.${key}`);
    return label === `accounts.hit.${key}` ? key : label;
  };
  return (
    <form
      className="new-account"
      onSubmit={(e) => {
        e.preventDefault();
        void submit(false);
      }}
    >
      <input
        aria-label={t(locale, "accounts.name")}
        placeholder={t(locale, "accounts.name")}
        aria-invalid={Boolean(error) || undefined}
        value={name}
        onChange={(e) => setName(e.target.value)}
      />
      <select aria-label={t(locale, "accounts.industry")} value={industry} onChange={(e) => setIndustry(e.target.value)}>
        {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
      </select>
      {customFields.map((def) => (
        <CustomFieldInput
          key={def.id}
          def={def}
          value={customValues[def.field_key]}
          locale={locale}
          onChange={(value) => setCustomValues((prev) => ({ ...prev, [def.field_key]: value }))}
        />
      ))}
      <button type="submit" disabled={submitting}>{t(locale, "accounts.new")}</button>
      {error && <p className="field-error" role="alert">{error}</p>}
      {duplicates.length > 0 && (
        <div className="duplicates">
          <p>{t(locale, "accounts.duplicates")}</p>
          <h4>{t(locale, "accounts.candidatesTitle")}</h4>
          <ul className="candidate-list">
            {duplicates.map((candidate) => (
              <li key={candidate.account_id}>
                <strong>{candidate.name}</strong>
                {" · "}
                {t(locale, "accounts.candidateHits")}: {candidate.hit_keys.map(hitLabel).join(", ")}
                {" · "}
                {t(locale, "accounts.candidateScore")}: {candidate.score}
              </li>
            ))}
          </ul>
          <p>{t(locale, "accounts.newInput")}: {name} · {industryLabel(locale, industry)}</p>
          <label>
            {t(locale, "accounts.overrideReason")}
            <input
              aria-label={t(locale, "accounts.overrideReason")}
              placeholder={t(locale, "accounts.overrideReason")}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
            />
          </label>
          <button type="button" onClick={() => void submit(true)}>{t(locale, "accounts.override")}</button>
        </div>
      )}
    </form>
  );
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

async function fileHash(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest)).map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function AccountDetail({
  api,
  account,
  locale,
  ownerNames,
  onClose,
  onSaved,
}: {
  api: ApiClient;
  account: Account;
  locale: Locale;
  ownerNames: Record<string, string>;
  onClose: () => void;
  onSaved?: (updated: Account) => void;
}) {
  const [attachments, setAttachments] = useState<AttachmentMeta[]>([]);
  const [internal, setInternal] = useState(false);
  const [name, setName] = useState(account.name);
  const [phone, setPhone] = useState(account.phone ?? "");
  const [industry, setIndustry] = useState(account.industry ?? "");
  const [customFields, setCustomFields] = useState<CustomFieldDef[]>([]);
  const [customValues, setCustomValues] = useState<Record<string, unknown>>({});
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  // Baseline snapshot: only submit fields the user actually edited, so server-masked values are never written back.
  const initialRef = useRef({
    name: account.name,
    phone: account.phone ?? "",
    industry: account.industry ?? "",
  });
  const initialCustomRef = useRef<Record<string, unknown>>({});
  const load = useCallback(() => {
    api.listAttachments("account", account.id).then(setAttachments).catch((e) => setError(String(e)));
  }, [api, account.id]);
  useEffect(load, [load]);
  useEffect(() => {
    api
      .listCustomFields("account")
      .then((defs) => {
        setCustomFields(defs);
        const stored = (account.custom_values as Record<string, unknown> | undefined) ?? {};
        const values: Record<string, unknown> = {};
        for (const def of defs) {
          const value = account[def.field_key] ?? stored[def.field_key];
          values[def.field_key] = value === null || value === undefined ? "" : value;
        }
        setCustomValues(values);
        initialCustomRef.current = { ...values };
      })
      .catch(() => undefined);
  }, [api, account]);
  const save = async () => {
    setError("");
    setSaving(true);
    try {
      const patch: Record<string, unknown> = {};
      if (name !== initialRef.current.name) patch.name = name;
      if (phone !== initialRef.current.phone) patch.phone = phone.trim() === "" ? null : phone;
      if (industry !== initialRef.current.industry) {
        patch.industry = industry.trim() === "" ? null : industry;
      }
      const customPatch: Array<{ def: CustomFieldDef; value: unknown }> = [];
      for (const def of customFields) {
        const raw = customValues[def.field_key];
        const value = raw === undefined || raw === "" ? null : normalizeCustomValue(def, raw);
        const before = initialCustomRef.current[def.field_key];
        if (JSON.stringify(value) === JSON.stringify(before === "" || before === undefined ? null : before)) continue;
        try {
          validateCustomValue(def as Parameters<typeof validateCustomValue>[0], value);
        } catch (e) {
          console.error("custom field validation failed", e);
          setError(t(locale, "custom.invalidValue", { label: def.label }));
          return;
        }
        customPatch.push({ def, value });
      }
      if (Object.keys(patch).length === 0 && customPatch.length === 0) return;
      let updated: Account | null = null;
      if (Object.keys(patch).length > 0) {
        updated = await api.updateAccount(account.id, patch, account.row_version);
      }
      for (const { def, value } of customPatch) {
        await api.setCustomFieldValue(def.id, account.id, value);
      }
      initialRef.current = { name, phone, industry };
      initialCustomRef.current = { ...customValues };
      const merged: Account = {
        ...(updated ?? account),
        ...Object.fromEntries(customPatch.map(({ def, value }) => [def.field_key, value])),
      };
      onSaved?.(merged);
    } catch (e) {
      console.error("save account failed", e);
      setError(e instanceof ApiError ? e.message : t(locale, "accounts.createFailed"));
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="drawer">
      <h3>{t(locale, "accounts.detail")}</h3>
      <dl className="detail-info">
        <dt>{t(locale, "accounts.status")}</dt>
        <dd>{accountStatusLabel(locale, account.status)}</dd>
        <dt>{t(locale, "accounts.level")}</dt>
        <dd>{accountLevelLabel(locale, account.level)}</dd>
        <dt>{t(locale, "accounts.owner")}</dt>
        <dd>{ownerNames[account.owner_id] || t(locale, "accounts.ownerUnknown")}</dd>
        <dt>{t(locale, "accounts.updatedAt")}</dt>
        <dd>{formatDate(locale, account.updated_at)}</dd>
        {account.tax_no && (
          <>
            <dt>{t(locale, "accounts.taxNo")}</dt>
            <dd>{account.tax_no}</dd>
          </>
        )}
        {account.email && (
          <>
            <dt>{t(locale, "accounts.email")}</dt>
            <dd>{account.email}</dd>
          </>
        )}
        {account.domain && (
          <>
            <dt>{t(locale, "accounts.domain")}</dt>
            <dd>{account.domain}</dd>
          </>
        )}
      </dl>
      <label>
        {t(locale, "accounts.name")}
        <input value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <label>
        {t(locale, "accounts.phone")}
        <input value={phone} onChange={(e) => setPhone(e.target.value)} />
      </label>
      <label>
        {t(locale, "accounts.industry")}
        <input value={industry} onChange={(e) => setIndustry(e.target.value)} />
      </label>
      {customFields.length > 0 && (
        <fieldset className="custom-fields">
          <legend>{t(locale, "custom.values")}</legend>
          {customFields.map((def) => (
            <CustomFieldInput
              key={def.id}
              def={def}
              value={customValues[def.field_key]}
              locale={locale}
              onChange={(value) => setCustomValues((prev) => ({ ...prev, [def.field_key]: value }))}
            />
          ))}
        </fieldset>
      )}
      <button disabled={saving} onClick={() => void save()}>
        {t(locale, "accounts.save")}
      </button>
      <h4>{t(locale, "attachments.title")}</h4>
      <div className="toolbar">
        <input
          type="file"
          aria-label={t(locale, "attachments.upload")}
          onChange={(e) => {
            const file = e.target.files?.[0];
            if (!file) return;
            api
              .uploadAttachment("account", account.id, file, internal)
              .then(load)
              .catch((err) => setError(err instanceof ApiError ? err.message : String(err)));
          }}
        />
        <label>
          <input type="checkbox" checked={internal} onChange={(e) => setInternal(e.target.checked)} /> {t(locale, "attachments.internal")}
        </label>
      </div>
      {attachments.length === 0 && <p>{t(locale, "attachments.empty")}</p>}
      <ul>
        {attachments.map((item) => (
          <li key={item.id}>
            {item.file_name} · {item.size_bytes} B
            <button onClick={() => void api.downloadAttachment(item.id).then((blob) => downloadBlob(item.file_name, blob)).catch((e) => setError(e instanceof ApiError ? e.message : String(e)))}>{t(locale, "attachments.download")}</button>
          </li>
        ))}
      </ul>
      {error && <p role="alert">{error}</p>}
      <button onClick={onClose}>{t(locale, "common.close")}</button>
    </div>
  );
}

function ViewEditor({ api, locale, onSaved }: { api: ApiClient; locale: Locale; onSaved: (view: ApiSavedView) => void }) {
  const [name, setName] = useState("");
  const [columns, setColumns] = useState("name,status,industry,level");
  const [scope, setScope] = useState<"private" | "team" | "all">("private");
  const [statusFilter, setStatusFilter] = useState("");
  const [customKey, setCustomKey] = useState("");
  const [customValue, setCustomValue] = useState("");
  const [fields, setFields] = useState<CustomFieldDef[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    api.listCustomFields("account").then(setFields).catch(() => undefined);
  }, [api]);
  const save = async () => {
    setError("");
    const filter: SavedView["filter"] = { conditions: [] };
    if (statusFilter) filter.conditions = [{ field: "status", op: "eq", value: statusFilter }];
    if (customKey && customValue) filter.custom_fields = [{ key: customKey, op: "eq", value: customValue }];
    try {
      const view = (await api.createSavedView({
        name,
        entity_type: "account",
        scope,
        filter,
        sort: { field: "updated_at", direction: "desc" },
        columns: columns.split(",").map((c) => c.trim()).filter(Boolean),
      })) as ApiSavedView;
      onSaved(view);
      setName("");
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <div className="view-editor">
      <h3>{t(locale, "views.title")}</h3>
      <input aria-label={t(locale, "views.name")} placeholder={t(locale, "views.name")} value={name} onChange={(e) => setName(e.target.value)} />
      <input aria-label={t(locale, "views.columns")} placeholder={t(locale, "views.columns")} value={columns} onChange={(e) => setColumns(e.target.value)} />
      <select value={scope} onChange={(e) => setScope(e.target.value as "private" | "team" | "all")} aria-label={t(locale, "views.scope")}>
        <option value="private">{t(locale, "views.private")}</option>
        <option value="team">{t(locale, "views.team")}</option>
        <option value="all">{t(locale, "views.all")}</option>
      </select>
      <select value={statusFilter} onChange={(e) => setStatusFilter(e.target.value)} aria-label={t(locale, "views.statusFilter")}>
        <option value="">{t(locale, "views.anyStatus")}</option>
        {["lead", "active", "customer", "dormant", "churned"].map((s) => <option key={s} value={s}>{accountStatusLabel(locale, s)}</option>)}
      </select>
      <select value={customKey} onChange={(e) => setCustomKey(e.target.value)} aria-label={t(locale, "views.customKey")}>
        <option value="">{t(locale, "views.noCustomFilter")}</option>
        {fields.filter((f) => f.indexed).map((f) => <option key={f.id} value={f.field_key}>{f.label}</option>)}
      </select>
      {customKey && <input aria-label={t(locale, "views.customValue")} placeholder={t(locale, "views.customValue")} value={customValue} onChange={(e) => setCustomValue(e.target.value)} />}
      <button onClick={() => void save()}>{t(locale, "views.save")}</button>
      <small>{t(locale, "custom.filterLimit")} ≤ 3</small>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

export function PipelinePage({ api, locale, drill }: { api: ApiClient; locale: Locale; drill?: Drill }) {
  const [items, setItems] = useState<Opportunity[]>([]);
  const [contracts, setContracts] = useState<Contract[]>([]);
  const [customFields, setCustomFields] = useState<CustomFieldDef[]>([]);
  const [editing, setEditing] = useState<Opportunity | null>(null);
  const [editValues, setEditValues] = useState<Record<string, unknown>>({});
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api.listOpportunities().then(setItems).catch(() => undefined);
    api.listContracts().then(setContracts).catch(() => undefined);
  }, [api]);
  useEffect(load, [load]);
  useEffect(() => {
    api.listCustomFields("opportunity").then(setCustomFields).catch(() => undefined);
  }, [api]);
  const shown = useMemo(() => {
    if (!drill) return items;
    if (drill.label && (drill.code === "C-01" || drill.code === "C-02")) return items.filter((o) => o.stage === drill.label);
    if (drill.code === "C-03") return items.filter((o) => o.stage === "W" || o.stage === "L");
    return items;
  }, [items, drill]);
  const adviceContract = async (contract: Contract) => {
    setError("");
    try {
      await api.transitionContract(contract.id, nextContractStage(contract.status));
      load();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  const openCustom = (opportunity: Opportunity) => {
    const values: Record<string, unknown> = {};
    for (const def of customFields) {
      const value = opportunity[def.field_key] ?? (opportunity.custom_values as Record<string, unknown> | undefined)?.[def.field_key];
      values[def.field_key] = value === null || value === undefined ? "" : value;
    }
    setEditValues(values);
    setEditing(opportunity);
  };
  const saveCustom = async () => {
    if (!editing) return;
    setError("");
    try {
      for (const def of customFields) {
        const raw = editValues[def.field_key];
        const value = raw === undefined || raw === "" ? null : normalizeCustomValue(def, raw);
        try {
          validateCustomValue(def as Parameters<typeof validateCustomValue>[0], value);
        } catch (e) {
          console.error("custom field validation failed", e);
          setError(t(locale, "custom.invalidValue", { label: def.label }));
          return;
        }
        await api.setCustomFieldValue(def.id, editing.id, value);
      }
      setEditing(null);
      load();
    } catch (e) {
      console.error("save opportunity custom fields failed", e);
      setError(e instanceof ApiError ? e.message : t(locale, "custom.saveValueFailed"));
    }
  };
  return (
    <section>
      <h2>{t(locale, "pipeline.title")}</h2>
      {drill && <p className="drill-banner" data-testid="drill-banner">{t(locale, "dashboard.drill")}: {drill.code}{drill.label ? ` · ${drill.label}` : ""}</p>}
      {error && <p role="alert">{error}</p>}
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>{t(locale, "pipeline.name")}</th>
              <th>{t(locale, "pipeline.stage")}</th>
              <th>{t(locale, "pipeline.amount")}</th>
              <th>{t(locale, "pipeline.expectedClose")}</th>
              {customFields.map((def) => <th key={def.id}>{def.label}</th>)}
              <th />
            </tr>
          </thead>
          <tbody>
            {shown.map((o) => (
              <tr key={o.id}>
                <td>{o.name}</td>
                <td>{o.stage}</td>
                <td>{o.amount_cents !== undefined ? (o.amount_cents / 100).toFixed(2) : "—"}</td>
                <td>{o.expected_close_date ?? ""}</td>
                {customFields.map((def) => {
                  const value = o[def.field_key] ?? (o.custom_values as Record<string, unknown> | undefined)?.[def.field_key];
                  return <td key={def.id}>{renderCustomValue(def as Parameters<typeof renderCustomValue>[0], value)}</td>;
                })}
                <td>
                  <button onClick={() => void api.transitionOpportunity(o.id, nextStage(o.stage)).then(load)}>
                    {t(locale, "pipeline.transition")}
                  </button>
                  {customFields.length > 0 && (
                    <button onClick={() => openCustom(o)}>{t(locale, "custom.values")}</button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {editing && (
        <div className="drawer">
          <h3>{editing.name} · {t(locale, "custom.values")}</h3>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void saveCustom();
            }}
          >
            {customFields.map((def) => (
              <CustomFieldInput
                key={def.id}
                def={def}
                value={editValues[def.field_key]}
                locale={locale}
                onChange={(value) => setEditValues((prev) => ({ ...prev, [def.field_key]: value }))}
              />
            ))}
            <button type="submit">{t(locale, "common.save")}</button>
            <button type="button" onClick={() => setEditing(null)}>{t(locale, "common.close")}</button>
          </form>
        </div>
      )}
      <h3>{t(locale, "pipeline.contracts")}</h3>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>{t(locale, "pipeline.contractNo")}</th>
              <th>{t(locale, "pipeline.contractTitle")}</th>
              <th>{t(locale, "pipeline.contractStatus")}</th>
              <th>{t(locale, "pipeline.contractAmount")}</th>
              <th>{t(locale, "pipeline.contractSignDate")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {contracts.map((c) => (
              <tr key={c.id}>
                <td>{c.contract_no}</td>
                <td>{c.title}</td>
                <td>{c.status}</td>
                <td>{c.amount_cents !== undefined ? (c.amount_cents / 100).toFixed(2) : "—"}</td>
                <td>{c.sign_date ?? ""}</td>
                <td>
                  {nextContractStage(c.status) && (
                    <button onClick={() => void adviceContract(c)}>{t(locale, "pipeline.nextStage")}</button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {contracts.length === 0 && <p>{t(locale, "pipeline.contractsEmpty")}</p>}
    </section>
  );
}

function nextContractStage(status: string): string {
  const next: Record<string, string> = {
    draft: "pending_approval",
    pending_approval: "effective",
    effective: "performing",
    performing: "completed",
  };
  return next[status] ?? "";
}

function nextStage(stage: Opportunity["stage"]): string {
  const next: Record<string, string> = { S0: "S1", S1: "S2", S2: "S3", S3: "W", W: "S3", L: "S3" };
  return next[stage];
}

const DASH_START = "2026-01-01T00:00:00Z";
const DASH_END = "2026-12-31T23:59:59Z";

export function DashboardPage({ api, locale, onDrill }: { api: ApiClient; locale: Locale; onDrill: (next: { code: ChartCode; label?: string }) => void }) {
  const [metrics, setMetrics] = useState<Array<{ code: string; name: string; value: unknown; unit: string }>>([]);
  const [charts, setCharts] = useState<Record<string, unknown>>({});
  const [error, setError] = useState("");
  const load = useCallback(() => {
    setError("");
    api
      .metrics(DASH_START, DASH_END)
      .then((body) => setMetrics((body as { metrics: typeof metrics }).metrics ?? []))
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
    Promise.all(CHART_CODES.map((code) => api.chart(code, DASH_START, DASH_END).then((body) => [code, body.series] as const)))
      .then((entries) => setCharts(Object.fromEntries(entries)))
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [api]);
  useEffect(load, [load]);
  return (
    <section>
      <div className="dashboard-head">
        <h2>{t(locale, "dashboard.title")}</h2>
        <button onClick={load}>{t(locale, "dashboard.refresh")}</button>
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="metrics" data-testid="metric-cards">
        {metrics.map((m) => (
          <div className="metric" key={m.code} data-testid={`metric-${m.code}`}>
            <span>{m.code}</span>
            <strong>{metricText(m.value, m.unit)}</strong>
            <small>{m.name}</small>
          </div>
        ))}
      </div>
      <div className="charts" data-testid="chart-cards">
        {CHART_CODES.map((code) => {
          const series = charts[code];
          const points = chartPoints(code, series).slice(0, 6);
          return (
            <figure className="chart" key={code} data-testid={`chart-${code}`}>
              <figcaption>
                <strong>{code}</strong>
                <span>{t(locale, `chart.${code}`)}</span>
              </figcaption>
              <div className="chart-canvas" dangerouslySetInnerHTML={{ __html: chartSvg(code, series) }} />
              <div className="chart-actions">
                <button onClick={() => void downloadText(`${code}.csv`, chartCsv(series)).catch((e) => setError(String(e)))}>{t(locale, "dashboard.exportCsv")}</button>
                <button onClick={() => void exportSvgAsPng(chartSvg(code, series, 720, 360), `${code}.png`).catch((e) => setError(String(e)))}>
                  {t(locale, "dashboard.exportPng")}
                </button>
                <button onClick={() => onDrill({ code })}>{t(locale, "dashboard.drill")}</button>
              </div>
              {points.length > 0 && (
                <div className="chart-axis">
                  {points.map((point) => (
                    <button key={point.label} onClick={() => onDrill({ code, label: point.label })}>
                      {point.label}
                    </button>
                  ))}
                </div>
              )}
            </figure>
          );
        })}
      </div>
    </section>
  );
}

function ImportPage({ api, locale, onGoAccounts }: { api: ApiClient; locale: Locale; onGoAccounts: () => void }) {
  const [file, setFile] = useState<File | null>(null);
  const [message, setMessage] = useState("");
  const [batchId, setBatchId] = useState("");
  const [aborted, setAborted] = useState(false);
  const [strategy, setStrategy] = useState("skip");
  const [mapping, setMapping] = useState('{"columns":{"name":"name","phone":"phone","email":"email","tax_no":"tax_no"}}');
  const [fileBase64, setFileBase64] = useState("");
  const [fileHashHex, setFileHashHex] = useState("");
  const readFile = async (selected: File) => {
    setFile(selected);
    setBatchId("");
    setMessage("");
    const bytes = new Uint8Array(await selected.arrayBuffer());
    setFileBase64(bytesToBase64(bytes));
    setFileHashHex(await fileHash(bytes));
  };
  const preview = async () => {
    if (!file) return;
    try {
      const res = await api.importPreview({
        file_name: file.name,
        file_hash: fileHashHex,
        entity_type: "account",
        csv_base64: fileBase64,
        mapping: JSON.parse(mapping),
        dup_strategy: strategy,
      });
      setBatchId(res.batch_id);
      setAborted(res.aborted);
      setMessage(`${res.message} · ${res.ok_rows}/${res.total_rows} · ${t(locale, "import.errorRows")} ${res.error_rows}`);
    } catch (e) {
      setMessage(e instanceof ApiError ? e.message : String(e));
    }
  };
  const commit = async () => {
    if (!batchId) return;
    try {
      const res = await api.importCommit(batchId, fileBase64);
      setMessage(JSON.stringify(res));
      setBatchId("");
    } catch (e) {
      setMessage(e instanceof ApiError ? e.message : String(e));
    }
  };
  const errors = async () => {
    if (!batchId) return;
    try {
      const csv = await api.importErrors(batchId);
      await downloadText("import-errors.csv", csv);
    } catch (e) {
      setMessage(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <section>
      <h2>{t(locale, "import.title")}</h2>
      <p>{t(locale, "import.exportHint")}</p>
      <button type="button" onClick={onGoAccounts}>{t(locale, "import.goToAccounts")}</button>
      <div className="toolbar">
        <label>
          {t(locale, "import.file")}
          <input type="file" accept=".csv,.xlsx" aria-label={t(locale, "import.selectFile")} onChange={(e) => { const f = e.target.files?.[0]; if (f) void readFile(f); }} />
        </label>
      </div>
      <textarea value={mapping} onChange={(e) => setMapping(e.target.value)} rows={4} aria-label={t(locale, "import.mapping")} />
      <select value={strategy} onChange={(e) => setStrategy(e.target.value)} aria-label={t(locale, "import.strategy")}>
        <option value="skip">skip</option>
        <option value="update">update</option>
        <option value="create">create</option>
      </select>
      <button disabled={!file || !fileBase64 || !fileHashHex} onClick={() => void preview()}>{t(locale, "import.preview")}</button>
      <button disabled={!batchId || aborted} onClick={() => void commit()}>{t(locale, "import.commit")}</button>
      <button disabled={!batchId} onClick={() => void errors()}>{t(locale, "import.errors")}</button>
      {message && <pre>{message}</pre>}
    </section>
  );
}

function conflictFieldLabel(locale: Locale, field: string): string {
  const map: Record<string, string> = {
    name: "accounts.name",
    status: "accounts.status",
    industry: "accounts.industry",
    level: "accounts.level",
    owner_id: "accounts.owner",
    team_id: "admin.field.team",
    phone: "accounts.phone",
    tax_no: "accounts.taxNo",
    internal_note: "accounts.internalNote",
    domain: "accounts.domain",
    email: "accounts.email",
    updated_at: "accounts.updatedAt",
    deleted_at: "conflicts.deletedAt",
    amount_cents: "pipeline.amount",
    expected_close_date: "pipeline.expectedClose",
  };
  return map[field] ? t(locale, map[field]) : field;
}

function conflictValueText(value: unknown): string {
  if (value === null || value === undefined) return "—";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return JSON.stringify(value);
}

export function ConflictCard({ api, locale, conflict, onResolved }: { api: ApiClient; locale: Locale; conflict: Conflict; onResolved: () => void }) {
  const [choices, setChoices] = useState<Record<string, "server" | "client">>(() =>
    Object.fromEntries(conflict.conflict_fields.map((field) => [field, "server" as const])),
  );
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const resolve = async (resolution: string, fields?: Record<string, unknown>) => {
    setError("");
    setBusy(true);
    try {
      await api.resolveConflict(conflict.id, resolution, fields);
      onResolved();
    } catch (e) {
      console.error("resolve conflict failed", e);
      setError(e instanceof ApiError ? e.message : t(locale, "conflicts.resolveFailed"));
    } finally {
      setBusy(false);
    }
  };
  const submitFields = () => {
    const fields: Record<string, unknown> = {};
    for (const field of conflict.conflict_fields) {
      const source = choices[field] ?? "server";
      fields[field] = source === "client" ? conflict.client_fields[field] : conflict.server_fields[field];
    }
    void resolve("fields", fields);
  };
  const ownerConflict = conflict.conflict_fields.some((f) => f === "owner_id" || f === "team_id");
  return (
    <div className="conflict">
      <p>{conflict.entity} · {conflict.conflict_fields.map((field) => conflictFieldLabel(locale, field)).join(", ")}</p>
      {ownerConflict && <p className="warn">{t(locale, "conflicts.ownerConflict")}</p>}
      {conflict.conflict_fields.length > 0 && (
        <>
          <h4>{t(locale, "conflicts.fieldChoice")}</h4>
          <div className="table-scroll">
            <table className="conflict-diff">
              <thead>
                <tr>
                  <th>{t(locale, "conflicts.field")}</th>
                  <th>{t(locale, "conflicts.serverValue")}</th>
                  <th>{t(locale, "conflicts.clientValue")}</th>
                  <th>{t(locale, "conflicts.fieldChoice")}</th>
                </tr>
              </thead>
              <tbody>
                {conflict.conflict_fields.map((field) => (
                  <tr key={field}>
                    <td>{conflictFieldLabel(locale, field)}</td>
                    <td>{conflictValueText(conflict.server_fields[field])}</td>
                    <td>{conflictValueText(conflict.client_fields[field])}</td>
                    <td>
                      <select
                        aria-label={`${conflictFieldLabel(locale, field)} ${t(locale, "conflicts.fieldChoice")}`}
                        value={choices[field] ?? "server"}
                        onChange={(e) => setChoices((prev) => ({ ...prev, [field]: e.target.value as "server" | "client" }))}
                      >
                        <option value="server">{t(locale, "conflicts.serverValue")}</option>
                        <option value="client">{t(locale, "conflicts.clientValue")}</option>
                      </select>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <button disabled={busy} onClick={submitFields}>{t(locale, "conflicts.applyFields")}</button>
        </>
      )}
      <button disabled={busy} onClick={() => void resolve("server")}>{t(locale, "conflicts.serverButton")}</button>
      <button disabled={busy} onClick={() => void resolve("client")}>{t(locale, "conflicts.clientButton")}</button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

function ConflictsPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [items, setItems] = useState<Conflict[]>([]);
  const [rejected, setRejected] = useState<RejectedItem[]>([]);
  const load = useCallback(() => {
    api.listConflicts().then(setItems).catch(() => undefined);
    api.listRejected().then(setRejected).catch(() => undefined);
  }, [api]);
  useEffect(load, [load]);
  const rejectReasonKey = (code: string | null) =>
    code === "E_OWNER_DENIED"
      ? "conflicts.rejectedDenied"
      : code === "E_OWNER_INACTIVE"
        ? "conflicts.rejectedInactive"
        : code === "E_OWNER_SCOPE"
          ? "conflicts.rejectedScope"
          : "conflicts.rejectedDefault";
  const rejectedLabel = (code: string | null) =>
    code ? `${code} · ${t(locale, rejectReasonKey(code))}` : t(locale, "conflicts.rejectedDefault");
  return (
    <section>
      <h2>{t(locale, "conflicts.title")}</h2>
      {/* S9.A6: rejected offline writes keep local content; retry or discard here. */}
      <div className="rejected-list">
        <h3><span className="warn">●</span> {t(locale, "conflicts.rejectedTitle")}</h3>
        {rejected.length === 0 && <p>{t(locale, "conflicts.rejectedEmpty")}</p>}
        {rejected.map((r) => {
          const label = String(r.local_fields.name ?? r.local_fields.title ?? r.entity_id);
          return (
            <div key={`${r.entity}:${r.entity_id}`} className="conflict rejected">
              <p><span className="warn">●</span> {r.entity} {label}</p>
              <p>{rejectedLabel(r.last_error)}</p>
              <p>{t(locale, "conflicts.rejectedLocalKept")}</p>
              <button onClick={() => void api.retryRejected(r.entity, r.entity_id).then(load)}>{t(locale, "conflicts.retry")}</button>
              <button onClick={() => void api.discardRejected(r.entity, r.entity_id).then(load)}>{t(locale, "conflicts.discard")}</button>
            </div>
          );
        })}
      </div>
      {items.length === 0 && <p>{t(locale, "conflicts.empty")}</p>}
      {items.map((c) => (
        <ConflictCard key={c.id} api={api} locale={locale} conflict={c} onResolved={load} />
      ))}
    </section>
  );
}

function SettingsPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [tab, setTab] = useState<"custom" | "users">("custom");
  const [entity, setEntity] = useState<"account" | "opportunity">("account");
  const [fields, setFields] = useState<CustomFieldDef[]>([]);
  const [fieldKey, setFieldKey] = useState("");
  const [label, setLabel] = useState("");
  const [dataType, setDataType] = useState<string>("text");
  const [enumOptions, setEnumOptions] = useState("A,B");
  const [indexed, setIndexed] = useState(true);
  const [visibility, setVisibility] = useState("admin");
  const [error, setError] = useState("");
  const isAdmin = api.cachedRole === "admin";
  const load = useCallback(() => {
    api.listCustomFields(entity).then(setFields).catch((e) => setError(String(e)));
  }, [api, entity]);
  useEffect(load, [load]);
  const roleLabel = (role: string) => {
    const key = `role.${role}`;
    const labelText = t(locale, key);
    return labelText === key ? role : labelText;
  };
  const roleValueLabel = (value: string) => value.split(",").map(roleLabel).join(" / ");
  const create = async () => {
    setError("");
    try {
      await api.createCustomField({
        entity_type: entity,
        field_key: fieldKey,
        label: label || fieldKey,
        data_type: dataType,
        enum_options: dataType === "enum" ? enumOptions.split(",").map((s) => s.trim()).filter(Boolean) : undefined,
        required: false,
        indexed,
        visible_roles: visibility.split(",").map((s) => s.trim()).filter(Boolean),
        editable_roles: visibility.split(",").map((s) => s.trim()).filter(Boolean),
      });
      setFieldKey("");
      setLabel("");
      load();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : t(locale, "custom.createFailed"));
    }
  };
  return (
    <section>
      <h2>{t(locale, "nav.settings")}</h2>
      <div className="admin-tabs" role="tablist">
        <button role="tab" aria-selected={tab === "custom"} className={tab === "custom" ? "active" : ""} onClick={() => setTab("custom")}>
          {t(locale, "admin.tabCustomFields")}
        </button>
        <button role="tab" aria-selected={tab === "users"} className={tab === "users" ? "active" : ""} onClick={() => setTab("users")}>
          {t(locale, "admin.tabUsers")}
        </button>
      </div>
      {tab === "custom" ? (
        <>
          <h3>{t(locale, "custom.title")}</h3>
          {!isAdmin && <p>{t(locale, "common.noPermission")}</p>}
          <div className="toolbar">
            <select value={entity} onChange={(e) => setEntity(e.target.value as "account" | "opportunity")} aria-label={t(locale, "custom.entity")}>
              <option value="account">{t(locale, "custom.entityAccount")}</option>
              <option value="opportunity">{t(locale, "custom.entityOpportunity")}</option>
            </select>
            <input aria-label={t(locale, "custom.fieldKey")} placeholder={t(locale, "custom.fieldKey")} value={fieldKey} onChange={(e) => setFieldKey(e.target.value)} />
            <input aria-label={t(locale, "custom.label")} placeholder={t(locale, "custom.label")} value={label} onChange={(e) => setLabel(e.target.value)} />
            <select value={dataType} onChange={(e) => setDataType(e.target.value)} aria-label={t(locale, "custom.type")}>
              {CUSTOM_FIELD_TYPES.map((type) => (
                <option key={type} value={type}>{t(locale, `customType.${type}`)}</option>
              ))}
            </select>
            {dataType === "enum" && (
              <input aria-label={t(locale, "custom.enumOptions")} placeholder={t(locale, "custom.enumOptions")} value={enumOptions} onChange={(e) => setEnumOptions(e.target.value)} />
            )}
            <label>
              <input type="checkbox" checked={indexed} onChange={(e) => setIndexed(e.target.checked)} /> {t(locale, "custom.indexed")}
            </label>
            <select value={visibility} onChange={(e) => setVisibility(e.target.value)} aria-label={t(locale, "custom.visibleRoles")}>
              <option value="admin">{roleValueLabel("admin")}</option>
              <option value="admin,rep">{roleValueLabel("admin,rep")}</option>
              <option value="admin,rep,manager">{roleValueLabel("admin,rep,manager")}</option>
            </select>
            <button disabled={!isAdmin || !fieldKey} onClick={() => void create()}>{t(locale, "custom.add")}</button>
          </div>
          {error && <p role="alert">{error}</p>}
          {fields.length === 0 && <p>{t(locale, "custom.noFields")}</p>}
          <div className="table-scroll">
            <table>
              <thead>
                <tr><th>{t(locale, "custom.key")}</th><th>{t(locale, "custom.label")}</th><th>{t(locale, "custom.type")}</th><th>{t(locale, "custom.indexed")}</th><th /></tr>
              </thead>
              <tbody>
                {fields.map((field) => (
                  <tr key={field.id}>
                    <td>{field.field_key}</td>
                    <td>{field.label}</td>
                    <td>{t(locale, `customType.${field.data_type}`)}</td>
                    <td>{field.indexed ? "✓" : "—"}</td>
                    <td>
                      {isAdmin && (
                        <button onClick={() => void api.deleteCustomField(field.id).then(load)}>{t(locale, "custom.delete")}</button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p>{t(locale, "custom.filterLimit")} ≤ 3；{t(locale, "custom.indexed")} ≤ 8；{t(locale, "custom.perEntity")} ≤ 50</p>
          <button onClick={() => void api.reloadProfile()}>{t(locale, "dashboard.refresh")}</button>
        </>
      ) : (
        <AdminUsers api={api} locale={locale} />
      )}
    </section>
  );
}
