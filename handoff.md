## 2026-12-29
在项目根目录安装 Finora.app 0.3.0 arm64，保留原始 DMG。SHA-256 与 GitHub 发布记录一致，镜像校验通过，应用版本已核对。仅有临时签名，codesign 和 spctl 检查失败。未启动，未修改系统保护。无 Git 仓库或提交。FIN-001 待用户决定是否信任，再验证首次启动。

用户确认信任后正常打开，未修改系统保护。FIN-001 已完成。原包首页 404，使用启动Finora.command 设置 FINANCE_FRONTEND_DIST，指向 upstream 中发布说明指定的 3e165b4（标签为 d65ed87）。verify-finora.sh 从 404 转为通过，全部前端 JS 语法检查通过，首页及 app.js 与源码一致。已看到中文创建账本页，未创建账户。下次仍用该脚本启动。无待办或新提交。

## 2026-12-30
upstream 的 remote 改为 bozelf200/finora，补全历史，从 3e165b4 切到 main（3abb69e，含 Revolut 弹窗修复 a1d276b）。无本地提交，未推送。用 rustup 安装 Rust 1.101.0（最小组件，未改 shell 配置；编译前需 `export PATH="$HOME/.cargo/bin:$PATH"`）。make test 27 项通过，make mac-app 成功，产物在 upstream/tauri-app/src-tauri/target/release/bundle/macos/Finora.app。临时数据库启动正常，首页和 app.js 与源码一致。仍为临时签名，版本号仍是 0.3.0。根目录 Finora.app 已替换为新版并启动，verify-finora.sh 通过，旧版移至废纸篓。待办 FIN-002：实测 Revolut 授权。

分支 feature/finora-ux-batch1（本地，未推送），每项功能一个 commit：3607a90 MCP 权限先暂存再保存；201c2ae 语言切换；93aa658 银行入口；be2579b eToro 验证后自动导入持仓；411ebe5 密钥页面直达与二维码；7572fb8 工资分配与紧急备用金。FIN-003 至 FIN-008 均先红后绿，make test 通过（前端 32 项、Rust 32 项，基线为 Rust 27 项），并在临时数据库的浏览器界面中检查。未用真实 eToro 或银行账户测试。
注意：加密账本只在创建时建表，旧账本不会自动补新表；salary_plan 表改为首次使用时创建，以后新增表也要这样处理。
用户同意后已部署：upstream 切到 feature/finora-ux-batch1（7572fb8），make test 与 make mac-app 通过，根目录 Finora.app 已替换并启动，verify-finora.sh 通过，旧版在废纸篓。登录后的页面尚未在真实账本中查看。下一步：用户登录后查看工资分配页，再实测 Revolut 授权。
用户已确认语言切换、MCP 权限和连接银行可用。eToro 手机 App 没有密钥设置，e280390 去掉其二维码，改为网页版说明和链接（前端测试 33 项通过，只改前端，重启应用即生效）。已向用户提出现金收支与现金预算方案，待确认。
新登记 FIN-013 统计表、FIN-014 旅游识别、FIN-015 年目标与预测、FIN-016 比例建议，只登记未开发。
应用户要求，待办、未完成事项和本文件移入 upstream 仓库，根目录保留链接。仓库是公开的，不要在这些文件里写账号、金额或密钥。
用户最终决定现金和工资一起算（取代先前“分开按各自比例”的说法），并加“我有现金收入”开关，默认关闭，关闭时不显示任何现金内容。
分支 feature/finora-cash-fixed（基于 e504f74，本地，未推送）：304c64d FIN-017 现金页与合并分配；24c7de0 FIN-018 固定款项清单。规则：现金先抵想要的，再抵必要开支，储蓄只从银行转；取现和存入是转账，不算收支；固定款项由账单识别后须用户确认才计入。均先红后绿，前端 41 项、Rust 36 项通过（基线 33 与 32），并在临时数据库的界面中检查三种语言和手机宽度。用户同意后已部署：快进合入 feature/finora-ux-batch1（8072851），测试与 make mac-app 通过，Finora.app 已替换并启动，verify-finora.sh 通过，旧版在废纸篓。未用真实账本测试。
下一步：用户登录后查看工资分配、现金页和固定款项。
FIN-019 连接 Trading 212（分支 feature/finora-trading212，本地，未推送）：与 eToro 共用连接、保存、每日更新和手动同步代码。成本与现值直接用接口的账户货币金额，股票代码由 ticker 缩短；ETF 类型来自 metadata，读不到时保留原分类。不含账户现金，只支持 Invest 和 Stocks ISA（官方限制）。先红后绿，前端 43 项、Rust 38 项通过（基线 41 与 36），并用假接口在界面中检查连接、错误密钥、导入和同步。未用真实密钥测试。用户同意后已部署（04e6cbf）：Finora.app 已替换并启动，verify-finora.sh 通过，旧版在废纸篓。启动时曾因系统弹窗短暂无响应，随后恢复。
开放项：FIN-002，FIN-009 至 FIN-016。

## 2026-12-31
分支 feature/finora-brokers（基于 6e385f7，本地，未推送，未部署）。6a35a92 FIN-020 OKX（欧洲站，合计交易、资金和赚币账户，Passphrase 存入已有的加密列 private_key_pem）；3b5e27a FIN-021 Bitvavo；fe6503a FIN-022 DEGIRO 与 BUX 文件导入（先预览，重复导入为替换，不确定就拒绝）；另有一个提交修正未知成本的显示和表格列距。
规则：avg_cost 为 0 表示买入价未知，盈亏显示为“–”，合计按不赚不亏计算；首次同步交易所时自动建“Crypto”类别，用户删除后不再重建；交易所里的法币现金不导入。
验证：均先红后绿，前端 49 项、Rust 41 项通过（基线 43 与 38），桌面壳 cargo check 通过；用本机假接口和自编 CSV 在浏览器走通连接、报错、导入。未用真实密钥或真实导出文件测试。
新登记 FIN-023 Interactive Brokers、FIN-024 Trade Republic，格式未核实，未开发。
开放项：FIN-002，FIN-009 至 FIN-016，FIN-023，FIN-024。下一步：用户同意后合并、打包并替换。
用户同意后已替换：快进合入 feature/finora-ux-batch1（7be1f16），make test（前端 49、Rust 41）与 make mac-app 通过，Finora.app 已换成新版并启动，旧版在废纸篓。启动验证未通过：打开 upstream/frontend/static 里的文件时卡住（serve_static 停在 open），首页超时；当时有一个系统弹窗未处理，推测是文件夹访问授权。下一步：用户在电脑上处理弹窗后，重跑 verify-finora.sh。

弹窗造成的无响应已自行恢复，verify-finora.sh 重跑通过。

FIN-025 自动导入券商现金（分支 feature/finora-broker-cash，基于 f6343b8，本地，未推送，未部署）。
规则：每家券商每个币种一个账户，account_type 为 broker_cash，与持仓同一事务更新；未改表结构，加密账本可用。净资产包含券商现金，另有 broker_cash_total。/api/accounts、银行关联和手机同步的默认账户都不含券商现金，所以不会用于记账、转账或紧急备用金。余额读不到时保留上次现金并提示，币种消失记 0。
来源：eToro 为 credit 加 mirrors 的 availableAmount（只看到官方指南的搜索摘要，原页面拒绝自动读取）；Trading 212 为 account/summary，需要 Account data 权限；OKX 与 Bitvavo 为余额里的法币，稳定币仍算持仓；DEGIRO 为文件里的现金行；BUX 为最后一笔有余额的交易（已用公开样例逐行核对，余额是交易后的结余）。
验证：先红后绿，前端 53 项、Rust 41 项通过（基线 49 与 41，Rust 为扩充已有测试），桌面壳 cargo check 通过；在加密的临时账本里用本机假接口走通连接、文件导入、现金读取失败，并看了中文、荷兰语和窄屏。未用真实密钥或真实导出文件测试，手机 App 未实机检查。
注意：以前手动添加过券商现金的，自动导入后会重复计算，需要把手动那条改为 0。
开放项：FIN-002，FIN-009 至 FIN-016，FIN-023，FIN-024。下一步：用户同意后合并、打包并替换。
用户同意后已替换券商现金版：快进合入 feature/finora-ux-batch1（7078ed3），make test（前端 53、Rust 41）与 make mac-app 通过，Finora.app 已换成新版并启动，verify-finora.sh 通过，旧版在废纸篓。未用真实券商账户测试。
用户要求推送并建立 PR（先审阅再合并），尚未推送：当前 GitHub 账号对 bozelf200/finora 只有读取权限，等用户决定用 fork 还是申请写入权限。origin/main 已新增 16 个提交（至 6eb3df4），与本地有 5 个文件冲突：integrations.rs、routes.rs、app.js、index.html、mobile.js；对方也改了 eToro 自动同步和 MCP 权限。提 PR 前须在单独分支合并并重跑测试，提交邮箱改用 GitHub 匿名邮箱，界面改动须附截图（见 origin/main 的 CONTRIBUTING.md）。
