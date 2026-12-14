# Third-Party Notices

> 本文件由 `scripts/release/gen-third-party.py` 离线生成，与同目录 `SBOM.json` 使用同一数据源、同一许可证判定规则。生成过程不联网，只读取锁文件与本机已有许可证元数据。
> 生成时间（UTC）：`2026-12-14T21:04:47Z`；项目版本：`0.1.0`。
> 复现命令：`python3 scripts/release/gen-third-party.py`。

## 1. 数据源与计数

| 输入文件 | SHA-256 |
|---|---|
| `Cargo.lock` | `8412270bfd3c83b95e0088e8c0fce746b7b5ee7cae94c12565d0b8c8b5fb4fa6` |
| `desktop/src-tauri/Cargo.lock` | `cc0f2d94f1204469e58351bab51455ea2a8481456f510538dce356df2e282541` |
| `web/pnpm-lock.yaml` | `6327fb4e51424024ca3b48008e6390a0fd862cad6161d652290025fbc014e0b8` |
| `Cargo.toml` | `3f08d7eec1a00ea723db90838f361fd18e9ffe137f533e7487208359b9114933` |

| 生态 | 锁文件 | 锁文件内包条目 | 第三方条目 | 去重后第三方包 | 许可证已知 | UNKNOWN |
|---|---|---:|---:|---:|---:|---:|
| Rust | `Cargo.lock` | 353 | 351 | 600 | 482 | 118 |
| Rust | `desktop/src-tauri/Cargo.lock` | 603 | 600 | （与上行合并去重） | （同左） | （同左） |
| npm | `web/pnpm-lock.yaml` | 260 | 260 | 260 | 188 | 72 |

SBOM 组件数：**860**（Rust 去重后 600 + npm 260）；许可证 UNKNOWN 合计：**190**（Rust 118，npm 72）。

说明：
- 许可证元数据来源：本机 cargo registry 的 `registry/src/<crate>-<ver>/Cargo.toml` 或 `registry/cache/<crate>-<ver>.crate` 内 `Cargo.toml`；npm 为 `web/node_modules` 下已安装包的 `package.json`。
- 标记 `UNKNOWN（本地无 license 元数据）` 的条目，是本机缓存/已安装目录中找不到对应许可证元数据的依赖（多为其他平台的可选二进制包或未下载到本机的平台相关 crate）。本清单不猜测、不编造其许可证；如需补齐，在有网络/完整缓存的环境重跑本脚本即可。
- 工作区自有 crate（`crm-core`、`crm-server`、`crm-desktop`，MIT）不属于第三方依赖，未列入本清单；项目自身许可见根 `LICENSE`。
- 本文件是依赖清单与许可元数据汇总，不替代各依赖自带的完整许可文本；分发时以各依赖原始许可为准。

## 2. Rust crates（去重后 600 个）

| 包名 | 版本 | 许可证 | 来源锁文件 |
|---|---|---|---|
| `adler2` | `2.0.1` | 0BSD OR MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `aead` | `0.5.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `aes` | `0.8.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `aes-gcm` | `0.10.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `age` | `0.10.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `age-core` | `0.10.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ahash` | `0.8.17` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `aho-corasick` | `1.1.5` | Unlicense OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `alloc-no-stdlib` | `3.0.0` | BSD-3-Clause | `desktop/src-tauri/Cargo.lock` |
| `alloc-stdlib` | `0.3.0` | BSD-3-Clause | `desktop/src-tauri/Cargo.lock` |
| `android_system_properties` | `0.1.7` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `anyhow` | `1.0.105` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `arc-swap` | `1.9.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `argon2` | `0.5.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `async-channel` | `2.5.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `async-trait` | `0.1.92` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `atk` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `atk-sys` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `atoi_simd` | `0.18.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `atomic-waker` | `1.1.2` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `autocfg` | `1.5.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `axum` | `0.7.9` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `axum-core` | `0.4.5` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `base32` | `0.5.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `base64` | `0.21.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `base64` | `0.22.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `base64` | `0.23.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `base64ct` | `1.8.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `basic-toml` | `0.1.10` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `bech32` | `0.9.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `bit-set` | `0.11.1` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `bit-vec` | `0.10.2` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `bitflags` | `2.13.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `blake2` | `0.10.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `block-buffer` | `0.10.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `block-buffer` | `0.12.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `block2` | `0.6.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `brotli` | `9.1.5` | BSD-3-Clause AND MIT | `desktop/src-tauri/Cargo.lock` |
| `brotli-decompressor` | `6.4.2` | BSD-3-Clause/MIT | `desktop/src-tauri/Cargo.lock` |
| `bs58` | `0.5.1` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `bumpalo` | `3.20.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `bytemuck` | `1.25.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `byteorder` | `1.5.1` | Unlicense OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `bytes` | `1.12.2` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cairo-rs` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `cairo-sys-rs` | `0.22.9` | MIT | `desktop/src-tauri/Cargo.lock` |
| `calamine` | `0.40.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `camino` | `1.2.6` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `cargo-platform` | `0.3.3` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `cargo_metadata` | `0.23.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `cargo_toml` | `1.0.1` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `cc` | `1.14.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cesu8` | `1.1.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `cfb` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `cfb` | `0.17.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cfg-expr` | `0.20.11` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `cfg-if` | `1.0.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cfg_aliases` | `0.2.2` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `chacha20` | `0.10.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `chacha20` | `0.9.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `chacha20poly1305` | `0.10.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `chrono` | `0.4.46` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cipher` | `0.4.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `codepage` | `0.1.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `combine` | `4.6.10` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `concurrent-queue` | `2.5.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `const-oid` | `0.10.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `constant_time_eq` | `0.6.2` | CC0-1.0 OR MIT-0 OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cookie` | `0.18.4` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `cookie-factory` | `0.3.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `core-foundation` | `0.10.1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `core-foundation-sys` | `0.8.7` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `core-graphics` | `0.25.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `core-graphics-types` | `0.2.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `core_detect` | `1.0.0` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cpufeatures` | `0.2.17` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cpufeatures` | `0.3.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `crc32fast` | `1.5.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `crossbeam-channel` | `0.5.17` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `crossbeam-utils` | `0.8.23` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `crypto-common` | `0.1.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `crypto-common` | `0.2.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `cssparser` | `0.38.0` | MPL-2.0 | `desktop/src-tauri/Cargo.lock` |
| `cssparser-macros` | `0.7.1` | MPL-2.0 | `desktop/src-tauri/Cargo.lock` |
| `csv` | `1.4.0` | Unlicense/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `csv-core` | `0.1.13` | Unlicense/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ctor` | `1.0.14` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `ctr` | `0.9.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `curve25519-dalek` | `4.1.3` | BSD-3-Clause | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `curve25519-dalek-derive` | `0.1.1` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `darling` | `0.24.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `darling_core` | `0.24.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `darling_macro` | `0.24.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `dashmap` | `5.5.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `dbus` | `0.9.12` | Apache-2.0/MIT | `desktop/src-tauri/Cargo.lock` |
| `debug_unsafe` | `0.1.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `deranged` | `0.5.9` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `derive_more` | `2.1.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `derive_more-impl` | `2.1.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `digest` | `0.10.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `digest` | `0.11.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `dirs` | `7.0.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `dirs-sys` | `0.5.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `dispatch2` | `0.3.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `displaydoc` | `0.2.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `dlopen2` | `0.8.2` | MIT | `desktop/src-tauri/Cargo.lock` |
| `dlopen2_derive` | `0.4.3` | MIT | `desktop/src-tauri/Cargo.lock` |
| `dom_query` | `0.30.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `dpi` | `0.1.2` | Apache-2.0 AND MIT | `desktop/src-tauri/Cargo.lock` |
| `dtoa` | `1.0.11` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `dtoa-short` | `0.3.5` | MPL-2.0 | `desktop/src-tauri/Cargo.lock` |
| `dunce` | `1.0.5` | CC0-1.0 OR MIT-0 OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `dyn-clone` | `1.0.20` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `either` | `1.19.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `embed-resource` | `3.0.12` | MIT | `desktop/src-tauri/Cargo.lock` |
| `embed_plist` | `1.2.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `encoding_rs` | `0.8.44` | (Apache-2.0 OR MIT) AND BSD-3-Clause | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `equivalent` | `1.0.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `erased-serde` | `0.4.11` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `errno` | `0.3.15` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `event-listener` | `5.4.2` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `event-listener-strategy` | `0.5.4` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `fallible-iterator` | `0.3.0` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fallible-streaming-iterator` | `0.1.9` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fast-float2` | `0.2.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fastrand` | `2.5.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fdeflate` | `0.3.7` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `fiat-crypto` | `0.2.9` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `field-offset` | `0.3.6` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `filetime` | `0.2.30` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `find-crate` | `0.6.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `find-msvc-tools` | `0.1.18` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `flate2` | `1.1.11` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fluent` | `0.16.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fluent-bundle` | `0.15.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fluent-langneg` | `0.13.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fluent-syntax` | `0.11.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `fnv` | `1.0.7` | Apache-2.0 / MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `foldhash` | `0.2.0` | Zlib | `desktop/src-tauri/Cargo.lock` |
| `foreign-types` | `0.5.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `foreign-types-macros` | `0.2.4` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `foreign-types-shared` | `0.3.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `form_urlencoded` | `1.2.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-channel` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-core` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-executor` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-io` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-macro` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-sink` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-task` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `futures-util` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `gdk` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdk-pixbuf` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdk-pixbuf-sys` | `0.22.9` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdk-sys` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdkwayland-sys` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdkx11` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gdkx11-sys` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `generic-array` | `0.14.7` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `getrandom` | `0.2.17` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `getrandom` | `0.3.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `getrandom` | `0.4.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ghash` | `0.5.1` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `gio` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gio-sys` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `glib` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `glib-macros` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `glib-sys` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `glob` | `0.3.4` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `gobject-sys` | `0.22.9` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gtk` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gtk-sys` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `gtk3-macros` | `0.19.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `h2` | `0.4.21` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hashbrown` | `0.12.3` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `hashbrown` | `0.14.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hashbrown` | `0.17.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hashlink` | `0.9.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `heck` | `0.5.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hex` | `0.4.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hkdf` | `0.12.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hmac` | `0.12.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `html5ever` | `0.40.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `http` | `1.6.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `http-body` | `1.1.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `http-body-util` | `0.1.5` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `http-range-header` | `0.4.2` | MIT | `desktop/src-tauri/Cargo.lock` |
| `httparse` | `1.10.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `httpdate` | `1.0.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `humantime` | `2.4.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hybrid-array` | `0.4.16` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hyper` | `1.13.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hyper-rustls` | `0.27.10` | Apache-2.0 OR ISC OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `hyper-util` | `0.1.22` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `i18n-config` | `0.4.8` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `i18n-embed` | `0.14.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `i18n-embed-fl` | `0.7.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `i18n-embed-impl` | `0.8.4` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `iana-time-zone` | `0.1.65` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `iana-time-zone-haiku` | `0.1.2` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ico` | `0.6.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `icu_collections` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_locale_core` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_normalizer` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_normalizer_data` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_properties` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_properties_data` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `icu_provider` | `2.4.0` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ident_case` | `1.0.1` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `idna` | `1.1.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `idna_adapter` | `1.2.2` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `indexmap` | `1.9.3` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `indexmap` | `2.15.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `infer` | `0.22.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `inout` | `0.1.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `intl-memoizer` | `0.5.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `intl_pluralrules` | `7.0.2` | Apache-2.0/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `io_tee` | `0.1.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ipnet` | `2.12.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `itertools` | `0.13.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `itoa` | `1.0.19` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `javascriptcore-rs` | `2.1.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `javascriptcore-rs-sys` | `2.1.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `jiff` | `0.2.46` | Unlicense OR MIT | `desktop/src-tauri/Cargo.lock` |
| `jiff` | `1.1.1` | Unlicense OR MIT | `desktop/src-tauri/Cargo.lock` |
| `jiff-core` | `0.1.8` | Unlicense OR MIT | `desktop/src-tauri/Cargo.lock` |
| `jiff-core` | `1.1.1` | Unlicense OR MIT | `desktop/src-tauri/Cargo.lock` |
| `jiff-static` | `0.2.46` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jiff-static` | `1.1.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jiff-tzdb` | `0.1.10` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jiff-tzdb` | `1.0.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jiff-tzdb-platform` | `0.1.3` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jiff-tzdb-platform` | `1.0.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jni` | `0.21.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jni-sys` | `0.3.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jni-sys` | `0.4.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `jni-sys-macros` | `0.4.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `js-sys` | `0.3.107` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `json-patch` | `5.0.0` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `jsonptr` | `0.8.2` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `keyboard-types` | `0.8.3` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `lazy_static` | `1.5.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `libappindicator` | `0.10.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `libappindicator-sys` | `0.10.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `libc` | `0.2.191` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `libdbus-sys` | `0.2.7` | Apache-2.0/MIT | `desktop/src-tauri/Cargo.lock` |
| `libloading` | `0.9.1` | ISC | `desktop/src-tauri/Cargo.lock` |
| `libredox` | `0.1.25` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `libsqlite3-sys` | `0.30.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `libssh2-sys` | `0.3.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `libz-sys` | `1.1.33` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `link-section` | `0.19.4` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `linux-raw-sys` | `0.12.1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `litemap` | `0.8.3` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `lock_api` | `0.4.14` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `log` | `0.4.35` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `lru-slab` | `0.1.3` | MIT OR Apache-2.0 OR Zlib | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `markup5ever` | `0.40.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `matchers` | `0.2.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `matchit` | `0.7.3` | MIT AND BSD-3-Clause | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `md-5` | `0.10.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `memchr` | `2.8.4` | Unlicense OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `memoffset` | `0.9.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `mime` | `0.3.18` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `mime_guess` | `2.0.5` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `minimal-lexical` | `0.2.1` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `miniz_oxide` | `0.8.9` | MIT OR Zlib OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `miniz_oxide` | `0.9.1` | MIT OR Zlib OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `mio` | `1.2.6` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `muda` | `0.22.2` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `multer` | `3.1.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `multiversion_no_op` | `1.0.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ndk` | `0.9.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `ndk-context` | `0.1.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `ndk-sys` | `0.6.0+11769913` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `new_debug_unreachable` | `1.0.6` | MIT | `desktop/src-tauri/Cargo.lock` |
| `nix` | `0.32.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `nom` | `7.1.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `nu-ansi-term` | `0.50.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `num-conv` | `0.2.2` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `num-traits` | `0.2.19` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `num_enum` | `0.7.6` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `num_enum_derive` | `0.7.6` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2` | `0.6.5` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-app-kit` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-cloud-kit` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-data` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-foundation` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-graphics` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-image` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-location` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-core-text` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-encode` | `4.1.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-exception-helper` | `0.1.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-foundation` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-io-surface` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-quartz-core` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-ui-kit` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-user-notifications` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `objc2-web-kit` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `object_store` | `0.11.2` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `once_cell` | `1.21.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `opaque-debug` | `0.3.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `openssl-probe` | `0.2.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `openssl-src` | `300.6.1+3.6.3` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `openssl-sys` | `0.9.118` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `option-ext` | `0.2.0` | MPL-2.0 | `desktop/src-tauri/Cargo.lock` |
| `pango` | `0.22.9` | MIT | `desktop/src-tauri/Cargo.lock` |
| `pango-sys` | `0.22.11` | MIT | `desktop/src-tauri/Cargo.lock` |
| `parking` | `2.2.1` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `parking_lot` | `0.12.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `parking_lot_core` | `0.9.12` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `password-hash` | `0.5.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `pbkdf2` | `0.12.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `percent-encoding` | `2.3.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `phf` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `phf_codegen` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `phf_generator` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `phf_macros` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `phf_shared` | `0.14.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `pin-project` | `1.2.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `pin-project-internal` | `1.2.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `pin-project-lite` | `0.2.19` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `pkg-config` | `0.3.34` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `plist` | `1.10.5` | MIT | `desktop/src-tauri/Cargo.lock` |
| `png` | `0.18.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `poly1305` | `0.8.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `polyval` | `0.6.2` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `portable-atomic` | `1.15.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `portable-atomic-util` | `0.2.8` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `potential_utf` | `0.1.6` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `powerfmt` | `0.2.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `ppv-lite86` | `0.2.21` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `precomputed-hash` | `0.1.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `proc-macro-crate` | `3.5.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `proc-macro-error` | `1.0.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `proc-macro-error-attr` | `1.0.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `proc-macro2` | `1.0.107` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quick-xml` | `0.37.5` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quick-xml` | `0.42.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quinn` | `0.11.12` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quinn-proto` | `0.11.19` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quinn-udp` | `0.5.16` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `quote` | `1.0.47` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `r-efi` | `5.3.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `r-efi` | `7.2.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand` | `0.10.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand` | `0.8.8` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand` | `0.9.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_chacha` | `0.3.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_chacha` | `0.9.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_core` | `0.10.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_core` | `0.6.4` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_core` | `0.9.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rand_pcg` | `0.10.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `raw-window-handle` | `0.6.2` | MIT OR Apache-2.0 OR Zlib | `desktop/src-tauri/Cargo.lock` |
| `redox_syscall` | `0.5.18` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `redox_users` | `0.5.3` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `ref-cast` | `1.0.27` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `ref-cast-impl` | `1.0.27` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `regex` | `1.13.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `regex-automata` | `0.4.19` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `regex-syntax` | `0.8.12` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `reqwest` | `0.12.28` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `reqwest` | `0.13.5` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `ring` | `0.17.14` | Apache-2.0 AND ISC | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rusqlite` | `0.32.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rust-embed` | `8.14.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rust-embed-impl` | `8.14.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rust-embed-utils` | `8.14.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rust_xlsxwriter` | `0.105.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustc-hash` | `1.1.0` | Apache-2.0/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustc-hash` | `2.1.4` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustc_version` | `0.4.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustix` | `1.1.6` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustls` | `0.23.49` | Apache-2.0 OR ISC OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustls-native-certs` | `0.8.5` | Apache-2.0 OR ISC OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustls-pki-types` | `1.16.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustls-webpki` | `0.103.17` | ISC | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `rustversion` | `1.0.23` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ryu` | `1.0.23` | Apache-2.0 OR BSL-1.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `salsa20` | `0.10.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `same-file` | `1.0.6` | Unlicense/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `schannel` | `0.1.31` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `schemars` | `0.8.22` | MIT | `desktop/src-tauri/Cargo.lock` |
| `schemars` | `0.9.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `schemars` | `1.2.3` | MIT | `desktop/src-tauri/Cargo.lock` |
| `schemars_derive` | `0.8.22` | MIT | `desktop/src-tauri/Cargo.lock` |
| `scopeguard` | `1.2.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `scrypt` | `0.11.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `secrecy` | `0.8.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `security-framework` | `3.7.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `security-framework-sys` | `2.17.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `selectors` | `0.41.0` | MPL-2.0 | `desktop/src-tauri/Cargo.lock` |
| `self_cell` | `0.10.3` | Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `self_cell` | `1.3.0` | Apache-2.0 OR GPL-2.0-only | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `semver` | `1.0.28` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde` | `1.0.230` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde-untagged` | `0.1.9` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serde_core` | `1.0.230` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde_derive` | `1.0.230` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde_derive_internals` | `0.29.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serde_json` | `1.0.157` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde_path_to_error` | `0.1.20` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde_repr` | `0.1.21` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serde_spanned` | `1.1.3` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serde_urlencoded` | `0.7.1` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `serde_with` | `3.25.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serde_with_macros` | `3.25.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serialize-to-javascript` | `0.1.2` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `serialize-to-javascript-impl` | `0.1.2` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `servo_arc` | `0.5.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `sha2` | `0.10.9` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `sha2` | `0.11.3` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `sharded-slab` | `0.1.7` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `shlex` | `2.0.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `signal-hook-registry` | `1.4.9` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `simd-adler32` | `0.3.10` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `simdutf8` | `0.1.5` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `siphasher` | `1.0.5` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `slab` | `0.4.12` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `smallvec` | `1.16.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `snafu` | `0.8.9` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `snafu-derive` | `0.8.9` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `socket2` | `0.6.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `softbuffer` | `0.4.8` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `soup3` | `0.9.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `soup3-sys` | `0.9.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `spin` | `0.9.9` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ssh2` | `0.9.7` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `stable_deref_trait` | `1.2.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `static_vcruntime` | `3.0.0` | MIT OR Apache-2.0 OR Zlib | `desktop/src-tauri/Cargo.lock` |
| `string_cache` | `0.11.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `string_cache_codegen` | `0.11.2` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `strsim` | `0.10.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `strsim` | `0.11.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `subtle` | `2.6.1` | BSD-3-Clause | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `swift-rs` | `1.0.9` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `syn` | `1.0.109` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `syn` | `2.0.119` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `syn` | `3.0.10` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `sync_wrapper` | `1.0.3` | Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `synstructure` | `0.14.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `system-deps` | `7.0.8` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `system-deps` | `9.0.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `tao` | `0.38.0` | Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `tao-macros` | `0.1.4` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `tar` | `0.4.46` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `target-lexicon` | `0.13.5` | Apache-2.0 WITH LLVM-exception | `desktop/src-tauri/Cargo.lock` |
| `tauri` | `2.13.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-build` | `2.8.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-codegen` | `2.8.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-macros` | `2.8.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-runtime` | `2.13.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-runtime-wry` | `2.13.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-utils` | `2.11.0` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `tauri-winres` | `0.3.7` | MIT | `desktop/src-tauri/Cargo.lock` |
| `tempfile` | `3.27.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tendril` | `0.5.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `thiserror` | `1.0.69` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `thiserror` | `2.0.21` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `thiserror-impl` | `1.0.69` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `thiserror-impl` | `2.0.21` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `thread_local` | `1.1.10` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `time` | `0.3.55` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `time-core` | `0.1.9` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `time-macros` | `0.2.32` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `tinystr` | `0.8.5` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tinyvec` | `1.13.3` | Zlib OR Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tokio` | `1.54.2` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tokio-macros` | `2.7.2` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tokio-rustls` | `0.26.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tokio-util` | `0.7.20` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `toml` | `0.5.11` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `toml` | `1.2.3+spec-1.1.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `toml_datetime` | `1.1.3+spec-1.1.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `toml_edit` | `0.25.21+spec-1.1.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `toml_parser` | `1.1.7+spec-1.1.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `toml_writer` | `1.2.0+spec-1.1.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `tower` | `0.5.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tower-http` | `0.6.11` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tower-layer` | `0.3.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tower-service` | `0.3.3` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tracing` | `0.1.44` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tracing-attributes` | `0.1.32` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tracing-core` | `0.1.37` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tracing-log` | `0.2.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tracing-subscriber` | `0.3.23` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `tray-icon` | `0.27.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `try-lock` | `0.2.5` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `type-map` | `0.5.1` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `typed-path` | `0.13.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `typeid` | `1.0.3` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `typenum` | `1.20.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ulid` | `1.2.1` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unic-langid` | `0.9.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unic-langid-impl` | `0.9.6` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unicase` | `2.10.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unicode-ident` | `1.0.27` | (MIT OR Apache-2.0) AND Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unicode-normalization` | `0.1.26` | (MIT OR Apache-2.0) AND Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `unicode-segmentation` | `1.14.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `universal-hash` | `0.5.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `untrusted` | `0.9.0` | ISC | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `ureq` | `2.12.1` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `url` | `2.5.9` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `urlpattern` | `0.6.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `utf8_iter` | `1.1.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `utf_types` | `1.0.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `uuid` | `1.29.3` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `valuable` | `0.1.1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `vcpkg` | `0.2.15` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `version-compare` | `0.2.1` | MIT | `desktop/src-tauri/Cargo.lock` |
| `version_check` | `0.9.5` | MIT/Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `vswhom` | `0.1.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `vswhom-sys` | `0.1.3` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `walkdir` | `2.5.1` | Unlicense/MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `want` | `0.3.2` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasi` | `0.11.1+wasi-snapshot-preview1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasip2` | `1.0.4+wasi-0.2.12` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-bindgen` | `0.2.130` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-bindgen-futures` | `0.4.80` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-bindgen-macro` | `0.2.130` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-bindgen-macro-support` | `0.2.130` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-bindgen-shared` | `0.2.130` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-streams` | `0.4.2` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wasm-streams` | `0.5.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `web-sys` | `0.3.107` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `web-time` | `1.1.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `web_atoms` | `0.3.0` | MIT OR Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `webkit2gtk` | `3.1.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `webkit2gtk-sys` | `3.1.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `webpki-roots` | `0.26.11` | CDLA-Permissive-2.0 | `desktop/src-tauri/Cargo.lock` |
| `webpki-roots` | `1.0.12` | CDLA-Permissive-2.0 | `desktop/src-tauri/Cargo.lock` |
| `webview2-com` | `0.39.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `webview2-com-macros` | `0.8.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `webview2-com-sys` | `0.39.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `winapi` | `0.3.9` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `winapi-i686-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `winapi-util` | `0.1.11` | Unlicense OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `winapi-x86_64-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | `desktop/src-tauri/Cargo.lock` |
| `window-vibrancy` | `0.8.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows` | `0.62.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-collections` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-core` | `0.62.2` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-future` | `0.3.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-implement` | `0.60.2` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-interface` | `0.59.3` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-link` | `0.101.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-link` | `0.2.1` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-numerics` | `0.3.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-result` | `0.4.1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-strings` | `0.5.1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-sys` | `0.101.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-sys` | `0.45.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-sys` | `0.52.0` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-sys` | `0.61.2` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-targets` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-targets` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows-threading` | `0.2.1` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows-version` | `0.1.7` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_aarch64_gnullvm` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_aarch64_gnullvm` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_aarch64_msvc` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_aarch64_msvc` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_i686_gnu` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_i686_gnu` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_i686_gnullvm` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_i686_msvc` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_i686_msvc` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_gnu` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_gnu` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_gnullvm` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_gnullvm` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_msvc` | `0.42.2` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `windows_x86_64_msvc` | `0.52.6` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `winnow` | `1.0.5` | MIT | `desktop/src-tauri/Cargo.lock` |
| `winreg` | `0.56.0` | UNKNOWN（本地无 license 元数据） | `desktop/src-tauri/Cargo.lock` |
| `wit-bindgen` | `0.57.1` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `writeable` | `0.6.4` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `wry` | `0.58.2` | Apache-2.0 OR MIT | `desktop/src-tauri/Cargo.lock` |
| `x11` | `2.21.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `x11-dl` | `2.21.0` | MIT | `desktop/src-tauri/Cargo.lock` |
| `x25519-dalek` | `2.0.1` | BSD-3-Clause | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `xattr` | `1.7.0` | MIT OR Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `yoke` | `0.8.4` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `yoke-derive` | `0.8.4` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerocopy` | `0.8.66` | BSD-2-Clause OR Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerocopy-derive` | `0.8.66` | UNKNOWN（本地无 license 元数据） | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerofrom` | `0.1.8` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerofrom-derive` | `0.1.8` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zeroize` | `1.9.2` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zeroize_derive` | `1.5.0` | Apache-2.0 OR MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerotrie` | `0.2.5` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerovec` | `0.11.9` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zerovec-derive` | `0.11.7` | Unicode-3.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zip` | `9.9.0` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zlib-rs` | `0.6.9` | Zlib | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zmij` | `1.0.23` | MIT | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |
| `zopfli` | `0.8.4` | Apache-2.0 | `Cargo.lock`, `desktop/src-tauri/Cargo.lock` |

## 3. npm packages（260 个）

| 包名 | 版本 | 许可证 |
|---|---|---|
| `@adobe/css-tools` | `4.5.0` | MIT |
| `@asamuzakjp/css-color` | `3.2.0` | MIT |
| `@babel/code-frame` | `7.29.17` | MIT |
| `@babel/compat-data` | `7.29.17` | MIT |
| `@babel/core` | `7.29.19` | MIT |
| `@babel/generator` | `7.29.19` | MIT |
| `@babel/helper-compilation-targets` | `7.29.17` | MIT |
| `@babel/helper-globals` | `7.29.17` | MIT |
| `@babel/helper-module-imports` | `7.29.17` | MIT |
| `@babel/helper-module-transforms` | `7.29.17` | MIT |
| `@babel/helper-plugin-utils` | `7.29.17` | MIT |
| `@babel/helper-string-parser` | `7.29.17` | MIT |
| `@babel/helper-validator-identifier` | `7.29.17` | MIT |
| `@babel/helper-validator-option` | `7.29.17` | MIT |
| `@babel/helpers` | `7.29.19` | MIT |
| `@babel/parser` | `7.29.19` | MIT |
| `@babel/plugin-transform-react-jsx-self` | `7.29.7` | MIT |
| `@babel/plugin-transform-react-jsx-source` | `7.29.7` | MIT |
| `@babel/runtime` | `7.29.19` | MIT |
| `@babel/template` | `7.29.17` | MIT |
| `@babel/traverse` | `7.29.18` | MIT |
| `@babel/types` | `7.29.18` | MIT |
| `@csstools/color-helpers` | `5.1.0` | MIT-0 |
| `@csstools/css-calc` | `2.1.4` | MIT |
| `@csstools/css-color-parser` | `3.1.0` | MIT |
| `@csstools/css-parser-algorithms` | `3.0.5` | MIT |
| `@csstools/css-tokenizer` | `3.0.4` | MIT |
| `@esbuild/aix-ppc64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/aix-ppc64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-arm` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-arm` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-arm64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/android-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/darwin-arm64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/darwin-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/darwin-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/darwin-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/freebsd-arm64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/freebsd-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/freebsd-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/freebsd-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-arm` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-arm` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-arm64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-ia32` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-ia32` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-loong64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-loong64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-mips64el` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-mips64el` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-ppc64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-ppc64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-riscv64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-riscv64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-s390x` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-s390x` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/linux-x64` | `0.21.5` | MIT |
| `@esbuild/linux-x64` | `0.24.2` | MIT |
| `@esbuild/netbsd-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/netbsd-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/netbsd-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/openbsd-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/openbsd-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/openbsd-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/sunos-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/sunos-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-arm64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-arm64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-ia32` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-ia32` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-x64` | `0.21.5` | UNKNOWN（本地无 license 元数据） |
| `@esbuild/win32-x64` | `0.24.2` | UNKNOWN（本地无 license 元数据） |
| `@jridgewell/gen-mapping` | `0.3.13` | MIT |
| `@jridgewell/remapping` | `2.3.5` | MIT |
| `@jridgewell/resolve-uri` | `3.1.3` | MIT |
| `@jridgewell/sourcemap-codec` | `1.6.0` | MIT |
| `@jridgewell/trace-mapping` | `0.3.31` | MIT |
| `@rollup/rollup-android-arm-eabi` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-android-arm64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-android-x64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-darwin-arm64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-darwin-x64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-freebsd-arm64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-freebsd-x64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-arm-gnueabihf` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-arm-musleabihf` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-arm64-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-arm64-musl` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-loong64-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-loong64-musl` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-ppc64-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-ppc64-musl` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-riscv64-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-riscv64-musl` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-s390x-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-linux-x64-gnu` | `4.70.2` | MIT |
| `@rollup/rollup-linux-x64-musl` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-openbsd-x64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-openharmony-arm64` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-win32-arm64-msvc` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-win32-ia32-msvc` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-win32-x64-gnu` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@rollup/rollup-win32-x64-msvc` | `4.70.2` | UNKNOWN（本地无 license 元数据） |
| `@testing-library/dom` | `10.4.2` | MIT |
| `@testing-library/jest-dom` | `6.6.3` | MIT |
| `@testing-library/react` | `16.1.0` | MIT |
| `@types/aria-query` | `5.0.4` | MIT |
| `@types/babel__core` | `7.20.5` | MIT |
| `@types/babel__generator` | `7.27.1` | MIT |
| `@types/babel__template` | `7.4.4` | MIT |
| `@types/babel__traverse` | `7.28.0` | MIT |
| `@types/estree` | `1.0.11` | MIT |
| `@types/node` | `22.10.2` | MIT |
| `@types/prop-types` | `15.7.15` | MIT |
| `@types/react` | `18.3.12` | MIT |
| `@types/react-dom` | `18.3.1` | MIT |
| `@vitejs/plugin-react` | `4.3.4` | MIT |
| `@vitest/expect` | `2.1.8` | MIT |
| `@vitest/mocker` | `2.1.8` | MIT |
| `@vitest/pretty-format` | `2.1.8` | MIT |
| `@vitest/pretty-format` | `2.1.9` | MIT |
| `@vitest/runner` | `2.1.8` | MIT |
| `@vitest/snapshot` | `2.1.8` | MIT |
| `@vitest/spy` | `2.1.8` | MIT |
| `@vitest/utils` | `2.1.8` | MIT |
| `agent-base` | `7.1.4` | MIT |
| `ansi-regex` | `5.0.1` | MIT |
| `ansi-styles` | `4.3.0` | MIT |
| `ansi-styles` | `5.2.0` | MIT |
| `aria-query` | `5.3.0` | Apache-2.0 |
| `aria-query` | `5.3.2` | Apache-2.0 |
| `assertion-error` | `2.0.1` | MIT |
| `asynckit` | `0.4.0` | MIT |
| `baseline-browser-mapping` | `2.11.44` | Apache-2.0 |
| `browserslist` | `4.29.6` | MIT |
| `cac` | `6.7.14` | MIT |
| `call-bind-apply-helpers` | `1.0.2` | MIT |
| `caniuse-lite` | `1.0.30001833` | CC-BY-4.0 |
| `chai` | `5.3.3` | MIT |
| `chalk` | `3.0.0` | MIT |
| `check-error` | `2.1.3` | MIT |
| `color-convert` | `2.0.1` | MIT |
| `color-name` | `1.1.4` | MIT |
| `combined-stream` | `1.0.8` | MIT |
| `convert-source-map` | `2.0.0` | MIT |
| `css.escape` | `1.5.1` | MIT |
| `cssstyle` | `4.6.0` | MIT |
| `csstype` | `3.2.4` | MIT |
| `data-urls` | `5.0.0` | MIT |
| `debug` | `4.4.3` | MIT |
| `decimal.js` | `10.6.0` | MIT |
| `deep-eql` | `5.0.2` | MIT |
| `delayed-stream` | `1.0.0` | MIT |
| `dequal` | `2.0.3` | MIT |
| `dom-accessibility-api` | `0.5.16` | MIT |
| `dom-accessibility-api` | `0.6.3` | MIT |
| `dunder-proto` | `1.0.1` | MIT |
| `electron-to-chromium` | `1.5.506` | ISC |
| `entities` | `6.0.1` | BSD-2-Clause |
| `es-define-property` | `1.0.1` | MIT |
| `es-errors` | `1.3.0` | MIT |
| `es-module-lexer` | `1.7.0` | MIT |
| `es-object-atoms` | `1.1.2` | MIT |
| `es-set-tostringtag` | `2.1.0` | MIT |
| `esbuild` | `0.21.5` | MIT |
| `esbuild` | `0.24.2` | MIT |
| `escalade` | `3.2.0` | MIT |
| `estree-walker` | `3.0.3` | MIT |
| `expect-type` | `1.4.0` | Apache-2.0 |
| `form-data` | `4.0.7` | MIT |
| `fsevents` | `2.3.3` | UNKNOWN（本地无 license 元数据） |
| `function-bind` | `1.1.2` | MIT |
| `gensync` | `1.0.0-beta.2` | MIT |
| `get-intrinsic` | `1.3.0` | MIT |
| `get-proto` | `1.0.1` | MIT |
| `gopd` | `1.2.0` | MIT |
| `has-flag` | `4.0.0` | MIT |
| `has-symbols` | `1.1.0` | MIT |
| `has-tostringtag` | `1.0.2` | MIT |
| `hasown` | `2.0.4` | MIT |
| `html-encoding-sniffer` | `4.0.0` | MIT |
| `http-proxy-agent` | `7.0.2` | MIT |
| `https-proxy-agent` | `7.0.6` | MIT |
| `iconv-lite` | `0.6.3` | MIT |
| `indent-string` | `4.0.0` | MIT |
| `is-potential-custom-element-name` | `1.0.1` | MIT |
| `js-tokens` | `4.0.0` | MIT |
| `jsdom` | `25.0.1` | MIT |
| `jsesc` | `3.1.0` | MIT |
| `json5` | `2.2.3` | MIT |
| `lodash` | `4.18.1` | MIT |
| `loose-envify` | `1.4.0` | MIT |
| `loupe` | `3.2.1` | MIT |
| `lru-cache` | `10.4.3` | ISC |
| `lru-cache` | `5.1.1` | ISC |
| `lz-string` | `1.5.0` | MIT |
| `magic-string` | `0.30.21` | MIT |
| `math-intrinsics` | `1.1.0` | MIT |
| `mime-db` | `1.52.0` | MIT |
| `mime-types` | `2.1.35` | MIT |
| `min-indent` | `1.0.1` | MIT |
| `ms` | `2.1.3` | MIT |
| `nanoid` | `3.3.20` | MIT |
| `node-releases` | `2.0.69` | MIT |
| `nwsapi` | `2.2.28` | MIT |
| `parse5` | `7.3.0` | MIT |
| `pathe` | `1.1.2` | MIT |
| `pathval` | `2.0.1` | MIT |
| `picocolors` | `1.1.1` | ISC |
| `postcss` | `8.5.35` | MIT |
| `pretty-format` | `27.5.1` | MIT |
| `punycode` | `2.3.1` | MIT |
| `react` | `18.3.1` | MIT |
| `react-dom` | `18.3.1` | MIT |
| `react-is` | `17.0.2` | MIT |
| `react-refresh` | `0.14.2` | MIT |
| `redent` | `3.0.0` | MIT |
| `rollup` | `4.70.2` | MIT |
| `rrweb-cssom` | `0.7.1` | MIT |
| `rrweb-cssom` | `0.8.0` | MIT |
| `safer-buffer` | `2.1.2` | MIT |
| `saxes` | `6.0.0` | ISC |
| `scheduler` | `0.23.2` | MIT |
| `semver` | `6.3.2` | ISC |
| `siginfo` | `2.0.0` | ISC |
| `source-map-js` | `1.3.0` | BSD-3-Clause |
| `stackback` | `0.0.2` | MIT |
| `std-env` | `3.10.0` | MIT |
| `strip-indent` | `3.0.0` | MIT |
| `supports-color` | `7.2.0` | MIT |
| `symbol-tree` | `3.2.4` | MIT |
| `tinybench` | `2.9.0` | MIT |
| `tinyexec` | `0.3.2` | MIT |
| `tinypool` | `1.1.1` | MIT |
| `tinyrainbow` | `1.2.0` | MIT |
| `tinyspy` | `3.0.2` | MIT |
| `tldts` | `6.1.86` | MIT |
| `tldts-core` | `6.1.86` | MIT |
| `tough-cookie` | `5.1.2` | BSD-3-Clause |
| `tr46` | `5.1.1` | MIT |
| `typescript` | `5.7.2` | Apache-2.0 |
| `undici-types` | `6.20.0` | MIT |
| `update-browserslist-db` | `1.4.0` | MIT |
| `vite` | `5.4.21` | MIT |
| `vite` | `6.0.7` | MIT |
| `vite-node` | `2.1.8` | MIT |
| `vitest` | `2.1.8` | MIT |
| `w3c-xmlserializer` | `5.0.0` | MIT |
| `webidl-conversions` | `7.0.0` | BSD-2-Clause |
| `whatwg-encoding` | `3.1.1` | MIT |
| `whatwg-mimetype` | `4.0.0` | MIT |
| `whatwg-url` | `14.2.0` | MIT |
| `why-is-node-running` | `2.3.0` | MIT |
| `ws` | `8.23.2` | MIT |
| `xml-name-validator` | `5.0.0` | Apache-2.0 |
| `xmlchars` | `2.2.0` | MIT |
| `yallist` | `3.1.1` | ISC |
