# 单节点 MinIO 异地容灾目标（B 档）部署说明

> 单元：S9.B4；依据 `s9/design/dr.md` §3.4。本文是**运维部署说明**，不是自动化安装脚本。
> 当前环境无真实主机/凭据：文末「未测清单」明确哪些步骤未在真实主机验证。
> 不启用 HA/多副本双活；异地仅一个目标站点。

## 1. 主机与故障域

| 项 | 要求 |
|---|---|
| 故障域 | 与 CRM server **不同机器/房间/电源/网络**；同机部署不算异地 |
| 系统 | Arch Linux（与 CRM 同版本基线），`minio` 官方二进制 + systemd |
| 数据盘 | 独立磁盘 `/srv/minio/data`；推荐 2×512GB ZFS mirror（可用 ~512GB）或 4×256GB erasure 2+2 |
| 容量 | ≥256GB 可用；DB 归档 50MB×96/d + 附件 200GB + 保留余量 |
| 网络 | 只开 9000/9001 到内网/VPN；公网仅经 VPN 或反代，禁止裸奔 |
| 时钟 | NTP 开启（归档 slot 依赖 UTC 时间） |

## 2. 安装与 systemd

```bash
# 官方二进制（校验 sha256 后安装）
install -m 0755 minio /usr/local/bin/minio
install -m 0755 mc /usr/local/bin/mc
install -d -m 0700 /etc/minio/certs
install -d -m 0750 -o minio -g minio /srv/minio/data

# /etc/default/minio（0600 root:minio）
cat >/etc/default/minio <<'EOF'
MINIO_VOLUMES="/srv/minio/data"
MINIO_OPTS="--address 127.0.0.1:9000 --console-address 127.0.0.1:9001"
MINIO_ROOT_USER=dr-minio-admin
MINIO_ROOT_PASSWORD=<替换为 32+ 字节随机口令>
EOF
chmod 0600 /etc/default/minio
chown root:minio /etc/default/minio
```

```ini
# /etc/systemd/system/minio.service
[Unit]
Description=MinIO (CRM DR target)
After=network-online.target
Wants=network-online.target

[Service]
Type=notify
User=minio
Group=minio
EnvironmentFile=/etc/default/minio
ExecStart=/usr/local/bin/minio server $MINIO_OPTS $MINIO_VOLUMES
Restart=on-failure
RestartSec=5
LimitNOFILE=65536
# 加固
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=/srv/minio/data
EOF
systemctl daemon-reload && systemctl enable --now minio
```

`MINIO_ROOT_*` 只用于本机管理；CRM 侧使用 §5 的独立 IAM 用户，禁止把 root 凭据给 CRM。

## 3. TLS 与 CRM 侧 CA

```bash
# 证书放入 MinIO 约定目录（leaf 全链）
cp fullchain.pem /etc/minio/certs/public.crt
cp privkey.pem   /etc/minio/certs/private.key
chown -R minio:minio /etc/minio/certs && chmod 0600 /etc/minio/certs/private.key
chmod 0644 /etc/minio/certs/public.crt
systemctl restart minio

# CRM server 侧
install -m 0644 ca.pem /etc/crm/dr-ca.pem   # 仅公钥 CA，0644
```

- CRM 的 `dr.toml` 必须 `s3_tls = true` / `allow_http = false`；禁止回退明文。
- 证书到期前 30d 告警（cron/监控项示例）：

```bash
echo "0 8 * * * root openssl x509 -enddate -noout -in /etc/minio/certs/public.crt | \
  awk -F= '{print $2}' | xargs -I{} date -d {} +%s | \
  awk -v now=$(date +%s) '{if ($1-now < 2592000) print "minio cert <30d"}' | logger -t dr-cert"
```

## 4. 桶与生命周期

```bash
mc alias set dr https://dr.example.internal:9000 dr-minio-admin '<password>'
mc mb --ignore-existing dr/crm-dr
mc version enable dr/crm-dr
# 非当前版本 7 天过期（否则删除不回收容量；仅靠 versioning 兜底，不当备份）
mc ilm rule add dr/crm-dr --noncurrent-expire-days 7
# 明确不启用 Object Lock（与 GFS 删除冲突；防删由凭据分离 + versioning 兜底）
mc retention clear dr/crm-dr || true
```

- 桶内布局由 `crm-dr` 决定：`<instance_id>/archive/YYYY/MM/DD/...` 与 `<instance_id>/blobs/ab/cd/<sha256>`；对象不可覆盖。
- 不配置自动清理归档的 ILM；归档删除只由 `crm-dr prune` 用 `dr-delete` 凭据执行。

## 5. IAM：put 与 delete 分离

```bash
# 备份/日常上传：无 Delete
mc admin user add dr dr-put '<32+ 随机口令>'
cat >/tmp/dr-put.json <<'EOF'
{
  "Version": "2012-10-17",
  "Statement": [
    {"Effect": "Allow", "Action": ["s3:PutObject", "s3:GetObject",
      "s3:AbortMultipartUpload", "s3:ListMultipartUploadParts"],
     "Resource": ["arn:aws:s3:::crm-dr/INSTANCE/*"]},
    {"Effect": "Allow", "Action": ["s3:ListBucket", "s3:ListBucketMultipartUploads"],
     "Resource": ["arn:aws:s3:::crm-dr"],
     "Condition": {"StringLike": {"s3:prefix": ["INSTANCE/*"]}}}
  ]
}
EOF
mc admin policy create dr dr-put /tmp/dr-put.json
mc admin policy attach dr dr-put --user dr-put
# 显式拒绝匿名
mc anonymous set none dr/crm-dr

# prune：独立用户，额外 DeleteObject（只给对象 ARN，不给桶删除）
mc admin user add dr dr-delete '<另一条 32+ 随机口令>'
cat >/tmp/dr-delete.json <<'EOF'
{
  "Version": "2012-10-17",
  "Statement": [
    {"Effect": "Allow", "Action": ["s3:PutObject", "s3:GetObject",
      "s3:AbortMultipartUpload", "s3:ListMultipartUploadParts",
      "s3:DeleteObject"],
     "Resource": ["arn:aws:s3:::crm-dr/INSTANCE/*"]},
    {"Effect": "Allow", "Action": ["s3:ListBucket", "s3:ListBucketMultipartUploads"],
     "Resource": ["arn:aws:s3:::crm-dr"],
     "Condition": {"StringLike": {"s3:prefix": ["INSTANCE/*"]}}}
  ]
}
EOF
mc admin policy create dr dr-delete /tmp/dr-delete.json
mc admin policy attach dr dr-delete --user dr-delete
rm -f /tmp/dr-put.json /tmp/dr-delete.json
```

- CRM 的 `crm-dr-slot.service` / `crm-dr-daily.service` 只加载 `dr-put` 凭据；
  `crm-dr-prune.service` 才加载 `dr-delete`；两者通过 `LoadCredential`/`EnvironmentFile` 注入（0600）。
- 凭据不进仓库、不进证据、不进日志；`dr.toml` 只放 endpoint/bucket/region/recipient 与 CA 路径。

## 6. 容量与告警

- 最低 ≥256GB 可用；`<20%` 时 `crm-dr` status 置 `critical` 并**停传新附件**（不删归档、不伪造成功，DR-40）。
- 采集：`mc admin info dr`（容量/在线）+ node_exporter `node_filesystem_avail_bytes`（`/srv/minio/data`）。
- 建议告警规则：
  - `available / total < 20%` → critical（停传）；
  - MinIO 进程不在线 → critical；
  - 证书剩余 <30d → warn；
  - 最近成功备份 >30min → warn，>60min → critical（CRM 侧 `/admin/dr/status`）。
- CRC/磁盘错误：ZFS `zpool status -x` 纳入每日检查；scrub 月度。

## 7. 验证命令（有真实主机时执行）

```bash
systemctl status minio
curl -fsS --cacert /etc/crm/dr-ca.pem https://dr.example.internal:9000/minio/health/live
mc admin info dr
mc version info dr/crm-dr | head
mc ls --recursive dr/crm-dr | head
# 匿名必须 403
curl -s -o /dev/null -w '%{http_code}\n' https://dr.example.internal:9000/crm-dr/
# dr-put 不得能删：手工 DELETE 预期 403
mc rm dr/crm-dr/INSTANCE/__probe 2>&1 | grep -i 'denied\|forbidden\|Access'
# 真实 S3/MinIO 往返未实现自动用例（无 endpoint/凭据，不能伪造通过）。
# 本单元只做：cargo check -p crm-server --bins 编译门禁 + MemoryBackend 契约测试。
# 证据：s9/evidence/b4/IMPL-A.md（batch A 编译检查）与 s9/evidence/b4/s9_dr-tests-b.log
# 有真实环境后再补 dr_s3_roundtrip（DR-03）并以真实 endpoint/凭据跑，不写入仓库。
```

## 8. 管理员离线备份（非本方案自动项）

- 离线保存：MinIO 版本/配置、`/etc/default/minio`、TLS 证书+私钥、IAM 策略 JSON、
  `dr.toml` 的 recipient 指纹卡、DR identity（另一介质）与恢复码（分开存放）。
- 每季度与 CRM 恢复演练一起核对：`dr_key_fps`、桶策略、证书有效期、容量水位。
- identity 与恢复码**同时丢失 = 永久不可恢复**（设计 D2）；不把 identity 放服务器。

## 9. 未测清单（如实）

- **未测（无凭据/无真实主机）**：MinIO 安装、systemd 启动、TLS 握手、`mc` 策略生效、
  versioning/NoncurrentVersionExpiration、匿名拒绝、`dr-put` 无删除权限的实测。
- **未测（无真实链路）**：真实 S3 五方法往返（DR-03）、SFTP 往返（DR-04）、
  MinIO IAM/匿名 list（DR-05）、真实 200GB 附件恢复带宽（242.42Mbps）与 `degraded_full_blob`。
- **未测（无真实 systemd）**：`OnFailure=crm-dr-alert@%n.service` 真正拉起告警 unit；
  本地演练只模拟 unit/退出码/journald 行。
- **未测**：SFTP host key 固定与 rename 竞态（DR-04/07b/41）、S3 证书不匹配（DR-42）。
- 文档中的口令/证书路径均为占位符；部署时必须替换并只存 0600 文件。
