<div align="center">

<img src="frontend/static/logo.svg" alt="财序 · Finora 标志" width="88" height="88" />

# 财序 · Finora

**本地优先、默认加密的个人财务桌面与移动应用（macOS / Windows / Android / iOS）**

[![Release](https://img.shields.io/badge/release-v0.3.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/finora/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/finora/releases)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20Tauri%202-2563eb?style=flat-square&logo=windows)](https://github.com/bozelf200/finora/releases)
[![Android](https://img.shields.io/badge/Android-Offline%20%7C%20Tauri%202-0f766e?style=flat-square&logo=android)](https://github.com/bozelf200/finora/releases)
[![iOS](https://img.shields.io/badge/iOS-Offline%20%7C%20Tauri%202-334155?style=flat-square&logo=apple)](docs/ios-install.md)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLCipher-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-SQLCipher%20AES--256%20%C2%B7%20X25519-0f766e?style=flat-square)](#安全架构)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#本地-mcp-服务)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

[English](README.md) · **简体中文** · [Nederlands](README.nl.md)

</div>

---

**财序 · Finora** 是一款本地优先、注重隐私的个人财务工作台，后端由 **Rust（`axum` + `tokio` + `rusqlite`）** 驱动，前端采用零依赖的 **Cobalt Studio** 设计系统。你的所有账本与密钥都加密保存在自己的设备上——无云端账号、无遥测上报、无写死规则。

## 核心功能

- **收支、预算与图表分析**：自定义每月账期起始日（1–28）、月份步进器与弹层选择器、自定义日期区间、分类 CRUD（删除时支持选择迁移目标分类或未分类）、按百分比容差识别固定周期支出、原子拆分交易与借出款/应收账款（不计入净资产与支出）、通用**自动转账规则**与余额守恒镜像、**旅行/活动隔离与 PDF 报告**、**小金库（储蓄目标）**，以及交互式 SVG 图表（收支对比与净现金流走势、支持弹窗下钻与多月趋势的分类环形图、Top 商家、每日支出节奏）。
- **投资、资产与 FIFO 税务基础**：独立一级 **「投资」** Tab，纯本地每日持仓快照（`堆叠 / 叠加 / 收益率 %`）、**按持仓 | 按账户 | 按类别** 切换与多账户筛选条（含外部导入的投资持仓）；多资产 **资产** 趋势图（**负债绘制在 €0 以下**）、现金快照按 `account_id` 去重、目标配置与再平衡偏离、欧央行（ECB）每日汇率同步，以及基于 `investment_events` 的 FIFO 已实现盈亏、股息与预扣税汇总。
- **直连同步（保存前实时校验凭证）**：
  - **Enable Banking** — **3 步引导式银行连接向导**（31 个 EU/EEA 国家 → 实时搜索银行 → 参数细节）、**应用内原生授权窗口**自动捕获回调并在弹窗内展示成功/失败状态、RS256 OAuth、单账户**暂停/恢复同步**、0 账户提示，已配置连接源自动置灰。
  - **eToro** — 只读持仓同步（USD→EUR 折算），保存前实时校验。
  - **Trading 212** — 只读持仓同步，支持 Invest 与 Stocks ISA 账户。
  - **OKX** — 只读同步交易、资金与赚币账户余额，适用于欧洲账户。
  - **Bitvavo** — 只读同步余额，按欧元估值。
  - **DEGIRO 与 BUX** — 通过导出的 CSV 导入持仓（两家都没有官方接口）。
  - **幂等 CSV 导入** — 内置格式说明与示例 CSV 下载、预览与 SHA-256 去重。
- **本地 MCP 服务（按需开启）：** 默认关闭，仅监听 `127.0.0.1:17422/mcp`，支持**单工具独立开关**（开启时 9 个核心只读工具常开，8 个可选读写/外部资产工具独立切换）。
- **macOS 原生桌面体验**：内置 Rust 后端（`127.0.0.1:17420`）、沉浸式标题栏、快捷键（`⌘1–⌘5`、`⌘N`、`⌘R`、`⌘L`）、浅色/深色主题、全局**隐藏金额**隐私开关、服务端强制闲置自动锁屏，以及 **原生 Touch ID + Keychain 解锁**。
- **Android 离线优先客户端**：基于精简 `finora-core` SQLite 引擎（手机端不含 MCP、HTTP 服务与银行密钥），支持局域网 push/pull 同步、TLS 指纹校验、冲突解决弹窗，并按 **Apple HIG** 重构全部移动端页面（毛玻璃 5-Tab 底部导航、分组卡片、抓手 Bottom Sheet、浅色/深色模式）。
- **三语界面**：支持 **English / 简体中文 / Nederlands** 即时切换（非中文界面品牌仅显示 `Finora`）。

## 安全架构

| 层级 | 实现方式 |
| --- | --- |
| 凭证落盘加密 | `AES-256-GCM` + AAD 绑定（`table:column:row_id`）+ `Zeroizing` 内存清零 |
| 密钥管理 | `FINANCE_MASTER_KEY`、`FINANCE_PASSPHRASE`（Argon2id）或自动生成的 `0600` `.master.key` |
| 加密备份（`.fosbak`） | **v2** X25519 临时 ECDH + HKDF-SHA256 + AES-256-GCM（私钥永不存储在服务端）；兼容 **v1** Argon2id 密码备份 |
| 登录与 MFA | Argon2id 密码哈希、SHA-256 会话令牌、RFC 6238 TOTP（离线 SVG 二维码）、8 个一次性恢复码、防爆破锁定 |
| 锁屏与指纹 | 服务端强制 `is_locked`、闲置自动锁屏、macOS 原生 `LocalAuthentication` + Keychain（数据库仅保存 SHA-256 哈希） |
| 独立 SQLCipher 加密账本 | 每用户独立 **SQLCipher AES-256** 整库加密 SQLite 账本（`0600`），内置编译 OpenSSL、无损迁移（`POST /api/vault/encrypt-db`）、防静默接管保护（`409 Conflict`），支持 `password`（Argon2id + **离线 256-bit Recovery Key** 忘记密码重置/轮换/校验）与 `managed`（Touch ID）模式——**已移除 BYOK** |
| 网络隔离 | 桌面端始终仅绑定 `127.0.0.1:17420`。可选局域网同步（`0.0.0.0:17421`，**默认关闭**）默认启用自签名 ECDSA P-256 **TLS 1.2/1.3**（`HSTS` + `; Secure` Cookie），无账号拒绝开启，局域网端禁止修改网络与 MCP 设置（`403 Forbidden`），mDNS 与二维码附带 SHA-256 `cert_fp` |
| 安全加固 | 严格 CSP（`script-src 'self'`）、`nosniff`、`DENY`、`no-referrer`、`no-store`，无通配符 CORS 凭证 |

## 本地 MCP 服务

在 **设置 → MCP** 按需开启仅限本机回环的 **Model Context Protocol（JSON-RPC 2.0）** 接口（`http://127.0.0.1:17422/mcp`），供 Claude Desktop、Cursor 及自定义 AI 工作流调用：

- **默认关闭**：开启前 `17422` 端口完全不监听。
- **Bearer Token 鉴权**：`mcp.json`（`0600`）仅保存 SHA-256 哈希，明文仅在开启或轮换时显示一次。
- **17 个工具（单工具独立开关）**：
  - *核心汇总与指引（9 个，开启 MCP 即常开）：* `get_usage_guide`、`get_financial_summary`、`get_budget_status`、`get_savings_goals`、`get_wealth_overview`、`get_monthly_trends`、`list_categories`、`list_accounts`、`list_external_assets`
  - *交易明细（2 个独立开关，默认关）：* `list_transactions`、`list_uncategorized_transactions`
  - *归类与标记（4 个独立开关，默认关）：* `categorize_transaction`、`categorize_transactions_batch`、`create_category_rule`、`update_transaction_flags`（支持 `is_recurring`、`is_transfer`、`category_id`、`note`）
  - *外部资产（2 个独立开关，默认关）：* `import_external_assets`、`clear_external_assets` — 独立 `external_assets` 表按账户归组（显式 `kind`：`position` | `cash` | `liability`，固定标记 `source = 'external'`），支持 `dry_run` 预览与按账户/一键清空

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
   - **Allowed redirect URLs：** `https://bozelf200.github.io/finora/callback.html`
   - **Email for data protection matters：** 填写你自己的邮箱
   - **Privacy URL：** `https://bozelf200.github.io/finora/privacy.html`
   - **Terms URL：** `https://bozelf200.github.io/finora/terms.html`
5. 点击 **Register**，妥善保存下载的 `<UUID>.pem` 私钥（仅显示一次），把 **Application ID（UUID）** 填入 **Finora → 设置 → 连接 → Enable Banking**，并在 Enable Banking 后台点击 **Activate by linking accounts** 激活你的银行账户。
6. 若浏览器未自动跳回桌面端，点击 **Paste code** 粘贴授权码或完整回调 URL 即可完成绑定。

## 下载与快速开始

- **macOS 安装包（推荐）：** 前往 [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0) 下载 `Finora_0.3.0_aarch64.dmg`，拖入「应用程序」即可使用。
  > **提示：** 未公证的本地构建首次打开时，请右键 **Finora.app → 打开**，或执行 `xattr -cr /Applications/Finora.app`。
- **Windows 安装包：** 下载 `Finora_0.3.0_x64-setup.exe` 或 `Finora_0.3.0_x64_en-US.msi`。
- **Android 安装包：** 下载 `Finora_0.3.0_aarch64.apk` 或运行 `make android-apk` 本地构建。
- **iOS（数据线直装 / SideStore / AltStore）：** 完整人类与 AI 安装指引见 **[docs/ios-install.md](docs/ios-install.md)**（`make ios-setup` → `APPLE_DEVELOPMENT_TEAM=<TEAM_ID> ./scripts/build-ios-ipa.sh --signed`，或 `make ios-ipa` 生成未签名 IPA）。
- **源码运行与测试（Rust）：**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 31 个测试（27 个 backend-rust + 4 个 finora-core）
  ```
- **构建 macOS / Windows / Android / iOS（Tauri 2）：**
  ```bash
  make mac-app
  make win-app
  make android-apk
  make ios-ipa    # 未签名 IPA；真机签名安装详见 docs/ios-install.md
  ```
- **Docker（7×24 服务端模式）：**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## 路线图与手机端待办（TODO）

- **券商年度税务对账单导入器：** 支持 eToro XLSX/CSV、Interactive Brokers（IBKR）Flex Query、DEGIRO / Trade Republic CSV 导入至 `investment_events`。
- **按商家分组审阅队列**、**按月历史预算**、**后端交易分页**、**ECB 历史汇率回溯**（90 天 / 全量）。
- **手机端待对齐项：**
  - Android 原生 Socket 层 TLS 证书固定（目前通过 `/api/health` SHA-256 `cert_fp` 校验）
  - Android 原生相机扫码弹层（iOS 原生 `AVFoundation` 已完成）
  - 移动端文件导出验证与 Linux 桌面端构建工作流
  - *v0.3.0 已完成：* Android 与 iOS 离线优先独立客户端（`finora-core` + 局域网双向同步 + 冲突解决 Sheet）、图表优先移动端 v3 界面、拆分账单与借出款、原生生物识别应用锁（Android `BiometricPrompt` + iOS `Face ID` / `Touch ID`）、iOS 原生扫码与可复现签名安装文档（[docs/ios-install.md](docs/ios-install.md)）。

## 目录结构

```text
backend-rust/     Rust API、SQLCipher 加密账本、AEAD 加密、MCP 服务、投资与税务引擎
finora-core/      移动端精简离线 SQLite、同步与冲突引擎（不含 MCP/银行密钥）
frontend/static/  Cobalt Studio 桌面/网页前端 + Apple HIG 移动独立界面（EN / 中文 / NL）
tauri-app/        macOS 桌面端（Touch ID、内置 Rust）与 Android 离线优先客户端
pages/            GitHub Pages 纯静态页（Enable Banking 回调、隐私、条款、引导图）
docs/             本地 MCP 服务指南与提示词模板
```

## 参与贡献

欢迎提交 Pull Request！请先阅读 **[CONTRIBUTING.md](CONTRIBUTING.md)**（含「改什么去哪个文件」速查表、PR 合并规则、核心约束与本地测试命令），AI 编程助手可参考 **[AGENTS.md](AGENTS.md)**。

## 许可证

基于 [MIT License](LICENSE) 开源。
