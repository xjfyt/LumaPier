# Windows 运行说明

> **状态** — CURRENT · 新版原生程序与独立接入工具的运行区别<br>
> **对应代码** — [窗口](../../../tools/lumapier-windows/Window.cs)、[启动与校验](../../../tools/lumapier-windows/Client.cs)、[配置](../../../tools/lumapier-windows/Profile.cs)、[健康检查与诊断](../../../tools/lumapier-windows/ApiHealth.cs)<br>
> **维护提示** — 调整 Windows 支持范围、运行时版本、启动参数或原版数据目录时复核。<br>
> **最后验证** — 2026-12-29（桌面版 v0.1.4 安装与退出设置按源码核对）

## 一、运行边界

**桌面版 v0.1.4**　Windows x64 用户从[桌面发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4)选择 `LumaPierSetup.exe` 或 `LumaPier.msi`，安装目录为 `%LOCALAPPDATA%\Programs\LumaPier`。便携 ZIP 解压后直接运行 `LumaPier.exe`。仅在客户端登录期间接入桌面通道，退出程序后无法接受连接。默认使用 Windows 凭据管理器保持登录。覆盖安装前请退出托盘程序。安装不会移除旧版服务。请按[桌面使用说明](../../../desktop-gpui/README.md)核对版本、站点、本机 ID 及授权。

**区分两个 Windows ZIP**　桌面正式版的 `LumaPier-windows-x64.zip` 只含程序和许可文件。历史启动器的 `LumaPier-Windows-x64.zip` 另有 `runtime` 目录。两个文件名仅大小写不同，建议分目录存放，分别使用各自发行页的校验值。

**历史 beta.11 安装包**　x64 与 ARM64 各自提供安装 EXE、MSI 和便携 ZIP。前两者使用同一份中文 MSI，默认安装到 `%ProgramFiles%\LumaPier`，服务名为 `LumaPier`。便携 ZIP 解压后从 `LumaPier\LumaPier.exe` 启动。首次试用请保存旧站点设置，核实旧服务的运行状态，确认无活动会话。新版不会代为卸载原版或迁移其登录凭据。遇到系统权限提示时，确认发布来源和操作影响后再继续。

**独立接入工具**　下文仅适用于带官方运行时的 ZIP。使用预构建包需要 Windows x64 与 .NET Framework 4.8。普通用户解压后运行 `LumaPier.exe`。只有从源码构建时才需要 PowerShell 7.2 或更高版本及编译器。随包的原版程序保留 RustDesk 界面和品牌，LumaPier 窗口采用独立的 WPF 界面。

按[下载说明](../../02-getting-started/01-download.md)选取 `LumaPier-Windows-x64.zip` 并核对其同名校验文件。启动器版本为 `0.1.0`，原版程序为 `1.5.5`。原版发布者签名不覆盖重新打包的 ZIP 或启动器。文件名带 12 位提交号的 Windows 原生构建包不带该启动器。

| 用户操作 | 实际效果 |
|---|---|
| 选择配置或编辑表单 | 在窗口内校验或编辑。更换配置后，注册选项恢复为关闭 |
| 检测 API | 向选择的管理服务发一次健康请求，展示本次耗时 |
| 查看诊断 | 检测结束后显示入口。打开时隐藏服务器配置，在当前窗口查看只读摘要，可按需复制或另存为 TXT |
| 打开管理台 | 确认地址后交给系统默认浏览器打开 |
| 网页连接 | 仅使用 API 根地址构造 `/webclient/`。需 HTTPS 或本机回环地址。确认后由浏览器登录，不启动原版或附带配置信息 |
| 默认启动 | 通过 `--no-server` 打开原版，不由 LumaPier 安装服务。原版可能显示未就绪 |
| 勾选注册后启动 | 请求正常打开 RustDesk。连接身份校验与会话确认仍由原版处理 |

启动器拒绝以管理员身份直接启动原版。发现已安装或已有运行中的 RustDesk 时，使用[手动导入](../../README-ZH.md)流程。LumaPier 不设置常驻进程，不写入注册表或代为保存登录口令。

## 二、配置与数据

诊断不读取 RustDesk 日志或账户数据。启动器只保留最近一次检测的[脱敏结果](../../10-developer-api/01-client.md)，编辑字段、切换配置或重新检测后清空。复制会替换系统剪贴板内容，另存只创建新文件。已经复制或另存的内容由用户自行保管。健康请求耗时不能用于判断远程桌面延迟。

启动时使用原版便携程序的进程级输入 `RUSTDESK_APPNAME` 传递当前配置。服务器详情不会写入可执行文件名和命令行。直接启动可选定 ID 服务器、API 与公钥，实际中继由 ID 服务器下发。

配置选择只改变当前启动参数。原版仍可能读写当前 Windows 用户的 RustDesk 配置、登录状态和日志。不同配置之间不提供独立 Windows 账户或数据隔离。切换不同管理服务前，请在旧服务中登出并完全退出原版。

## 三、其他平台

独立启动器只支持 Windows x64。其他系统可按[多平台构建说明](../../06-build/02-source.md)选择原生客户端。LumaPier 分发、打包和联调结论仅覆盖[验证记录](../../08-progress/01-changelog.md)注明的范围。

[返回文档中心](../../README.md)
