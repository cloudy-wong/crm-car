<a name="readme-top"></a>

<div align="center">
  <h1 align="center">CRM-Car</h1>
  <p align="center"><strong>Local-first B2B CRM for small sales teams</strong></p>
  <p align="center">Arch Linux desktop · Windows online client · Android online client · Web · self-hosted sync service</p>
</div>

<div align="center">
  <a href="https://github.com/cloudy-wong/crm-car/blob/master/LICENSE"><img src="https://img.shields.io/github/license/cloudy-wong/crm-car?style=for-the-badge&color=blue" alt="MIT License"></a>
  <a href="https://github.com/cloudy-wong/crm-car/stargazers"><img src="https://img.shields.io/github/stars/cloudy-wong/crm-car?style=for-the-badge&color=blue" alt="GitHub stars"></a>
  <img src="https://img.shields.io/badge/status-v0.2.0%20released-brightgreen?style=for-the-badge" alt="Status: v0.2.0 released">
  <img src="https://img.shields.io/badge/tests-317%20%2B%2045%20%2B%209%20passed-brightgreen?style=for-the-badge" alt="Tests passed">
  <br/>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20Android-1793D1?style=for-the-badge" alt="Platform: Linux / Windows / Android">
  <img src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/Tauri-2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/React-18-61DAFB?style=for-the-badge&logo=react&logoColor=black" alt="React 18">
  <br/>
  <img src="https://img.shields.io/badge/SQLCipher-AES--256-4B8BBE?style=for-the-badge" alt="SQLCipher AES-256">
  <img src="https://img.shields.io/badge/sync-incremental%20%2B%20field--level-2F6FED?style=for-the-badge" alt="Incremental sync">
  <img src="https://img.shields.io/badge/attachments-SHA--256%20%2B%20AES--256--GCM-2F6FED?style=for-the-badge" alt="Encrypted attachments">
  <hr>
</div>

**English** | [简体中文](./README.zh-CN.md)

CRM-Car is a self-hosted, local-first CRM built for **5–30 person B2B sales teams**. It ships as an Arch Linux desktop app (Tauri 2 + SQLCipher), a React/TypeScript web client, a self-hosted Rust sync service, and (since 0.2.0) Windows/Android online clients. All clients share one domain model, one migration set and one server-enforced rule set; the Windows/Android clients reuse the web UI and connect to a self-hosted `crm-server`.

Manage **accounts, contacts, opportunities, contracts and line items, products, activities, tasks and tags**; enforce **16 business rules** across **5 state machines**; extend the data model with **12 custom field types** and saved views; import/export CSV and XLSX; run **12 sales metrics and 10 charts**; and collaborate with role/scope permissions, field-level masking, append-only audit and conflict-resolving sync. Desktop data lives in an encrypted local database and remains available offline.

> [!IMPORTANT]
> This is a **verified delivery**, not a prototype. Scope, acceptance matrix, evidence and known gaps are recorded in the [acceptance report](./deliverables/施工与验收报告.md) (Chinese), the [status file](./docs/STATUS.md) and the [S9 state](./s9/STATE.md). Current status: **v0.2.0 released** (adds Windows/Android online clients and the UI quality remediation; tag [`v0.2.0`](https://github.com/cloudy-wong/crm-car/tree/v0.2.0)). S9 was delivered at tag `s9`; full gate passing, R-001…R-018 acceptance matrix complete.

<p align="center">
  <img src="./deliverables/evidence/png/chart-export.png" alt="Chart export example" width="640">
  <br/>
  <sub>Example PNG chart export produced by the built-in analytics module.</sub>
</p>

## 📸 Screenshots

<p align="center">
  <img src="./docs/images/crm-car-customer-detail.png" alt="CRM-Car customer detail view" width="820">
  <br/>
  <sub>Customer detail with live records, editable fields and attachments in the Arch Linux desktop app (demo data).</sub>
</p>

| Customer list | Sync conflict resolution |
|:---:|:---:|
| ![CRM-Car customer list](./docs/images/crm-car-customer-list.png) | ![CRM-Car sync conflict resolution](./docs/images/crm-car-sync-conflict.png) |
| Customer list with filters and saved views | Server/local conflict adjudication |

## ⚡ Quick Start

CRM-Car is developed and verified on **Arch Linux**. Prerequisites:

- Rust 1.85 or newer with a C toolchain (SQLCipher and OpenSSL are vendored through `rusqlite`)
- Node.js 20 or newer and pnpm
- Python 3 (repository scripts and gates)
- For the desktop app: GTK, WebKitGTK 2.54+ and libsecret

### Web app + sync server

```bash
pnpm --dir web install
bash scripts/dev.sh
```

- Web UI: <http://localhost:5173>
- Sync server: <http://127.0.0.1:8787>
- The first login is `admin` / `AdminPassw0rd!` and **forces a password change**. Set `CRM_ADMIN_PASSWORD` to choose a different bootstrap password.
- `scripts/dev.sh` uses a fixed development key and `data/crm-server.db`. Do not reuse that key in production: configure `CRM_KEY_FILE` (mode 0600/0400) or a systemd credential, and set `CRM_ADMIN_PASSWORD`, `CRM_DB` and `CRM_BIND` explicitly.
- For remote deployments, put the server behind a same-origin reverse proxy. The default build binds `127.0.0.1:8787` and allows the dev origins plus the Tauri WebView origins (`http(s)://tauri.localhost`, `tauri://localhost`); add other origins with a comma-separated `CRM_CORS_ORIGINS`. Opening the dev UI through `localhost` is still recommended.

### Desktop app

```bash
pnpm --dir web build
(cd desktop/src-tauri && cargo build)
./desktop/src-tauri/target/debug/crm-desktop
```

Start the sync server first. On first launch the desktop asks for the **server URL**, your CRM login, and a **local profile unlock password**; later launches unlock locally. Each user has an isolated profile directory, SQLCipher key, device token and sync cursor under `$XDG_DATA_HOME/crm-car/profiles/<ulid>` (default `~/.local/share/crm-car`). Only one profile can be active in a process; switching accounts requires quitting first.

An offline unlock is **read-only** until the profile can refresh against the server. Conflicts and server rejections are never silently discarded: they are stored and surfaced in the UI.

> [!NOTE]
> Passing a pre-S9 database with `CRM_DB` triggers a one-time `LegacyMigrate` into the `admin` profile on first launch. Keep a backup before migrating.

### Sample data

```bash
# Small development dataset
bash scripts/seed.sh --accounts 3000 --contacts 3000 --opps 3000 --activities 3000

# Full performance dataset (takes longer)
bash scripts/seed.sh --accounts 100000 --contacts 200000 --opps 300000 --activities 200000
```

### Package for Arch Linux

The desktop is packaged as a pacman package (`crm-car-bin`). The exact verified `tauri build --bundles pacman` and `makepkg` steps, including the isolated root install/uninstall test, are listed in the [status file](./docs/STATUS.md).

## ✨ Features

| Area | What you get |
|---|---|
| **Master data** | Accounts with a ≤5-level hierarchy and cycle-safe moves, contacts with one primary per account, opportunities (S0–S3 / W / L), contracts with line items (0.01 tolerance check), products, activities, tasks and tags. |
| **Sales workflow** | 5 state machines and 16 business rules: duplicate detection (name/domain/tax number/phone+similarity), merge with 7-day undo, win validation, due reminders, stale-opportunity tasks, automatic customer promotion and batch actions. |
| **Customization & data ops** | 12 custom field types, role-filtered values, saved views (private/team/all), ranked keyword search, CSV/XLSX import with preview-only dry run and chunked rollback, filtered CSV/XLSX export with masking at the service layer. |
| **Analytics** | 12 metrics (M-01…M-12) and 10 charts (C-01…C-10), CSV and PNG export, drill-down, and a 5-minute metric cache invalidated by writes. |
| **Multi-user** | Admin user-management UI/API, teams, roles (`admin`, `director`, `manager`, `rep`, `viewer`), scopes (`self`, `team`, `team_tree`, `all`), server-side field masking for amounts, tax IDs, phones and internal notes, last-admin protection, forced password change and lockout after repeated failures. |
| **Sync & conflict handling** | Incremental `change_log` sync with `change_id` idempotency, `row_version` optimistic locking, field-level auto-merge for disjoint edits, conflict table plus UI adjudication, tombstones, server-authoritative identity sync and controlled owner/team transfer with visible `rejected(server)` items. |
| **Desktop** | Tauri 2 shell with an embedded axum server and local SQLCipher, one profile per user, first login online, offline unlock read-only, legacy migration, and a background sync loop with manual “Sync now”. |
| **Windows / Android online clients** | Tauri 2 shells reuse the same React/TS UI and configure a self-hosted server address on the login page; a Windows NSIS installer and an Android universal APK (arm64-v8a + x86_64) ship in 0.2.0. They require a reachable `crm-server` and do not provide a local offline database or DPAPI. |
| **Attachments** | SHA-256 content addressing, 4 MiB resumable chunks, files up to 200 MB, deduplication, AES-256-GCM, server-managed CEK/KEK, admin-only internal attachments streamed from the server, and client-side on-demand download with retry, offline queue and GC. |
| **Operations** | 15-minute WAL-based incremental local backups, daily full snapshots, encrypted offsite snapshots to S3-compatible storage or SFTP (age), GFS retention, restore/verify/drill CLI, and a verified 30-user / 30-minute concurrency soak. |

## 🏗️ Architecture

```text
core/          Rust domain: models, rules, 6 ports, SQLCipher store, sync, profiles, attachment client, backup
server/        axum API: auth, admin, sync, export, attachment service, disaster recovery; SQLCipher DB
web/           React 18 + TypeScript + Vite client
desktop/       Tauri 2 shell: embedded local axum server + local SQLCipher, loads the web build
migrations/    0001…0006 reversible SQL migrations (PRAGMA user_version = 6)
requirements/  Read-only requirements (E01–E22, R-001…R-018, BR rules)
specs/         Read-only implementation handbook (sync protocol v1, encryption, metrics)
kit/           Report verifier and report template
deliverables/  Acceptance report, performance data and evidence
s9/            S9 plans, designs, evidence and state
```

- **One write path.** Every mutation goes through `M7 authorization → M10 audit (same transaction) → M11 cache invalidation`. Audit failure rolls the whole transaction back; cross-module raw `UPDATE`s are rejected by the static audit.
- **One domain model.** Desktop and web share the same Rust rules and the same migrations. Sync is an incremental HTTP protocol (`since`/`seq` cursors, `device_id`, `change_id`, `base_fields`) — never direct database access.
- **Append-only history.** `stage_history`, `audit_log`, `merge_log` and `change_log` reject `UPDATE`/`DELETE` with database triggers. Business keys are client-side ULIDs and deletes are tombstones.
- **Data model.** 22 business entities (E01–E22) plus support tables — 44 tables total at `user_version = 6`.
- **Ports.** `Repository`, `Notifier`, `Clock`, `Files`, `Identity`, `Fx` are injected; tests substitute deterministic implementations.

## 🔐 Security & privacy

- **At rest.** SQLCipher AES-256 page encryption for databases; AES-256-GCM for attachment blobs; per-profile keys. The web master key is derived with Argon2id (64 MB, t=3, p=4) and used through WebCrypto in memory only.
- **Desktop keys.** Secret Service through PAM, a 0600/0400 key file, or a systemd credential; recovery codes cover moving a database to another machine.
- **Authentication.** Argon2id password hashing, minimum length 12, forced change on first login/reset, 5 failed attempts → 15-minute lock, 15-minute access tokens and 7-day revocable refresh tokens bound to user and device. Only SHA-256 hashes of tokens are stored.
- **Authorization.** Role × module × operation and record scope are enforced on the server. Field visibility is applied for tax IDs, mobile numbers, amounts and internal notes; writes to invisible fields are ignored and audited as `denied`. Conflict resolution cannot write hidden fields.
- **Audit.** Append-only `audit_log` records actor, before/after values, result and reason. Audit failure rolls back the business write and cache invalidation.
- **Deployment boundary.** CRM-Car is a single-team, self-hosted deployment — not a multi-tenant SaaS. Review the boundaries below before exposing it beyond a trusted network.

## 📦 Release

Current version: **0.2.0**. It adds a Windows x64 online client (NSIS installer) and an Android online client
(universal APK, arm64-v8a + x86_64) on top of 0.1.0 (Arch Linux desktop, Web, server, backup/DR), and includes
the 2026-12-17 UI quality remediation. The release package contains the Windows/Android clients, the Arch
pacman package, server, Web build, source archive and checksums; rebuild with `bash scripts/release.sh`
(requires the client toolchains) followed by `bash scripts/release/assemble-release.sh`. Release notes are in
[GitHub Release v0.2.0](https://github.com/cloudy-wong/crm-car/releases/tag/v0.2.0) and
[`docs/release/RELEASE-NOTES.md`](./docs/release/RELEASE-NOTES.md). Untested boundaries remain as listed in
the known limitations.
[GitHub Release v0.2.0](https://github.com/cloudy-wong/crm-car/releases/tag/v0.2.0) assets:
`crm-car-v0.2.0.tar.gz` (complete package), `CRM-Car_0.2.0_x64-setup.exe`,
`CRM-Car_0.2.0_universal.apk`, `crm-car-bin-0.2.0-1-x86_64.pkg.tar.zst`,
`crm-car-0.2.0-src.tar.gz`, and `crm-car-v0.2.0-assets.sha256`.

| Release document | Contents |
|---|---|
| [Release notes](./docs/release/RELEASE-NOTES.md) | 0.2.0 scope, current release status, upgrade notes |
| [Windows / Android online clients](./docs/release/PLATFORM-CLIENTS.md) | Architecture, CORS, build prerequisites, installation and untested boundaries |
| [Known limitations](./docs/release/KNOWN-LIMITATIONS.md) | The 17 historical untested items from acceptance report §10.2, non-goal boundaries and 0.2.0 client status |
| [Install](./docs/release/INSTALL.md) | Arch x86_64 desktop pacman install; Windows/Android online clients; server install (user, dirs, key, env, systemd, migrations, health); same-origin web, proxy and TLS |
| [Upgrade](./docs/release/UPGRADE.md) | Backup-first upgrade, automatic `user_version=6` migration, server, web and desktop upgrade and verification |
| [Rollback](./docs/release/ROLLBACK.md) | Code/binary rollback, `crm-backup`/`crm-dr` restore, desktop profile restore and verification |
| [Deploy](./docs/release/DEPLOY.md) | Deployment topology, systemd/keys, same-origin reverse proxy, backup timer, DR entry, logs and R3 untested boundaries |
| [CHANGELOG](./CHANGELOG.md) | 0.2.0 and 0.1.0 capability summaries and upgrade notes |
| [Third-party notices](./docs/release/THIRD-PARTY-NOTICES.md) | Dependency names/versions/licenses generated offline from the lockfiles |
| [SBOM](./docs/release/SBOM.json) | CycloneDX 1.5 JSON dependency inventory (same source as the notices) |
| [Release docs index](./docs/release/README.md) | Index of release documents and generation/check commands |

Version check: `bash scripts/release/check-versions.sh`. Regenerate notices/SBOM:
`python3 scripts/release/gen-third-party.py`. Documentation consistency check:
`python3 scripts/release/check-release-docs.py`.

## 📖 Documentation

| Document | Contents |
|---|---|
| [Release documents](./docs/release/README.md) | Install, upgrade, rollback, deploy, release notes, known limitations, third-party notices, SBOM |
| [CHANGELOG](./CHANGELOG.md) | Version history and upgrade notes |
| [Acceptance report](./deliverables/施工与验收报告.md) | Chinese; 11 sections, R-001…R-018 acceptance matrix, evidence and untested items |
| [Status](./docs/STATUS.md) | Current stage, gates, handoff notes and reproducible commands |
| [Requirement → test matrix](./docs/R-MATRIX.md) | R-001…R-018 and their test cases |
| [S9 state](./s9/STATE.md) | S9 units, evidence, gates and residual risks |
| [Windows/Android online clients](./docs/release/PLATFORM-CLIENTS.md) | Online client architecture, build and installation |
| [S9 designs](./s9/design/) | Identity/permissions, attachments, disaster recovery |
| [Sync protocol mapping](./docs/S8.4-B-同步协议映射.md) | Local database ↔ server sync semantics |
| [Incremental backup design](./docs/S8.4-D-页级增量设计.md) | 15-minute WAL-based local backups |
| [Tauri manual checklist](./docs/Tauri-手测清单.md) | Desktop manual test steps |
| [AGENTS.md](./AGENTS.md) | Working contract for the delivery workflow (Chinese) |
| [Requirements](./requirements/) and [Specs](./specs/) | Source requirements and implementation handbook (Chinese) |

If you continue development in a DSH session, read [AGENTS.md](./AGENTS.md) first, then [docs/STATUS.md](./docs/STATUS.md).

## 🧪 Verification

```bash
# Unit and integration tests
cargo test --workspace
pnpm --dir web test
cargo test --manifest-path desktop/src-tauri/Cargo.toml

# Static audit, full gate, and delivery self-check
python3 scripts/static_check.py --repo .
bash s9/scripts/full-gate.sh 12
python3 kit/scripts/verify.py --report deliverables/施工与验收报告.md --repo .
```

Latest verification (2026-12-17, 0.2.0 platform-client stage):

| Check | Result |
|---|---|
| `cargo test --workspace` | **317 passed / 0 failed** |
| Web tests | **45 passed / 9 files** |
| Desktop tests | **9 passed** |
| Windows/Android shell tests | **2 passed each** |
| Static audit | `ok=true`, 14 checks |
| Report verifier | **0 hard failures, 0 warnings** |

- **30 users × 30 minutes** (`bash scripts/s9_load.sh --minutes 30`): 131,694 requests, 73.14 rps, 0 errors, 0 HTTP 5xx, 0 `SQLITE_BUSY`, 0 lost updates. P95: list 89.38 ms, search 139.61 ms, save 18.81 ms, push 17.51 ms, pull 88.57 ms. Raw data in `deliverables/evidence/s9-load.json`.
- **Reference-scale P95** (report §9.5): list 138.3 ms, search 120.8 ms, save 7.4 ms, 50 000-row import 15.3 s, 12-metric report 1467.9 ms, startup 182.4 ms.
- Evidence is stored under `deliverables/evidence/` and `s9/evidence/`.

## ⚠️ Known limitations

- Real S3/MinIO and SFTP round-trips, TLS/CA, IAM and host-key behaviour were not exercised (no backend or credentials in the verification environment). Offsite DR bandwidth (200 GB at 242.42 Mbps) is a formula-based estimate. Real systemd `OnFailure` handling and a production `E19` audit row for restores are not wired.
- Desktop GTK dialogs are not automated; the second-instance lock is covered through a core subprocess. Real desktop↔server TCP end-to-end coverage for identity, ownership and attachments is not present; client-side 200 MB end-to-end download/crash recovery is not present; internal attachments have no UI viewer yet.
- The user-management UI is covered by jsdom and a mocked API, not a real browser.
- The rejected-items list reads the local sync table; its visibility against a standalone sync server is not end-to-end verified.
- Windows and Android are **online** clients; local offline databases, Windows DPAPI, mobile background sync and system notifications are outside 0.2.0. The Windows client has not been run on a real Windows host and Android was verified only on an API 37 x86_64 emulator; neither has Windows/Android code signing or store distribution.
- 2FA/SSO, email recovery, automatic HA failover, deb/rpm/AppImage packages, auto-update and Windows Authenticode signing are out of scope.
- CSV and XLSX are supported; legacy `.xls` and ODS are not.

The complete list with reasons is in §10.2 of the [acceptance report](./deliverables/施工与验收报告.md).

## 🤝 Contributing

Contributions are welcome via GitHub Issues and Pull Requests (<https://github.com/cloudy-wong/crm-car>).

- Read [AGENTS.md](./AGENTS.md) before changing code. `requirements/` and `specs/` are read-only inputs.
- Every behaviour change needs positive and negative tests plus evidence; keep [docs/STATUS.md](./docs/STATUS.md) and the acceptance report in sync.
- Keep the write path unified, append-only tables append-only, and failures audited.
- Run the verification block above (or `bash s9/scripts/full-gate.sh 12`) before opening a pull request.
- Commit messages follow `S<stage>: ...` or `S9.<unit>: ...`; stage tags are `s<n>` or `s9.<unit>`.
- Do not commit binaries, temporary databases, secrets or log files.

For security reports, please contact the repository owner privately instead of opening a public issue.

## 📈 Status & roadmap

| Stage | Scope | Status |
|---|---|---|
| S0–S8 | Skeleton, data model, sync, permissions/audit, master data, contracts, customization, analytics | Delivered |
| S8.1–S8.4 | XLSX, runtime verification, desktop offline, local↔remote sync, 15-minute incremental backup | Delivered |
| S9 | Multi-user, identity sync, desktop profiles, permission alignment, owner transfer/rejection UX, 30-user concurrency, attachment sync, disaster recovery | Delivered (tag `s9`) |

Per-unit history lives in [s9/ROADMAP.md](./s9/ROADMAP.md) and [s9/STATE.md](./s9/STATE.md). Non-goals for this release are listed in [AGENTS.md](./AGENTS.md) §2 and in the acceptance report.

## 📜 License

Distributed under the MIT License. See [LICENSE](./LICENSE) for details. Copyright (c) 2026 Cloudy Wong.

## 🙏 Acknowledgements

CRM-Car builds on the Rust and web open-source ecosystem: Rust, Tauri, axum, rusqlite/SQLCipher, React, Vite, and the crates and packages recorded in `Cargo.lock`, `desktop/src-tauri/Cargo.lock` and `web/pnpm-lock.yaml`. Thanks to the maintainers of those projects.

[back to top](#readme-top)
