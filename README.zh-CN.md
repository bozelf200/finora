<div align="center">

<img src="frontend/static/logo.svg" alt="财序 · Finora 标志" width="88" height="88" />

# 财序 · Finora

**本地优先、默认加密的个人财务桌面应用（macOS & Android）**

[![Release](https://img.shields.io/badge/release-v0.2.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/personal-finance-os/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/personal-finance-os/releases)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLite-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-AES--256--GCM%20%C2%B7%20X25519-0f766e?style=flat-square)](#安全架构)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#本地-mcp-服务)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

[English](README.md) · **简体中文** · [Nederlands](README.nl.md)

</div>

---

**财序 · Finora** 是一款本地优先、注重隐私的个人财务工作台，后端由 **Rust（`axum` + `tokio` + `rusqlite`）** 驱动，前端采用零依赖的 **Cobalt Studio** 设计系统。你的所有账本与密钥都加密保存在自己的设备上——无云端账号、无遥测上报、无写死规则。

## 核心功能

- **收支、预算与图表分析**：自定义每月账期起始日（1–28）、自定义日期区间、分类 CRUD 与预算上限、按百分比容差识别固定周期支出、原子拆分交易、通用转账与退款配对、**旅行/活动隔离与 PDF 报告**、**小金库（储蓄目标）**，以及 5 张交互式 SVG 图表（收支对比与净现金流走势、支持点击下钻筛选交易的分类环形图、Top 商家、每日与星期消费节奏）。
- **资产与 FIFO 税务基础**：多资产叠加趋势图（**负债绘制在 €0 以下**）、持仓 CRUD（ETF / 股票 / 加密 / 其他）、目标配置与再平衡偏离、现金快照、欧央行（ECB）每日汇率同步，以及基于 `investment_events` 的 FIFO 已实现盈亏、股息与预扣税汇总。
- **直连同步（保存前实时校验凭证）**：
  - **Enable Banking** — RS256 OAuth、保存前实时校验、自定义 HTTPS 回调地址、粘贴 `code` / URL 绑定、账户映射确认、90 天同步与自定义回溯。
  - **eToro** — 只读持仓同步，保存前实时校验。
  - **幂等 CSV 导入** — 预览 + SHA-256 去重。
- **本地 MCP 服务（按需开启）：** 默认关闭，仅监听 `127.0.0.1:17422/mcp`，可安全接入 Claude Desktop、Cursor 等外部 AI 工具。
- **macOS 原生桌面体验**：内置 Rust 后端（`127.0.0.1:17420`）、沉浸式标题栏、快捷键（`⌘1–⌘5`、`⌘N`、`⌘R`、`⌘L`）、服务端强制闲置自动锁屏，以及 **原生 Touch ID + Keychain 解锁**（默认指纹解锁，可切换密码）。
- **三语界面**：支持 **English / 简体中文 / Nederlands** 即时切换（非中文界面品牌仅显示 `Finora`）。

## 安全架构

| 层级 | 实现方式 |
| --- | --- |
| 凭证落盘加密 | `AES-256-GCM` + AAD 绑定（`table:column:row_id`）+ `Zeroizing` 内存清零 |
| 密钥管理 | `FINANCE_MASTER_KEY`、`FINANCE_PASSPHRASE`（Argon2id）或自动生成的 `0600` `.master.key` |
| 加密备份（`.fosbak`） | **v2** X25519 临时 ECDH + HKDF-SHA256 + AES-256-GCM（私钥永不存储在服务端）；兼容 **v1** Argon2id 密码备份 |
| 登录与 MFA | Argon2id 密码哈希、SHA-256 会话令牌、RFC 6238 TOTP（离线 SVG 二维码）、8 个一次性恢复码、防爆破锁定 |
| 锁屏与指纹 | 服务端强制 `is_locked`、闲置自动锁屏、macOS 原生 `LocalAuthentication` + Keychain（数据库仅保存 SHA-256 哈希） |
| 独立 SQLCipher 加密账本 | 每用户独立 SQLCipher AES-256 整库加密 SQLite 账本（`0600`），支持 `password`（Argon2id + 离线恢复密钥）与 `managed` 模式及零重写 `rotate-kek` |
| 网络隔离 | 桌面端始终仅绑定 `127.0.0.1:17420`。可选局域网同步（`0.0.0.0:17421`，**默认关闭**）默认启用自签名 ECDSA P-256 **TLS 1.2/1.3**（`HSTS` + `; Secure` Cookie），无账号拒绝开启，局域网端禁止修改网络与 MCP 设置（`403 Forbidden`），mDNS 与二维码附带 SHA-256 `cert_fp` |
| 安全加固 | 严格 CSP（`script-src 'self'`）、`nosniff`、`DENY`、`no-referrer`、`no-store`，无通配符 CORS 凭证 |

## 本地 MCP 服务

在 **设置 → MCP** 按需开启仅限本机回环的 **Model Context Protocol（JSON-RPC 2.0）** 接口（`http://127.0.0.1:17422/mcp`），供 Claude Desktop、Cursor 及自定义 AI 工作流调用：

- **默认关闭**：开启前 `17422` 端口完全不监听。
- **Bearer Token 鉴权**：`mcp.json`（`0600`）仅保存 SHA-256 哈希，明文仅在开启或轮换时显示一次。
- **17 个工具（4 级权限开关）**：
  - *只读汇总与使用指引（开启即用）：* `get_usage_guide`、`get_financial_summary`、`get_budget_status`、`get_savings_goals`、`get_wealth_overview`、`get_monthly_trends`、`list_categories`、`list_accounts`、`list_external_assets`
  - *交易明细（需开启「允许读取单条交易明细」，默认关）：* `list_transactions`、`list_uncategorized_transactions`
  - *归类与标记（需开启「允许归类交易与创建规则」，默认关）：* `categorize_transaction`、`categorize_transactions_batch`、`create_category_rule`、`update_transaction_flags`（支持 `is_recurring`、`is_transfer`、`category_id`、`note`）
  - *外部资产（需开启「允许导入外部资产」，默认关）：* `import_external_assets`、`clear_external_assets` — 独立 `external_assets` 表（固定标记 `source = 'external'`），支持 `dry_run` 预览与一键清空

任何 MCP 工具都不会暴露银行凭证、密码、备份私钥或 IBAN。接入 JSON、推荐调用流程与提示词模板见 [docs/mcp.md](docs/mcp.md)。

## Enable Banking 配置

无需 Cloudflare 账号、自有域名或内网穿透。仓库内置了开源纯静态 GitHub Pages 地址（`pages/`）：

<p align="center">
  <a href="pages/enable-banking-guide.png">
    <img src="pages/enable-banking-guide.png" alt="Enable Banking 配置步骤标注图" width="100%" />
  </a>
</p>

1. 打开 Enable Banking Control Panel → **API Applications** → **Add a new application**。
2. 选择 **Production**（连接真实银行的免费个人 Restricted Mode）。
3. 保持选中 **Generate in the browser (using SubtleCrypto) and export private key**。
4. 按图填写：
   - **Allowed redirect URLs：** `https://bozelf200.github.io/personal-finance-os/callback.html`
   - **Email for data protection matters：** 填写你自己的邮箱
   - **Privacy URL：** `https://bozelf200.github.io/personal-finance-os/privacy.html`
   - **Terms URL：** `https://bozelf200.github.io/personal-finance-os/terms.html`
5. 点击 **Register**，妥善保存下载的 `<UUID>.pem` 私钥（仅显示一次），把 **Application ID（UUID）** 填入 **Finora → 设置 → 连接 → Enable Banking**，并在 Enable Banking 后台点击 **Activate by linking accounts** 激活你的银行账户。
6. 若浏览器未自动跳回桌面端，点击 **Paste code** 粘贴授权码或完整回调 URL 即可完成绑定。

## 下载与快速开始

- **macOS 安装包（推荐）：** 前往 [GitHub Releases](https://github.com/bozelf200/personal-finance-os/releases/tag/v0.2.0) 下载 `Finora_0.2.0_aarch64.dmg`，拖入「应用程序」即可使用。
  > **提示：** 未公证的本地构建首次打开时，请右键 **Finora.app → 打开**，或执行 `xattr -cr /Applications/Finora.app`。
- **源码运行与测试（Rust）：**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 21 个单元与集成测试
  ```
- **构建 macOS / Android（Tauri 2）：**
  ```bash
  make mac-app
  make android-apk
  ```
- **Docker（7×24 服务端模式）：**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## 路线图与手机端待办（TODO）

- **券商年度税务对账单导入器：** 支持 eToro XLSX/CSV、Interactive Brokers（IBKR）Flex Query、DEGIRO / Trade Republic CSV 导入至 `investment_events`。
- **按商家分组审阅队列**、**按月历史预算**、**后端交易分页**、**ECB 历史汇率回溯**（90 天 / 全量）。
- **手机端待对齐项（macOS 桌面端已实现）：**
  - 原生生物识别解锁：Android（`BiometricPrompt` + Keystore）与 iOS（`Face ID` / `Touch ID` + Keychain）
  - Android WebView TLS 证书指纹固定（`cert_fp`）
  - 原生相机扫码配对
  - 同步最新前端与 ACL 重新构建并校验 Android APK（`discover_lan_servers`）
  - 验证 Android WebView 内文件导出/下载（2FA 恢复码 `.txt`、`.fosbak` 备份、行程 PDF）
  - 可选手机端离线独立模式 & iOS 构建/签名流程
  - 与桌面端快捷键（`⌘L`、`⌘R`）等价的一键快捷操作

## 目录结构

```text
backend-rust/     Rust API、AEAD 加密、MCP 服务、SQLite 结构、资产与税务引擎
frontend/static/  Cobalt Studio 前端（EN / 中文 / NL，零依赖）
tauri-app/        macOS 桌面端（Touch ID、内置 Rust）与 Android 轻量客户端
pages/            GitHub Pages 纯静态页（Enable Banking 回调、隐私、条款、引导图）
docs/             本地 MCP 服务指南与提示词模板
```

## 许可证

基于 [MIT License](LICENSE) 开源。
