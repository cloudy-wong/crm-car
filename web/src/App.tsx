import { useCallback, useEffect, useMemo, useState } from "react";
import { ApiClient, ApiError, type Account, type Conflict, type Opportunity, type SyncStatus } from "./api";
import { detectLocale, formatDate, t, type Locale } from "./i18n";
import { renderAccountCell, sanitizeAccount } from "./mask";
import { CUSTOM_FIELD_TYPES, applyView, type SavedView } from "./views";
import { INDUSTRIES } from "./industry";

type Page = "accounts" | "pipeline" | "dashboard" | "import" | "conflicts" | "settings";

export default function App() {
  const [api] = useState(() => new ApiClient());
  const [locale, setLocale] = useState<Locale>(detectLocale);
  const [page, setPage] = useState<Page>("accounts");
  const [logged, setLogged] = useState(false);
  const [mustChange, setMustChange] = useState(false);
  const [error, setError] = useState("");

  const onLogin = useCallback(async (login: string, password: string) => {
    setError("");
    try {
      const out = await api.login(login, password);
      setLogged(true);
      setMustChange(out.must_change_pwd);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  }, [api]);

  if (!logged) {
    return <LoginPage locale={locale} error={error} onSubmit={onLogin} />;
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
            <button key={p} className={page === p ? "active" : ""} onClick={() => setPage(p)}>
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
      <main className="content">
        <SyncBadge api={api} locale={locale} />
        {page === "accounts" && <AccountsPage api={api} locale={locale} />}
        {page === "pipeline" && <PipelinePage api={api} locale={locale} />}
        {page === "dashboard" && <DashboardPage api={api} locale={locale} />}
        {page === "import" && <ImportPage api={api} locale={locale} />}
        {page === "conflicts" && <ConflictsPage api={api} locale={locale} />}
        {page === "settings" && <SettingsPage api={api} locale={locale} />}
      </main>
    </div>
  );
}

function navKey(page: Page): string {
  if (page === "import") return "nav.importExport";
  return `nav.${page}`;
}

function LoginPage({ locale, error, onSubmit }: { locale: Locale; error: string; onSubmit: (login: string, password: string) => void }) {
  const [login, setLogin] = useState("admin");
  const [password, setPassword] = useState("");
  return (
    <div className="login">
      <h1>{t(locale, "app.title")}</h1>
      <p>{t(locale, "app.subtitle")}</p>
      <label>
        {t(locale, "auth.login")}
        <input value={login} onChange={(e) => setLogin(e.target.value)} autoComplete="username" />
      </label>
      <label>
        {t(locale, "auth.password")}
        <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
      </label>
      <button onClick={() => onSubmit(login, password)}>{t(locale, "auth.submit")}</button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

function ChangePasswordPage({ locale, onChange }: { locale: Locale; onChange: (oldPwd: string, newPwd: string) => Promise<void> }) {
  const [oldPwd, setOldPwd] = useState("");
  const [newPwd, setNewPwd] = useState("");
  const [error, setError] = useState("");
  return (
    <div className="login">
      <h1>{t(locale, "auth.changePassword")}</h1>
      <p>{t(locale, "auth.mustChange")}</p>
      <label>
        {t(locale, "auth.oldPassword")}
        <input type="password" value={oldPwd} onChange={(e) => setOldPwd(e.target.value)} />
      </label>
      <label>
        {t(locale, "auth.newPassword")}
        <input type="password" value={newPwd} onChange={(e) => setNewPwd(e.target.value)} />
      </label>
      <button onClick={() => { void onChange(oldPwd, newPwd).catch((e) => setError(String(e))); }}>{t(locale, "common.save")}</button>
      {error && <p role="alert">{error}</p>}
    </div>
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

function AccountsPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<Account | null>(null);
  const [error, setError] = useState("");
  const [view, setView] = useState<SavedView | null>(null);
  const role = api.cachedRole ?? "rep";
  const columns = useMemo(() => view?.columns ?? ["name", "status", "industry", "level", "owner_id", "updated_at"], [view]);

  const load = useCallback(() => {
    api.listAccounts().then(setAccounts).catch((e) => setError(String(e)));
  }, [api]);
  useEffect(load, [load]);

  const rows = useMemo(() => {
    const filtered = accounts.filter((a) => {
      const key = search.toLowerCase();
      return !key || [a.name, a.domain, a.tax_no].some((v) => String(v ?? "").toLowerCase().includes(key));
    });
    return view ? applyView(filtered, view) : filtered;
  }, [accounts, search, view]);

  return (
    <section>
      <h2>{t(locale, "accounts.title")}</h2>
      <div className="toolbar">
        <input placeholder={t(locale, "accounts.search")} value={search} onChange={(e) => setSearch(e.target.value)} />
        <NewAccountForm api={api} locale={locale} onCreated={load} />
      </div>
      {error && <p role="alert">{error}</p>}
      <table>
        <thead>
          <tr>{columns.map((c) => <th key={c}>{columnLabel(locale, c)}</th>)}</tr>
        </thead>
        <tbody>
          {rows.map((account) => (
            <tr key={account.id} onClick={() => setSelected(sanitizeAccount(account, role))}>
              {columns.map((c) => (
                <td key={c}>{c === "updated_at" ? formatDate(locale, account.updated_at) : renderAccountCell(account, c, role)}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length === 0 && <p>{t(locale, "accounts.empty")}</p>}
      {selected && <AccountDetail account={selected} locale={locale} onClose={() => setSelected(null)} />}
      <ViewEditor api={api} locale={locale} onSaved={setView} />
    </section>
  );
}

function columnLabel(locale: Locale, column: string): string {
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

function NewAccountForm({ api, locale, onCreated }: { api: ApiClient; locale: Locale; onCreated: () => void }) {
  const [name, setName] = useState("");
  const [industry, setIndustry] = useState<string>(INDUSTRIES[INDUSTRIES.length - 1]);
  const [duplicates, setDuplicates] = useState<unknown[]>([]);
  const [reason, setReason] = useState("");
  const submit = async (override = false) => {
    const res = await api.createAccount({ name, industry, override_reason: override ? reason : undefined });
    if (res.status === "duplicates") {
      setDuplicates(res.candidates ?? []);
      return;
    }
    setDuplicates([]);
    setName("");
    onCreated();
  };
  return (
    <div className="new-account">
      <input placeholder={t(locale, "accounts.name")} value={name} onChange={(e) => setName(e.target.value)} />
      <select value={industry} onChange={(e) => setIndustry(e.target.value)}>
        {INDUSTRIES.map((i) => <option key={i}>{i}</option>)}
      </select>
      <button onClick={() => void submit(false)}>{t(locale, "accounts.new")}</button>
      {duplicates.length > 0 && (
        <div className="duplicates">
          <p>{t(locale, "accounts.duplicates")}</p>
          <input placeholder={t(locale, "accounts.overrideReason")} value={reason} onChange={(e) => setReason(e.target.value)} />
          <button onClick={() => void submit(true)}>{t(locale, "accounts.override")}</button>
        </div>
      )}
    </div>
  );
}

function AccountDetail({ account, locale, onClose }: { account: Account; locale: Locale; onClose: () => void }) {
  return (
    <div className="drawer">
      <h3>{t(locale, "accounts.detail")}</h3>
      <pre>{JSON.stringify(account, null, 2)}</pre>
      <button onClick={onClose}>{t(locale, "common.close")}</button>
    </div>
  );
}

function ViewEditor({ api, locale, onSaved }: { api: ApiClient; locale: Locale; onSaved: (view: SavedView) => void }) {
  const [name, setName] = useState("");
  const [columns, setColumns] = useState("name,status,industry,level");
  const save = async () => {
    const view: SavedView = {
      name,
      entity_type: "account",
      scope: "private",
      filter: { conditions: [] },
      sort: { field: "updated_at", direction: "desc" },
      columns: columns.split(",").map((c) => c.trim()).filter(Boolean),
    };
    await api.createSavedView(view);
    onSaved(view);
  };
  return (
    <div className="view-editor">
      <h3>{t(locale, "views.title")}</h3>
      <input placeholder={t(locale, "views.name")} value={name} onChange={(e) => setName(e.target.value)} />
      <input placeholder={t(locale, "views.columns")} value={columns} onChange={(e) => setColumns(e.target.value)} />
      <button onClick={() => void save()}>{t(locale, "views.save")}</button>
    </div>
  );
}

function PipelinePage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [items, setItems] = useState<Opportunity[]>([]);
  const load = useCallback(() => { api.listOpportunities().then(setItems).catch(() => undefined); }, [api]);
  useEffect(load, [load]);
  return (
    <section>
      <h2>{t(locale, "pipeline.title")}</h2>
      <table>
        <thead><tr><th>{t(locale, "accounts.name")}</th><th>{t(locale, "pipeline.stage")}</th><th>{t(locale, "pipeline.amount")}</th><th>{t(locale, "pipeline.expectedClose")}</th><th /></tr></thead>
        <tbody>
          {items.map((o) => (
            <tr key={o.id}>
              <td>{o.name}</td>
              <td>{o.stage}</td>
              <td>{o.amount_cents !== undefined ? (o.amount_cents / 100).toFixed(2) : "—"}</td>
              <td>{o.expected_close_date ?? ""}</td>
              <td>
                <button onClick={() => void api.transitionOpportunity(o.id, nextStage(o.stage)).then(load)}>
                  {t(locale, "pipeline.transition")}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function nextStage(stage: Opportunity["stage"]): string {
  const next: Record<string, string> = { S0: "S1", S1: "S2", S2: "S3", S3: "W", W: "S3", L: "S3" };
  return next[stage];
}

function DashboardPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [metrics, setMetrics] = useState<Array<{ code: string; name: string; value: unknown; unit: string }>>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    api.metrics("2026-01-01T00:00:00Z", "2026-12-31T23:59:59Z")
      .then((body) => setMetrics((body as { metrics: typeof metrics }).metrics))
      .catch((e) => setError(String(e)));
  }, [api]);
  return (
    <section>
      <h2>{t(locale, "dashboard.title")}</h2>
      {error && <p role="alert">{error}</p>}
      <div className="metrics">
        {metrics.map((m) => (
          <div className="metric" key={m.code}>
            <span>{m.code}</span>
            <strong>{String(m.value)} {m.unit}</strong>
            <small>{m.name}</small>
          </div>
        ))}
      </div>
    </section>
  );
}

function ImportPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [file, setFile] = useState<File | null>(null);
  const [message, setMessage] = useState("");
  const [mapping, setMapping] = useState('{"columns":{"name":"name","phone":"phone","email":"email","tax_no":"tax_no"}}');
  return (
    <section>
      <h2>{t(locale, "import.title")}</h2>
      <p>{t(locale, "import.exportHint")}</p>
      <input type="file" accept=".csv" onChange={(e) => setFile(e.target.files?.[0] ?? null)} />
      <textarea value={mapping} onChange={(e) => setMapping(e.target.value)} rows={4} aria-label={t(locale, "import.mapping")} />
      <button
        disabled={!file}
        onClick={() => {
          if (!file) return;
          file.text().then(async (text) => {
            const csv_base64 = btoa(unescape(encodeURIComponent(text)));
            const res = await api.request("/import/preview", {
              method: "POST",
              body: JSON.stringify({ file_name: file.name, file_hash: "web-ui", entity_type: "account", csv_base64, mapping: JSON.parse(mapping) }),
            });
            setMessage(JSON.stringify(res));
          });
        }}
      >
        {t(locale, "import.preview")}
      </button>
      {message && <pre>{message}</pre>}
    </section>
  );
}

function ConflictsPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  const [items, setItems] = useState<Conflict[]>([]);
  const load = useCallback(() => { api.listConflicts().then(setItems).catch(() => undefined); }, [api]);
  useEffect(load, [load]);
  return (
    <section>
      <h2>{t(locale, "conflicts.title")}</h2>
      {items.length === 0 && <p>{t(locale, "conflicts.empty")}</p>}
      {items.map((c) => (
        <div key={c.id} className="conflict">
          <p>{c.entity} {c.entity_id} · {c.conflict_fields.join(", ")}</p>
          <button onClick={() => void api.resolveConflict(c.id, "server").then(load)}>{t(locale, "conflicts.server")}</button>
          <button onClick={() => void api.resolveConflict(c.id, "client").then(load)}>{t(locale, "conflicts.client")}</button>
        </div>
      ))}
    </section>
  );
}

function SettingsPage({ api, locale }: { api: ApiClient; locale: Locale }) {
  return (
    <section>
      <h2>{t(locale, "nav.settings")}</h2>
      <h3>{t(locale, "custom.title")}</h3>
      <ul>
        {CUSTOM_FIELD_TYPES.map((type) => (
          <li key={type}>{t(locale, `customType.${type}`)}</li>
        ))}
      </ul>
      <p>{t(locale, "custom.indexed")} ≤ 3</p>
      <button onClick={() => void api.reloadProfile()}>{t(locale, "dashboard.refresh")}</button>
    </section>
  );
}
