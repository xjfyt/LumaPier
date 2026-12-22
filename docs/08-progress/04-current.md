# LumaPier 客户端本轮变更与回归范围

> **状态** — CURRENT · 新版原生客户端回归范围与历次构建证据<br>
> **对应代码** — [被控端权限](../../src/server/managed_permissions.rs)、[连接入口](../../flutter/lib/desktop/pages/connection_page.dart)、[Windows 启动器](../../tools/lumapier-windows/Window.xaml)、[制品验收](../../.github/scripts/verify_source.py)、[发布检查](../../tools/github-release.py)<br>
> **维护提示** — 源码构建结束、独立验收完成或发布候选版本变化时，按提交和运行编号补记证据与未覆盖项。<br>
> **最后验证** — 2026-12-22（v0.1.2 发行附件、v0.1.3 首轮源码与本地改动核对，历史验收按原日期）

Windows 安装、设备首页与登录改动见第九节。第十节保留桌面工程的历史检查，第 7 项列出 v0.1.3 首轮源码的回归范围，第 8 项记录本地直连与单矩形更新验证，第 9 项补充多区域编码、带宽与新版控制中心。

## 一、早期回归范围

以 `38db58196` 为起点，[截至 670aadf44 的差异](https://github.com/xjfyt/LumaPier/compare/38db58196a58b55a8001c40af205cf73a669088a...670aadf4441c2d8e35d042d98145941b33328e55)包括被控端权限、原生连接入口和多平台工作流。后续的 Windows 启动器和品牌调整对应 `c2951fcfd`，发布检查对应 `6b07feb0f`。二者分别验证，不计入先前的源码构建结果。

- 使用已发布的 [v0.1.0-beta.9](03-beta9.md) 时，请看该版说明和[原验收范围](02-regression.md)。本页不会改变历史附件、摘要和验证结果。
- 带启动器的 Windows 便携包仍配套官方 RustDesk 1.5.5。下文的 Rust 和 Flutter 改动只进入从本仓重新编译的原生客户端。更新启动器不会改变官方原版的权限行为。

## 二、被控端权限与连接入口

### 1、明确拒绝的权限

[权限改动](https://github.com/xjfyt/LumaPier/commit/da6afdc73331504c0625fae0cccebf46814b29e4)针对单次连接。管理规则不代替被控端确认。没有收到受限项目时沿用既有开关逻辑。

| 文件 | 行为变化与原因 |
|---|---|
| `src/server.rs` | 挂接权限处理模块，使被控端会话复用同一套拒绝项判断。 |
| `src/server/managed_permissions.rs` | 新增拒绝项筛选和开关映射。区分明确拒绝、允许和未指定，避免原先忽略该字段的 Android 端受策略影响而打开本地能力。 |
| `src/server/connection.rs` | Android 仅接收明确拒绝项。会话向连接管理器传递受限开关，并拒绝重新开启这些开关的请求，使实际行为与界面一致。 |
| `src/ipc.rs` | 登录消息增加可选的 `locked_permissions`。缺失时按空列表读取，空列表不写出，保留原消息兼容性。 |
| `src/ui_cm_interface.rs` | 将每个连接的受限开关从登录消息传给连接管理器，避免一个连接的限制影响其他连接。 |
| `flutter/lib/models/server_model.dart` | 读取和回写该列表，旧数据缺少字段时保持空列表，刷新界面时保留已有的限制。 |
| `flutter/lib/desktop/pages/server_page.dart` | 同意窗口在原有修改条件上逐项核对键鼠、剪贴板、文件复制粘贴、音频、重启、录制、屏蔽输入和隐私模式，避免显示可用但实际被拒绝的开关。各平台只显示原本支持的项目。 |
| `flutter/test/managed_permissions_test.dart` | 新增模型往返测试，覆盖旧数据和指定开关列表，防止刷新时丢失或扩大限制。 |

### 2、桌面和移动端发起连接

[连接入口改动](https://github.com/xjfyt/LumaPier/commit/36b387bb81f4b1d1f57a5b04dc49ae067df0c6f2)保留原有连接回调和确认流程。

| 文件 | 行为变化与原因 |
|---|---|
| `flutter/lib/common/widgets/connection_page_title.dart` | 按主题调整图标和强调色，标题可占两行，保留帮助提示和标题语义，减少较长译文挤占操作区的问题。 |
| `flutter/lib/desktop/pages/connection_page.dart` | 输入区可用宽度达到 500 个逻辑像素时横排，较窄时将操作区移到下方。候选框随输入框宽度变化，聚焦时突出显示边框。 |
| `flutter/lib/mobile/pages/connection_page.dart` | 使用同一套主题反馈，调整候选框宽度，增加清除和连接提示，连接按钮提供 48 × 48 的触控区域，减少误触。 |
| `flutter/test/remote_id_autocomplete_test.dart` | 用长译文、深色主题和 360 × 640 窄窗覆盖布局切换，检查近期设备刷新和窗口缩放后光标位置不变。 |

## 三、Windows 启动器与品牌

| 文件 | 行为变化与原因 |
|---|---|
| `tools/lumapier-windows/Window.xaml` | 标题和页眉只显示 LumaPier。分栏放置配置与启动操作，运行状态和诊断入口独立显示，小窗口可滚动到最后一个输入框。 |
| `tools/lumapier-windows/Window.cs` | 统一程序属性和帮助窗口中的产品名，便于在系统文件信息与应用内核对。配置加载、显式注册和启动路径不变。 |
| `tools/lumapier-windows/ApiHealth.cs` | 健康提示与诊断版本行统一显示 LumaPier，保留中文建议和脱敏范围，不增加请求。 |
| `tools/lumapier-windows/Client.cs` | 普通用户运行提示改用同一名称，保留原运行权限检查。 |
| `tools/lumapier-windows/Tests.cs` | 增加控件布局、键盘焦点、紧凑窗口滚动和只读诊断检查，避免缩放后部分操作不可达。 |
| `tools/lumapier-windows/README.md` | 随包中文说明与窗口使用相同的产品名，区分发行标签、启动器版本和官方原版版本。 |

继续从 `profiles/local.json` 读取本机配置。默认只打开主控窗口，注册本机仍需用户勾选，编辑配置会重置该选择。既有配置无需迁移。

## 四、构建、独立验收与发布

### 1、平台和制品

| 文件 | 行为变化与原因 |
|---|---|
| `.github/lumapier-targets.txt` | 选择 `all`，在同一提交中生成 11 个目标的制品，便于按一个运行编号复核。 |
| `.github/workflows/lumapier-source.yml` | 手动构建默认包含未签名 iOS。Linux x64 在原构建环境中先核对两项 Rust 用例再运行模块测试和 Flutter 测试，减少重复准备工具链。 |
| `.github/scripts/lumapier_source.py` | 接受 `ios`、`ios-arm64`、`ios-arm64-unsigned`，使构建和验收能使用一致的目标名。 |
| `.github/workflows/lumapier-verify.yml` | 独立验收默认选 `full`，按平台传递扩展检查选项，保留 `all` 常规检查及单项复验。 |
| `.github/scripts/verify_source.py` | 完整验收要求主分支构建成功并核对同一轮 15 份归档的来源、完整性和有效期，拒绝缺失、重复或过期制品。 |
| `.github/scripts/test_verify_source.py` | 新增计划测试，检查 11 个目标、单项选择及异常来源，防止把未完成的构建算作完整验收。 |
| `.github/scripts/verify_windows.ps1` | 对本次隔离启动的窗口检查最小化、恢复和响应，确认进程归属，避免操作其他窗口。 |
| `.github/scripts/verify_linux.sh` | 完整验收对每个架构的 DEB、RPM、SUSE RPM 和 AppImage 分别解包，以独立用户目录、网络空间与虚拟显示器检查版本和窗口，覆盖打包差异。 |
| `.github/scripts/verify_android_avd.sh` | x64 和通用 APK 分别在离线模拟器中检查安装、前台、返回桌面后恢复、冷启动和卸载，检查被控服务未启动。 |

### 2、候选版本的发布检查

| 文件 | 行为变化与原因 |
|---|---|
| `.github/workflows/lumapier-release.yml` | 单改发布工具时先做离线回归，避免反复下载历史制品。清单或版本说明变更、主分支手动预检和对应标签作业仍执行严格检查。 |
| `tools/github-release.py` | 仅 beta.9 接受历史三轮验收。后续 beta 要求推送触发的 `full`、同一构建编号下的 11 个目标与 `plan` 全部成功，检查原生和启动器来源、验收代码、制品生成时间、摘要与版本说明，防止复用不相符的验收结果。 |
| `tools/test_github_release.py` | 新增离线用例，检查缺少或重复版本说明、来源不一致、历史格式混用和作业缺项等情况。 |

构建完成后需另行启动验收。仅手动试跑 `full` 可供排查，发布证据使用推送到主分支的验收清单。完整步骤见[构建和发布手册](../06-build/02-source.md)。

## 五、中文入口与资料

| 文件 | 行为变化与原因 |
|---|---|
| `README.md`、`docs/README-ZH.md` | 首页和中文使用指南统一显示 LumaPier，便于按下载页和程序名称选包。 |
| `docs/README.md`、`docs/00-doc-rules.md` | 文档索引与维护规则采用同一名称，新增本页入口，区分待验证的当前代码与已发行版本。 |
| `docs/02-getting-started/01-download.md`、`docs/11-hosts/01-windows/01-overview.md` | 下载和 Windows 运行说明对齐启动器名称，避免混淆两种 Windows 包。 |
| `docs/06-build/01-windows.md`、`docs/06-build/02-source.md` | 分别说明启动器打包范围和原生客户端的构建、完整验收与发布检查，避免将脚本回归误作候选版本预检。 |
| `docs/07-inspired/projects/crossdesk.md`、`docs/07-inspired/projects/rustdesk.md` | 更新项目名称，保留功能借鉴、原版来源和签名范围。 |
| `docs/assets/README.md` | 标明示例图由编译版窗口离屏渲染，区分内存合成的诊断样例与真实服务响应。 |
| `docs/assets/windows-launcher.png`、`docs/assets/windows-diagnostics.png` | 使用新窗口和合成数据更新主界面与诊断示例，便于读者对应按钮和脱敏字段。 |
| `docs/CODE_OF_CONDUCT-ZH.md`、`docs/CONTRIBUTING-ZH.md`、`docs/SECURITY.md` | 区分 LumaPier 与上游的贡献、安全报告和行为准则入口。 |
| `.github/ISSUE_TEMPLATE/bug_report.yaml`、`.github/ISSUE_TEMPLATE/config.yml` | 按当前名称提示填写版本，并引导管理台问题到服务端仓库。 |

## 六、证据和未覆盖项

| 检查 | 本轮证据 | 边界 |
|---|---|---|
| 被控端权限 | Windows 上用 `rustc --edition=2021 --test` 单独编译权限模块，两项测试通过 | 仅验证拒绝项筛选和开关映射，不代表真实会话、移动设备或整个 Rust 工作区通过 |
| 连接入口 | `36b387bb8` 的提交记录列出 13 组布局宽度、构建补丁位置和原回调检查 | 这些检查未覆盖移动真机触控，Flutter 组件测试以源码构建日志为准 |
| Windows 启动器 | 隔离副本运行 `build.ps1 -Test`，51 项通过。使用编译后的窗口资源、合成配置和模拟的 HTTP 503，在 100%、125%、150%、200% 下分别检查 824 × 568 与 700 × 350 的主界面和诊断页，共 16 个离屏场景 | 未使用真实配置、未建立远程会话，也未重新签名或发布安装包 |
| 构建与发布规则 | 三项验收计划测试、五项发布规则测试及三个工作流的 actionlint 检查通过 | 发布规则区分两份问题模板和实际原生构建输入 |
| 原生平台 | 对应 `670aadf44` 的[源码构建](https://github.com/xjfyt/LumaPier/actions/runs/49029060401)共通过 18 个作业，15 份最终制品已上传 | [完整制品验收](https://github.com/xjfyt/LumaPier/actions/runs/50004387330)覆盖 11 个目标。iOS 为未签名 IPA，真机安装需另行验证 |

## 七、2026-12-19 会话质量

| 文件 | 变更原因与复核范围 |
|---|---|
| `src/hbbs_http/sync.rs`、`src/server/connection.rs` | [协商空闲上限和连接实例](../10-developer-api/01-client.md)，防止长间隔误离线、同号重连混写。检查最后连接结束、切换站点、失败重试与旧端缺省行为 |
| `src/server/video_service.rs` | 在视频专用线程直接等待帧通知，移除逐次创建异步运行时。保留每次等待窗口和通知去重，尚需两位观看者与真实桌面回归 |
| `src/client.rs` | 原生日志 `connection sample` 按进程限频 5 秒，记录选项、最终传输和建立连接耗时。选项不等于实际尝试，非直连 WebRTC 可能是未知路径，建立耗时不含登录和首帧 |
| `tools/lumapier-windows/` | 启动器将完整文件复检移出界面线程，关闭时取消，防止重复启动。打包时附加[分项体积统计](../06-build/01-windows.md)，不改变安装内容 |

本次 Windows 启动器 `-Test` 通过 53 项，另用合成 ZIP 核对分项加总。心跳调度、视频等待和连接分类分别在隔离环境验证局部逻辑。原生库测试在拉取 wezterm 的 `portable-pty` 依赖时停止，离线复查缺少锁定版本，本机也未配置 vcpkg 和 Flutter。没有在用户设备启动真实远控或执行签名与发布，完整原生端和多平台会话尚待验证。

## 八、2026-12-20 多端回归和发行核对

[原生构建](https://github.com/xjfyt/LumaPier/actions/runs/50506705898) 的提交为 `30cd5e2edb5726c119c20fbdc804a4830739c06d`，[独立验收](https://github.com/xjfyt/LumaPier/actions/runs/50514154908)覆盖 11 个目标。[Windows 启动器](https://github.com/xjfyt/LumaPier/actions/runs/50510111179)对应 `4a24106a469814be09f201b1a00abb2fb94bc3eb`。

| 改动范围 | 回归重点与验证 |
|---|---|
| [播放器](../../src/client/video_playback.rs) 与 [接收循环](../../src/client/io_loop.rs) | 关键帧、差分帧共用有界队列。刷新时隔离旧通知，解码器重建后重新采样。模拟过载、刷新与 10 万次双线程切换，没有把队列测试折算为实际帧率 |
| [画面回执](../../src/server/video_service/frame_receipts.rs) 与 [静止画面](../../src/server/video_service/static_refresh.rs) | 屏幕和相机分别等待当前帧，保留静止画面补送。隔离检查 4 万次并发回执。旧网页回执未携带帧号，仍无法精确识别迟到的同连接回执 |
| [设备心跳](../../src/hbbs_http/sync/heartbeat.rs) 与 [系统信息](../../src/common.rs) | 20 轮空闲检查无需重复采集完整硬件信息，切换用户后重新采集 |
| [桌面标签](../../flutter/lib/desktop/widgets/tabbar_widget.dart) 与远程页 | 关闭后台标签保留当前页，快速选择时只处理最后一次有效切换。独立检查 11,440 种标签组合，双窗口均模拟连续切换 |
| [移动键盘](../../flutter/lib/mobile/remote_keyboard_utils.dart) 与 [移动页面](../../flutter/lib/mobile/pages/remote_page.dart) | 处理中文候选、组合字符、失焦和旋屏。两个字符库版本各复放 20,412 组编辑，另查窄屏工具栏 |
| [默认显示名](../../flutter/lib/common/app_identity.dart) 与各平台资源 | 保留自定义品牌、安装兼容与原版签名运行时。默认 Flutter 界面显示 LumaPier，Android 与 iOS 显示名同步变更，原版可执行文件、协议和系统标识保持兼容 |
| [启动器检测](../../tools/lumapier-windows/ApiHealth.cs) | 新版优先获取精简健康状态。仅 HTTP 404 时同源回退。60 项本地检查与 10 组回环模拟通过 |
| [原生构建](../../.github/workflows/lumapier-source.yml) 与[制品验收](../../.github/workflows/lumapier-verify.yml) | 主分支原生输入变更触发多平台构建。平台、安装方式、签名和回退条件见[发行说明](05-beta10.md) |

本轮 Windows 启动器 ZIP 下载 36,059,845 字节，展开 84,043,407 字节。启动器压缩占 44,186 字节，运行库占 20,441,676 字节，Flutter 引擎占 7,935,937 字节。统计对象含原版主控、被控、图形界面和依赖。仅需发起网页连接时可直接使用站点的 `/webclient/`，详见[与 TailRemote 的分项对照](https://github.com/xjfyt/LumaPierServer/blob/main/docs/07-inspired/projects/tailremote.md)。

[Linux x64 的 Flutter 测试](https://github.com/xjfyt/LumaPier/actions/runs/50506705898/job/155843932673)通过 215 项，另有 2 项平台相关测试跳过。新增移动输入、标签、默认名称和托管权限用例均已执行。上述本机隔离验证只覆盖对应逻辑。独立验收中，Android 的 x64 与通用 APK 均在仅回环联网的模拟器内完成安装、前台显示、后台恢复与卸载。四个 APK 的名称、签名、版本和标识均已核对。iOS 的检查限于应用清单、结构和设备架构。桌面检查覆盖离线窗口。未测量实际广域网双机延迟、移动真机持续会话、商店签名或全部硬件编码器。

## 九、2026-12-21 Windows 安装、设备首页与登录

本节记录源码行为和回归计划。旧版 beta.10 的验证记录仅适用于原来那批制品。独立启动器继续使用官方原版，以下原生界面改动均需选择带提交号的新版客户端。

| 改动 | 复核要点 |
|---|---|
| [安装 EXE](../../res/setup/setup.cpp)、[中文 MSI](../../res/msi/Package/Language/Package.zh-cn.wxl) 和 [Windows 验收](../../.github/scripts/verify_windows.ps1) | x64 和 ARM64 分别核对中文向导、默认目录、开始菜单、服务及唯一的卸载项。便携 ZIP 和安装版的主程序应一致。保留并核对已有 RustDesk 数据和服务 |
| [主窗口](../../flutter/lib/desktop/widgets/main_window.dart)、[设备首页](../../flutter/lib/desktop/widgets/lumapier_device_workspace.dart) 和[设置](../../flutter/lib/desktop/widgets/settings_surface.dart) | 复核无设备时能直接开始协助，已有设备时按权限展示最近、收藏、分组与地址簿中的设备。切换设置后返回，确认编辑内容、键盘焦点和选中项。覆盖窄窗、深色和减少动画设置 |
| [设备详情](../../flutter/lib/desktop/widgets/lumapier_device_detail.dart) 与[快速启动](../../flutter/lib/desktop/widgets/quick_start_panel.dart) | 核对在线状态、复制 ID、进入桌面、文件传输、观看、终端和端口映射。按设备增删快捷操作后重启，核对保存结果。设备不支持或管理员禁用的功能应遵守原有约束 |
| [观看模式](../../flutter/lib/desktop/widgets/viewer_surface.dart) | 本次连接只观看。测试拖拽平移、滚轮缩放、适应窗口、全屏和断开，复核重连、切屏后仍不能发送控制输入。切换模式前先断开同设备的当前桌面连接。后续普通连接应保留原来的偏好 |
| [会话质量](../../flutter/lib/desktop/widgets/session_quality_strip.dart) | 打开质量监测后，时长从首次收到速率样本开始计算。核对当前传输方式、延迟和各屏幕的帧率。缺少样本的指标不应显示虚构的零值 |
| [登录选项](../../flutter/lib/models/user_model.dart) 和[授权对话框](../../flutter/lib/common/widgets/login.dart) | 从 `/api/login-options` 读取 `common-oidc/` 与旧版 `oidc/`。核对单点登录、浏览器授权、手动复制链接、取消后更换身份源、拒绝和超时后重试。另查旧服务返回空管理员标志和错误码时的提示 |
| [固定密码](../../flutter/lib/common/permanent_password.dart) | 核对去掉首尾空白后 6 个字符拒绝，7 个字符允许，不要求包含大写字母。覆盖中文与补充平面字符。账户密码、一次性密码和已有连接密码不随之重设 |
| [接入配置](../10-developer-api/01-client.md) | 分别检查带预设的全新目录、已有配置、无预设构建以及手动更换站点后的再次启动。公用构建仅允许公开的站点参数 |

### 1、桌面工作区

- 进入[全部设备或收藏](../../flutter/lib/desktop/widgets/lumapier_directory.dart)，搜索设备并切换分组。从最近连接中添加收藏，核对重名设备仍按 ID 区分。移除本地记录前要确认，服务端保留设备。
- 在[远程协助](../../flutter/lib/desktop/pages/connection_page.dart)中选择最近连接，检查伙伴 ID 是否正确填入。本设备卡按权限展示连接信息，复制 ID 不应附带验证码。
- 在[更多工具](../../flutter/lib/desktop/widgets/device_tools.dart)中调整顺序并保存，核对横幅下方的前四项。取消调整时保留旧顺序。快速启动保存本机常用连接操作，不读取对方的应用列表。
- 进入设置后左侧设备栏应保持可见。切换[键盘](../../flutter/lib/desktop/widgets/keyboard_settings.dart)页签，验证快捷键录制、冲突提示和恢复默认。仅在有活动会话时显示窗口切换入口。
- 绑定身份后发起单点登录，分别核对动态验证码、邮箱验证码和取消操作。完成二次验证后才应进入已登录状态。

网页远控由 [LumaPierServer](https://github.com/xjfyt/LumaPierServer) 提供。Windows 浏览器连接另一台 Windows 设备时，单独测试本机输入法选词、取消输入、快捷键与恢复透传。不要把远端输入法变化当成本地组字成功。

新安装器的静默安装检查只覆盖指定运行器和构建。中文向导逐页交互、旧版共存或迁移、真实账号单点登录及跨设备会话均需单独记录。不要在公开日志、工单或截图中保留授权链接、设备 ID、口令和站点配置。

### 2、显示器断开与恢复

Windows 被控端在桌面会话中遇到显示器断开时，暂停已失效的采集器，保留会话。还有可用屏幕时优先使用当前选屏或可用主屏。重新出现有效显示器后，重新创建采集器并同步显示信息。显示器重新枚举时可能短暂保留最后一帧。

被控端「设置 → 安全 → 断屏后恢复显示」默认关闭。若已安装并启用受支持的虚拟显示驱动，开启后可在全部屏幕断开时尝试补位。仅在授权桌面会话中尝试，不在热拔插时安装驱动或更改分辨率。随包驱动仅核对了 Windows x64 的适用性。驱动不可用时需等待物理显示器恢复。电脑睡眠、断电、网络断开和系统未上报的黑屏需另外排查。

实机验收应分别测试单屏关闭电源、拔线、同分辨率重插、双屏切换主屏、断开副屏和最后一个查看端退出。先关闭补位，再在具备驱动的测试机上启用补位。记录是否无需重新登录、恢复首帧耗时、已选屏幕和输入坐标是否正确。另查手动暂停、隐私模式、用户主动断开仍按原意生效。

### 3、低带宽与静态画面

在[自适应码率](../../src/server/video_qos.rs)下，持续增加的排队延迟可以触发更快降档。保留单次抖动保护、冷却间隔和用户帧率上限。硬件编码器拒绝目标码率时，不将该值当作已生效的速率。

低码率下对[静止画面](../../src/server/video_service/static_refresh/cadence.rs)的前六次补帧保留原节奏，后续按成功输出次数逐渐放慢，单次最多补 50 帧且不超过原编码器预算。新画面重置该计数。慢链路可能需要更久才能细化静止文字，应同时观察清晰度和延迟。

验证分两步。先运行 [QoS 模拟](../../src/server/video_qos/tests/low_bandwidth.rs)，再在相同分辨率、编码器和网络条件下对比打字、滚动、播放视频、停止操作后的实际流量与画面延迟。模拟中的排队时长、计划补帧次数均不能换算成真实网速或 RDP 性能结论。

### 4、beta.11 验收来源

[原生构建](https://github.com/xjfyt/LumaPier/actions/runs/50715994806)和[启动器构建](https://github.com/xjfyt/LumaPier/actions/runs/50715994881)均基于 `39539b3d63182a446cc353edc10331352b20cdc1`，两项构建均已完成。[独立验收](https://github.com/xjfyt/LumaPier/actions/runs/50722517196)使用 `89875bd3e599dc2c5d1bad078b613f1672aea1e5`，覆盖 11 个目标，结果以各作业记录为准。Windows 验收分别核对便携账户和安装版服务使用的站点配置。便携版曾经自选站点时，请按[下载指南](../02-getting-started/01-download.md)先导出，安装后再导入。

## 十、LumaPier 桌面客户端和账号设备

### 1、桌面入口

[新桌面](../../desktop-gpui/Cargo.toml)使用独立工具链和锁文件。在该目录用 `cargo test --locked` 复验，用 `cargo run --locked` 启动。构建时可以通过 `LUMAPIER_PUBLIC_PROFILE` 提供含 `api` 的公开配置，未预设时到「设置 → 网络」填写 HTTPS 站点。只使用独立测试账号。退出或更换站点后检查上一账号的设备、收藏和登录信息均已消失。

v0.1.2 在密码、二步验证或网页授权登录完成后，向本站注册桌面设备。核对同名电脑 ID 各不相同、同一安装重新登录保留编号、本机不进入可连接目标。本人设备支持备注、收藏、在线筛选和快速启动。启用自动刷新后，桌面通道已连接且没有活动会话时，设备页约每 10 秒同步一次。「登录设备」列出登录会话，撤销对应登录后应断开其桌面通道。

「进入桌面」和「观看模式」使用原生会话。关闭同账号免确认后检查被控方拒绝、超时和设置持久化，跨账号必须逐次同意。核对「开始协助」本机 ID 与目录一致、拒绝连接本机、观看不发送输入、断开立即停止共享。控制台链接仅可定位匹配当前目录的设备。

Windows 与 macOS 用系统凭据库保持登录，核对覆盖安装、到期、撤销和主动清除。桌面专用会话应按活动续期，管理台确认的网页授权和旧站点登录仍按原时限。另验 Mac 本机缺少权限时的引导、录屏与键鼠分别授权、重启应用后重新检测。

v0.1.2 的控制中心提供传输分辨率、画质、帧率上限、网络自适应、缩放与连接信息。需分别测试同账号同子网 QUIC 直连、UDP 不通时的 WSS 中转、直连中断回退及 v0.1.1 混合连接。

请按[桌面使用说明](../../desktop-gpui/README.md)分别在 Windows 和 macOS 上复验发起和接收，Linux 验证发起桌面会话及双向文件传输。下列历史媒体、接入工具和离线渲染结果不能证明 v0.1.2 已通过跨机验收。

### 2、媒体和性能

| 改动 | 复验与边界 |
| --- | --- |
| [Rust 宿主接口](../../src/native_host.rs)及[已解码帧队列](../../libs/lumapier-media/src/lib.rs) | 单独使用 `cargo check --locked --lib --no-default-features --features native-host`。屏幕切换或断开后拒绝迟到帧。GPUI 视频自检使用合成帧，验收真实观看需另测实际解码、呈现、失焦和释放。 |
| [硬件解码后的颜色转换](../../libs/scrap/src/common/decoded_batch.rs) | 所有参考包按序解码，按新到旧尝试转换。检查空帧、失败回退和突发批次，再用真实显卡测文字清晰度、CPU 和帧耗时。 |
| [局域网连接](../../src/client/classic_race.rs) | 已协商局域网地址时让系统选网卡，监听未就绪导致拒绝时在原预算内重试一次。经典连接竞速仅在中继先就绪且还有候选时短暂等待。强制中继、代理、双网卡、跨网和网络切换需分别实测。 |
| [Flutter 账号目录](../../flutter/lib/models/account_directory.dart)及[服务轮询](../../flutter/lib/models/server_model.dart) | 区分本人、授权和最近使用。验证换账号、跨页、旧站点、离线、启动参数和注销。重复开关会话，确认没有残留轮询和迟到回写。 |

### 3、品牌和退回

使用[图标生成工具](../../tools/brand-icons/README.md)从单一母版生成各平台尺寸。旧 Flutter 桌面入口和构建任务已移除。移动与 Web 仍依赖的共享代码继续保留。Windows 安装包仅安装到当前用户目录，不覆盖原有服务。早期桌面构建通过浏览器承载远程会话。v0.1.2 的原生控制、单文件收发和工具范围见本节第 6 项。历史制品未改动。

### 4、迁移前的验证基线

- Windows x64 的 [GPUI 预览](../../desktop-gpui/README.md)已独立构建。17 项常规测试和单独运行的 1 项离线渲染测试通过，设备数据为测试样例。核对了文件版本、平台图标和 6 个界面。尚未在 macOS、Linux 或 Windows ARM64 验证开窗。
- 对照 Flutter 3.24.5 与已有 CI 生成的桥代码运行全套测试，289 项通过，3 项按平台跳过。静态分析 0 错误，原有 4 条警告和 309 条提示未增加。未运行本地桥生成器。
- 使用隔离源码副本和锁定依赖，Windows 默认、Flutter、native-host 三种库以及 native-host 测试目标的 Cargo 类型检查通过。未链接整套音视频库，硬件解码转换另做了接口检查和独立算法测试。
- [帧队列](../../libs/lumapier-media/README.md)11 项测试及 Clippy 通过。本机并行编译期间，4K 紧密 BGRA 提交并取回的 P50 约为 0.2 微秒，RGBA 需原地换色，P50 约为 9.1 毫秒。已过期的 RGBA 直接丢弃。此项只测内存操作，不能推断实际远程帧率。
- 局域网竞速、真实身份源、多屏热插拔、安装后协议唤起和跨设备远程仍需独立实机验收。现阶段不据模拟测试调整用户的打洞开关或授予免密权限。

### 5、桌面切换后复验

Windows x64 在 [桌面工程](../../desktop-gpui/README.md)运行 `cargo test --locked` 和 `cargo test --locked offline_screens -- --ignored --nocapture`。34 项通过，另单独执行的离线渲染测试覆盖 13 屏，包括只有本机、观看确认、有效登录、四组设置及带备注操作的设备详情。隔离副本复用已有桥代码，28 项移动与共享回归通过，静态分析无错误，仍有 4 个已有警告。没有实机安装、升级、跨设备或跨系统验收。

### 6、设备界面与显示器

[统一标题栏](../../desktop-gpui/src/chrome.rs)提供显示器布局、设备动态、账号与菜单。登录页不再显示服务器地址。切换登录站点前须退出账号，未保存的编辑不影响密码或 SSO 登录。设备目录按平台分组，本机与远程设备共用标题、横幅和按钮布局，操作按设备能力区分。

按[设备工具说明](../../desktop-gpui/README.md)逐项复验。本机「收藏设备」与目标电脑的快速启动分别显示。更改常用工具顺序，核对前四项。切换站点、账号和设备，核对快速启动列表隔离。用两台电脑测试首次申请和部分分享。在请求端搜索、多选、排序、移除应用，复验下次获取只显示已授权的应用。用第三台同账号电脑确认不会继承授权。在目标端撤销全部分享后，检查旧快捷项无法启动，再重新申请。控制会话收到首帧后只允许一次启动请求。观看、跨账号和旧版本不能调用。系统受理回执与应用窗口实际可见需分别核对。

文件请求应由接收者选定新路径并在摘要一致后保存，覆盖同名冲突、双方取消、过大文件和传输中断。电源操作需先获目标用户同意，验证系统窗口弹出后取消。三者都需要单独验证真实系统行为。终端、端口映射及开机未接入新版桌面。

[显示器布局](../../desktop-gpui/src/displays.rs)读取系统已识别的显示器，提供系统投影操作指引。手机或平板作为无线副屏的功能延后，未加入虚拟显示驱动、独立收流或触控回传。移动端继续使用 Flutter 界面和 Rust 会话核心。[GPUI Kit 移动指南](https://gpui-kit.com/docs/mobile/)将移动集成列为实验阶段，切换前需分别复验 Android 与 iOS 的授权、生命周期和真机操作。

在 Windows x64 跑 `cargo test --locked -- --include-ignored`，45 项通过。用合成账号在 920×680 和 740×560 各渲染 17 屏，模拟点击顶栏和侧栏，核对网络编辑、取消与恢复预设。Clippy 严格模式通过。未实际安装、测试无线投影、访问生产或连接跨机画面。

### 7、v0.1.3 首轮源码的会话画质与文件队列

[首轮源码](https://github.com/xjfyt/LumaPier/commit/2330074afd9375ab614f1b64e0df3632f702e289)已推送，尚未公开发行。以下为源码构建的复验步骤。当前公开附件见 [v0.1.2 发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.2)。

- 用 v0.1.1 被控端共享 16:9 主屏，核对最大实收尺寸为 1600 × 900。用 v0.1.3 源码主控连接 v0.1.2 被控端，检查再点已选档位后关闭自适应。两端均换用 v0.1.3 源码构建时，退出托盘里的旧进程，重启并协商 v2。
- 使用足够大的 16:9 源画面，检查 1080p、1440p 和 4K 等档位在自适应拥堵时只调整帧率和 JPEG 质量。对照原屏和实收尺寸，另验较小源、非 16:9 主屏和压缩后仍超过 1 MiB 的画面。旧被控端没有原屏元数据时检查实收尺寸仍可显示。
- 点击「1080p 清晰」，核对 1080p 上限、清晰（85）、30 FPS 上限及自适应关闭。开启自适应，再选当前分辨率或换档，两次分别检查开关是否关闭。
- 按站点、账号和设备切换，确认记住的画质互不影响。用旧协议打开「预设下次画质」子面板，返回后检查当前连接不受影响，升级重连后核对预设是否生效。暂停键鼠控制后检查鼠标、滚轮和按键不再发送，恢复后再操作。观看模式不能取得控制权限。
- 同账号两台空闲电脑分别试发 1 个、32 个文件，另验 33 个、空文件及超过 64 MiB 的单项被拒绝。核对接收端逐项「另存为」，中途或最后一项失败时均暂停。重试时重选单个同名文件，核对新大小与接收设备，确认前不得产生发送邀请。取消重试应回到暂停状态。「发送剩余文件」应跳过失败项。另验发送前移除、排队时文件变更、取消当前、取消全部和断线后清空队列。

### 8、本地开发中的直连、中转与区域编码

本节记录新增多区域编码前的本地验证。Windows 下执行 `cargo test --locked -- --include-ignored` 共 139 项通过，Clippy 严格模式通过。验证首选候选无响应时改用另一条已认证路径，以及中转写入阻塞时仍能收到键鼠释放和结束消息。

**本机回环复验**　在隔离副本中通过一对 QUIC 端点传输合成画面，按 720p、1080p、1440p、720p 切换。每次解码尺寸符合预期，随后各发送五次局部更新。底图确认在进程内传递，服务端另用独立数据库核对 WebSocket 协商与转发。这些结果未覆盖跨机网络和系统录屏。

**单次鼠标移动**　在 1280 × 720 的合成桌面上，首次完整画面已经传送并确认。之后模拟一次鼠标位置变化，对同一次更新比较两种编码。完整 JPEG 为 59,926 字节，矩形更新为 1,779 字节。两者均不含共同的 36 字节会话编号和网络头。该样本未计入初始画面、后续刷新和确认消息，不能用于估算整场会话的带宽节省比例、帧率或延迟。

**连续更新复验**　另有[独立的合成测试](../../desktop-gpui/src/live/host/encoder/updates.rs)，在桌面工作区运行 `cargo test --locked office_pointer_updates_wait_for_ack_and_ignore_dropped_patches -- --nocapture`。该用例确认底图前发送完整画面，确认后产生 12 次局部更新，每 4 次只解码最后一次，再检查底图过期后的刷新。本机复验中，首帧为 120,567 字节，12 次局部更新合计 9,303 字节。对照值 1,446,804 字节按首帧大小乘以 12 估算。该用例按含会话编号的消息长度统计，口径与前述单次样本不同。

**仍需跨机核验**

- 同账号、同子网，在有线、无线和虚拟网卡并存的电脑上检查局域网直连。限制测试设备间的 UDP，再验证直连失败和已连接后中断两种情况下的回退原因、画面恢复及键鼠释放。
- 两端及服务端均换用本地实现，分别测试直连和中转。对比移动鼠标、文字输入、连续滚动和视频播放时的实收尺寸、帧率、码率与「局部帧占比」。该占比按画面消息数计算，不代表节省的字节比例。
- 分别换回旧端或不支持区域编码的服务端，核对画面能以完整 JPEG 继续传输。保持同一档画质测试经中转的输入响应，另验中断授权通道后共享停止。

### 9、本地开发中的多区域更新与带宽控制

Windows 桌面运行 `cargo test --locked -- --include-ignored` 通过 153 项，Clippy 严格检查通过。滚动复用的参考及适用范围见 [RDP 图形更新](../07-inspired/projects/rdp.md)。

下列命令在 `desktop-gpui` 目录执行。局部帧测试使用合成画面，带宽测试使用模拟时钟，均不需要登录或连接真实设备。

```shell
cargo test --locked distant_pointer_updates_match_a_full_frame_after_a_dropped_atlas -- --nocapture
cargo test --locked scrolling_reuses_confirmed_pixels -- --nocapture
cargo test --locked sub_block_and_odd_scroll
cargo test --locked selected_target_applies_to_both_paths_even_for_expensive_frames
cargo test --locked idle_text_gets_one_sharp_repair_after_sustained_motion
cargo test --locked control_center_updates_the_live_session_without_forwarding_clicks
cargo test --locked center_gallery -- --ignored --nocapture
```

**已复验的滚动样本**　1280 × 720 合成灰度文档中，固定光标和边栏，正文分别滚动 32 和 −64 像素。整帧为 189,554 和 188,615 字节，复用底图对应为 10,125 和 17,493 字节，均含会话编号，不含初始底图和网络头。两次解码与同帧 JPEG 的解码结果逐像素一致。另在 743 × 429 原始像素上验证双向移动 1 至 103 像素和边缘编辑的重建。彩色压缩、缩放重采样、视频和连续长滚动的结果可能不同。

**已复验的多区域样本**　[远距离指针移动](../../desktop-gpui/src/live/host/encoder/updates.rs)使用 1280 × 720 灰度图、JPEG 质量 72 和 16 × 32 的模拟指针。确认底图后，将指针从左上移到右下，跳过一次中间更新。最新拼图解码后与同一画面的整帧解码结果一致。底图为 111,018 字节，同一次远距离更新用完整 JPEG 为 110,213 字节，用两块矩形拼图为 773 字节。三者均含 36 字节会话编号，不含网络头。对比单次更新时不重复计入底图。该用例使用对齐的灰度图块，不能据此推断所有彩色画面逐像素一致。

**带宽和菜单复验方法**

- [带宽用例](../../desktop-gpui/src/live/host/rate.rs)在直连和中转两种配置下模拟 60 秒，分别指定 1、3、8、16 Mbps。用固定大帧和大小交替的消息核对累计字节数。另验连续大帧后降低质量，静止时恢复并请求一次清晰补帧。模拟不含真实编码、网络抖动、协议开销和显示延迟。
- [控制中心测试](../../desktop-gpui/src/live/screen/click_tests.rs)检查菜单切换、画质、带宽、键鼠暂停和点击拦截。最后一个预览用例另需 GPU 与中文字体，输出到临时目录。检查 920 × 680 和 740 × 560 下的六个左侧子菜单、兼容提示及下次画质预设。
- [Windows 采集](../../desktop-gpui/src/live/windows/rows.rs)按画面行比较变化，复用未变化行的像素。测试带行尾填充的画面，并在非整数缩放下核对光标尖端和点击落点。[macOS 采集](../../desktop-gpui/src/live/capture.m)保留最新的完整缓冲，读取时再转换为 RGB。需在 Mac 实机复验静止画面、切换尺寸及重新取得录屏权限，离线合成编码用例不覆盖系统采集。
- 使用隔离站点和两台获授权的测试电脑，在「画质」选精细、60 帧，再单独把「带宽」改为 2 Mbps。确认画质和帧率上限保留。切换「画质 → 自动」应回到自动带宽。用 `Ctrl+Alt+F` 切换全屏，打开菜单时按两次 `Esc` 依次收起子菜单和主菜单。观看会话应显示「退出观看」，并且没有暂停键鼠选项。
- 分别核对完整协商、仅有单矩形能力、仅有 v2 三种组合。只有第一种组合可以发送多区域更新和手动带宽目标。用相同画面和时长分别测试静止、输入文字、远距离移动指针、滚动与播放视频。记录连接路径、实收尺寸、接收码率和操作延迟。自动与手动档应分开记录。跨机表现仍待实测。

设计参考见 [RustDesk 画质控制](../07-inspired/projects/rustdesk.md)、[TailRemote 会话码率](../07-inspired/projects/tailremote.md)与 [KuKu Remote 网络配置](../07-inspired/projects/kuku-remote.md)。本轮未对三个软件进行同机性能对比。

### 10、Tailscale、反馈调度和硬件视频对照

[调研记录](../07-inspired/projects/tailremote.md)给出上游源码版本和 Issue 链接。以下为 2026-12-22 Windows 上本地验证，未发布。

- 客户端 `cargo test --locked -- --include-ignored` 通过 165 项，含合成网卡、候选排序、QUIC 回环、协商限制、切换路径后重置统计和码率反馈。服务端在独立 PostgreSQL 空库完成 WSS 联调，覆盖混合地址、保留网段、跨账号和旧版回退。
- [调度模型](../../desktop-gpui/src/live/host/rate/feedback.rs)用 JPEG 质量值乘 800 字节模拟每帧大小，1080p、60 帧上限。链路设为 2 Mbps，预热 8 秒后 60 秒平均入队 2.056 Mbps。另一场景第 8 秒后将链路从 2 恢复至 24 Mbps，第 8、28、44 秒分别入队 2.048、10.496、23.040 Mbps。上探有延迟，大帧可能短时超出目标。测试没有实际编解码或网络传输。
- [连续滚动对照](../../desktop-gpui/src/live/host/encoder/updates/motion_test.rs)用 `cargo test --release --locked rolling_desktop_payload -- --nocapture` 运行实际 JPEG 发送器。1920×1080 合成文档每帧滚动 5 像素，叠加移动色块，质量 72，共 180 帧。按 3 秒画面计算载荷，包含画面头，不含会话号、封包、采集、限速和网络传输。
  - 下一帧前收到确认时，固定底图为 24,749,718 字节（66.00 Mbps），按滚动补丁开销更换底图后为 15,588,292 字节（41.57 Mbps），减少 37.0%。完整画面从 3 张增加到 8 张，滚动时每次要补的区域变小。离低带宽下稳定 60 帧仍有差距。
  - 确认延迟 4 帧时，两个版本均为 30,228,041 字节（80.61 Mbps），包含 12 张完整画面。等待确认期间需要能独立解码的画面。该样本用于比较算法，不能预测跨机帧率。与下方硬件实验画面结构相近，像素格式、内容和质量标准不同，不能据此计算相同画质的压缩比。
- [硬件回环测试](../../desktop-gpui/tools/mf-probe/README.md)通过合成 NV12 纹理、硬件 H.264 编码和本机解码测量载荷与亮度误差。编码耗时只含提交到输出。桌面客户端未链接该工具。
- [控制中心](../../desktop-gpui/src/live/screen/panel.rs)区分接收和解码帧率。复制摘要使用固定字段，排除设备名、会话编号、账号与网络地址。本端丢包率来自本端 QUIC 发包计数，不能代表视频下行丢包率。

**小规模复验**　只需两台获授权的测试电脑与隔离站点。先在同一局域网，再在不同网络且同一 Tailnet 下，最后选择无法使用以上路径的中转场景。各测一次静止阅读、打字、滚动和全屏视频。核对同一分辨率、画质和帧率上限下的实际路径、码率、接收与解码差距。对照 Tailscale 自身状态中的 direct 或 relay，区分物理直连与 DERP。确认终止连接后不再反馈，以及尾网断开时保持当前授权并回退到站点中转。真实跨机流量、Mac 采集和端到端延迟仍待复验。

### 11、桌面会话混合编码

Windows 本地开发版的[对照测试](../../desktop-gpui/src/live/host/encoder/updates/motion_test.rs)使用和第 10 节相同的合成滚动文档，取 1920×1080、质量 72、60 fps 上限。先独立完成编译，再分别运行以下测试。它们需要兼容的硬件编码器，常规 CI 会跳过。

```powershell
cargo test --release --locked rolling_desktop_paced -- --ignored --nocapture
cargo test --release --locked rolling_desktop_hybrid_roundtrip -- --ignored --nocapture
```

**按实际时钟送帧**　每组 10 秒，使用生产端调度器、发送线程和本机解码器。帧数按解码完成时间统计。每组前 4 秒计入硬件冷启动和大幅画面开销，后 6 秒单列。手动目标只控制客户端调度，未接入真实限速网络。

| 发送策略 | 前 4 秒 fps / Mbps | 后 6 秒 fps / Mbps |
| --- | ---: | ---: |
| 仅 JPEG，4 Mbps 目标 | 1.50 / 4.816 | 1.00 / 3.640 |
| 自动切换，4 Mbps 目标 | 10.75 / 3.918 | 51.67 / 2.905 |
| 自动切换，局域网自动档 | 57.25 / 12.871 | 58.33 / 7.699 |

4 Mbps 目标下，早期大图和冷启动仍然明显影响流畅度。试过将初始化提前一张画面，前 4 秒仍为 10.75 fps，未保留这项改动。仅 JPEG 的低帧率与大幅文字滚动有关，不能套用到日常打字。

**固定 180 张画面对照**　逐帧编码并解码相同的 RGB 序列，收到解码结果再提交下一帧，省略实际调度。载荷按 3 秒素材时长折算。包含开头的 JPEG 消息和关键帧，不含网络头。RGB PSNR 按所有画面三个通道与原图的均方误差计算，越高表示误差越小，不能直接推断文字可读性。不同运行的硬件准备时间会影响混合比例。

| 编码设置 | H.264 帧数 | 全部载荷 Mbps | RGB PSNR dB |
| --- | ---: | ---: | ---: |
| 仅 JPEG | 0 | 40.894 | 30.07 |
| 自动切换，局域网自动档 | 159 | 12.545 | 37.66 |
| 自动切换，4 Mbps 目标 | 164 | 7.629 | 28.70 |

对比同一批帧，自动档总字节数减少约 69%。4 Mbps 目标下误差变大，且关闭调度逐张喂入时，视频段本身折算为 4.523 Mbps。不能把该模式当作硬性峰值上限。

测试未覆盖真实采集、弱网与往返时延、GPU 显示、输入响应、Mac 真机或与 TailRemote、RDP 对跑。同步进行全量编译时曾有一轮未能进入硬编。现允许初始化或出帧失败后等待两秒再试一次，后续失败继续 JPEG。尚未验证各显卡在持续负载下都能恢复。服务端隔离联调用模拟封装检查协商、角色、排队与回退，与上述客户端编解码测试分别执行。

[beta.11](06-beta11.md) · [历史变更记录](01-changelog.md) · [beta.10](05-beta10.md) · [历史 beta.9](03-beta9.md) · [返回文档中心](../README.md)
