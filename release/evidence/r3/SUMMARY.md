# R3 部署件与运维文档摘要（2026-12-15）

- 单元：R3（fresh worker + 主会话复核；未改业务代码/STATE/queue/其它 release 文档；提交/tag 由主会话在 verifier PASS 后执行）。
- 结论：**完成，独立 verifier PASS（2026-12-15）**（`full-gate.sh r3` 结果见下表）；`/health` 200、首启管理员登录、0644 密钥拒绝反例、同源 Web 运行期注入与代理语义模拟均有原始日志。
- 新增：`scripts/systemd/crm-server.service`、`scripts/systemd/crm-server.env.example`、`scripts/proxy/{nginx.conf,caddy.Caddyfile,runtime-config.js,install-web.sh}`、`docs/release/DEPLOY.md`；证据本目录。

## 命令、退出码与关键结果

| 命令 | 退出码 | 关键结果（原始日志） |
|---|---|---|
| `systemd-analyze verify scripts/systemd/crm-server.service` | 1 | 仅因本机不存在 `/usr/local/bin/crm-server` 失败（`unit-env-verify.log`） |
| `systemd-analyze --root=<临时root> verify /etc/systemd/system/crm-server.service` | 0 | 隔离 root 放入真实 R2 二进制、临时 passwd(crm)、env、0400 key 后 PASS（`unit-env-verify.log`） |
| 单元/env 一致性检查 | 0 | User/Group=crm、EnvironmentFile、LoadCredential=crm_key、ExecStart、Restart、After、StateDirectory 各命中 1；env 模板 5 个变量齐全、无 64-hex/开发口令明文（`unit-env-verify.log`） |
| 冒烟：R2 `crm-server` + 临时目录/随机密钥/随机端口 | 0 | 正例 1（`CRM_KEY_FILE` 0600）：`/health` 200、首启输出 `初始化：<admin_id>`、login 200、`must_change_pwd=true`、`/auth/me` 200；正例 2（`CREDENTIALS_DIRECTORY/crm_key` 0400）：`/health` 200；均已停止、临时目录删除、残留 0（`smoke.log`、`smoke-server*.log`、`smoke-init-output.log`） |
| 反例：`CRM_KEY_FILE` 0644 | 2（server 拒绝） | stderr 含 `权限过宽（644）`；`db_created=no`、`blob_dir_created=no`；无密钥泄露（`counterexample-key-perm.log`、`smoke.log`） |
| `scripts/proxy/install-web.sh dist/r2/web/dist <临时静态根>` + 临时 Python 同源反代 | 0 | 注入 1 个同源 `/crm-runtime-config.js` 标签且在 module script 前、CSP 保留、重跑幂等；`/`、`/crm-runtime-config.js`、`/api/health`、`/api/auth/login` 均 200；构建 JS 含 `__CRM_API_BASE__` 读取（`proxy-test.log`、`runtime-base-check.log` 更正单文件 grep 统计为 1） |
| nginx/Caddy 配置核对 | 0 | `location /api/`+`proxy_pass ...8787/`、`client_max_body_size 200m;`、`handle_path /api/*`、`max_size 200MB`、静态根 `/usr/share/crm-car/web` 均命中（`proxy-test.log`）；本机无 nginx/caddy，未做真实语法/运行验证 |
| `bash release/scripts/full-gate.sh r3` | 0 | `RELEASE GATE PASS · r3`：cargo **316 passed/0 failed**（57 个 test result 汇总）；Web **30**（7 文件）；desktop **8**；tsc/fmt/fmt_desktop 0 字节无错；static ok=true checked=14 failures=[]；verify selftest exit 0；verify report ok=true checked=58 hard_failures=[] warnings=[]；workspace PASS（`full-gate-console.log`、`cargo_test.log`、`web_test.log`、`desktop_test.log`、`static.log`、`verify_report.log`、`workspace.log`） |

## 证据与未测/风险

- 证据：本目录 `SUMMARY.md`、`unit-env-verify.log`、`smoke.log`、`smoke-server.log`、`smoke-server-credential.log`、`smoke-init-output.log`、`counterexample-key-perm.log`、`proxy-test.log`、`proxy-test-server.log`、`runtime-base-check.log`、`full-gate-console.log`、`cargo_test.log`、`web_test.log`、`web_tsc.log`、`fmt*.log`、`desktop_test.log`、`static.log`、`verify_*.log`、`workspace.log`。
- 未测：本机无 nginx/caddy（配置真实语法/运行/TLS 未测）；无 `crm` 用户与 root，真实 systemd 启动/`StateDirectory`/`LoadCredential`/加固未在系统实例验证；R3 未重跑改密、备份恢复、crm-dr 实操与真实 S3/SFTP 后端；RPO 15min 为 timer 名义周期（`RandomizedDelaySec=300`，实际可能约 20min）。
- 风险/待 R4 处理：`crm-dr` 当前实现从 `dr.toml` 读取 S3/SFTP 凭据（与 `s9/design/dr.md` 的 LoadCredential/dr.env 设计不一致，已在 `DEPLOY.md` §7 如实标注）；`INSTALL/UPGRADE/ROLLBACK` 由 R4 生成；`crm-dr-*` systemd 单元仓库未提供。证据/日志无真实密钥、口令、token。
- 下次第一条命令：R4 开工前复跑 `bash release/scripts/workspace-selfcheck.sh && bash release/scripts/full-gate.sh r3`。

## 独立 verifier 与主会话复核（2026-12-15）

- 独立 fresh verifier：**PASS**（无 FAIL）。独立复跑门禁等价命令全部 exit 0：cargo **316 passed/0 failed**、Web **30**、desktop **8**、tsc/fmt 空、static ok=true checked=14 failures=[]、verify report ok=true checked=58 hard=[] warnings=[]、workspace PASS；隔离 root `systemd-analyze --root verify` exit 0；临时 DB/key 冒烟 `/health` 200、admin 登录 200、`/auth/me` 200；0644 key exit 2；`install-web.sh` 注入/幂等/缺源反例通过；仓库仅 R3 白名单文件，无秘密/残留进程/临时文件；s9* tag 未动。
- verifier findings 及处理：① [一般] DEPLOY §7 补充“15min 仅 DB 稳态 RPO、RPO_blob 可显著更久（10GB@20Mbps≈81.7min、首次 200GB≈22.5h）、RTO 2h 依赖并发恢复下行 ≥242.42Mbps 与人工值班”；② “40/0600”改“0400/0600”；③ Caddy `max_size` 改 `200MiB`（与 nginx `200m`/后端 200 MiB 一致）；④ nginx 明示两个 `server` 块一起放；⑤ 复现脚本作为建议留 R5 固化（R3 原始日志已落盘）。verifier 复核修正后仍为 **PASS**。
- 主会话独立验证：修正后最终 `bash release/scripts/full-gate.sh r3` **exit 0**（日志即本目录最新 full-gate 各文件）；独立冒烟 `/health` 200、admin 登录 200、`must_change_pwd=true`、`/auth/me` 200、进程与临时目录清理；0644 key exit 2、stderr 含“权限过宽（644）”、未创建 DB/blob；隔离 root `systemd-analyze --root verify` exit 0；`install-web.sh` 注入/幂等验证通过。
- 仍未测/边界：本机无 nginx/caddy，反代真实语法/运行/TLS 未测；无 `crm` 用户/root，真实 systemd 启动与加固未在系统实例验证；R3 未做改密、备份恢复与 crm-dr 实操；详见 `docs/release/DEPLOY.md` §9。
