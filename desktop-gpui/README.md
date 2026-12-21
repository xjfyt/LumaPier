# LumaPier 桌面客户端

> **状态** — CURRENT · 原生桌面工作区<br>
> **对应代码** — [应用入口](src/main.rs)、[Windows 安装器](packaging/windows.ps1)、[macOS 和 Linux 打包](packaging/unix.sh)、[三平台构建](../.github/workflows/lumapier-gpui.yml)<br>
> **维护提示** — 更改协议、安装范围、依赖或构建方式时同步复验。<br>
> **最后验证** — 2026-12-21（Windows x64 调试版实包、中文安装入口、协议、内嵌 MSI 与便携包校验）

## 一、运行与登录

在本目录执行 `cargo run --locked`。工具链由 [rust-toolchain.toml](rust-toolchain.toml) 固定，桌面工程有独立的锁文件、图标和横幅。需要仓库内的共享媒体库和 `res` 原生资源，无需 Flutter SDK、移动端工程或桥代码。Windows 需要 MSVC 与 Windows SDK，macOS 需要 Xcode，Linux 系统包见[三平台构建](../.github/workflows/lumapier-gpui.yml)。

登录页直接输入账号和密码，也可以选择浏览器或 SSO 登录。登录页不提供站点编辑框。更换站点时进入右上角菜单的「网络设置」，或进入「设置 → 网络」。登录后需先退出。仅填写可信的 HTTPS 根地址，连接检测不会提交账号和密码。未保存的编辑不会用于登录。保存其他站点会取消原有登录验证并清空登录输入。

未预设且没有本地设置时，点登录会引导到网络设置。预填站点时按[公开接入配置](../docs/10-developer-api/01-client.md)设置构建变量 `LUMAPIER_PUBLIC_PROFILE`，桌面入口只读取 `api`。仅允许公开信息。不要在构建变量内填写账号、令牌或身份源密钥。

## 二、设备与连接

- 「全部设备」将电脑、手机和平板等分组。使用放大镜搜索、切换在线过滤，点击信息图标核对资料。登录后的铃铛显示本次登录期间最近六条设备数量和上下线变化，退出后清空。账号菜单可进入本机或登录设备。
- 设备栏中的「本机」代表当前登录的主控电脑。登录不会自动开启被控服务。其他登录记录和本人可连接的设备分开管理。
- 本机页只展示当前登录信息和管理入口，不向本机发起协助。若这台电脑另装了被控端，在「设置 → 安全 → 本机被控设备」填写本人目录中的被控 ID，点击「标记为本机」。客户端按站点、账号、设备编号和记录号保存标记并从远程目录排除该设备，临时协助与观看也会拦截这个编号。设备移除或记录号变化后标记失效。登录信息无法自动确定被控 ID，同名设备不会合并。
- 顶栏「安全锁定」会立即清空本地登录和输入、关闭独立会话并尝试注销服务端登录，恢复使用需重新登录。浏览器、其他客户端和操作系统的登录不受影响。「帮助与反馈」及「检查更新」分别打开项目问题页和发布页，不会自动下载安装。
- Windows 默认点击关闭会隐藏至系统托盘。单击图标恢复主界面，右键可显示主界面、安全锁定、帮助与反馈、检查更新或退出。安全锁定仅在登录后可用。可在「设置 → 常规」关闭最小化到托盘。系统托盘无法注册时关闭窗口会直接退出，运行中失去托盘时会尝试恢复图标，失败则恢复主界面。退出应用会关闭独立会话窗口。
- 选择本人设备后可编辑别名、设置收藏、复制设备 ID 或打开查看器核对并请求连接。部分能力需要服务端支持。网页独立验证登录状态，设备端授权策略仍然生效。选择「观看模式」时会先确认站点支持该入口，网页查看器禁止发送键鼠、粘贴和输入法文字。旧站点不能发起观看。
- Windows 默认用独立的 WebView2 窗口打开本站查看器。每个窗口需要单独登录，退出桌面账号会关闭该账号的独立窗口。需要使用浏览器登录态或电脑没有 WebView2 运行时时，可在确认页选择「用浏览器打开」，也可在安全设置关闭「独立会话窗口」。macOS 和 Linux 继续使用系统浏览器。外部浏览器的登录和退出由浏览器管理。
- 「最近打开」按站点和账号保留最多 20 台本人设备的编号、记录号、打开时间和模式，保存在本机配置目录的 `recent-v1` 中。打开查看器不代表连接成功。临时协助不记录，设备移出目录或重新绑定后旧记录不再显示。可单条移除或确认清空。在「设置 → 安全」中关闭「记录最近打开的设备」可停止新增，已有记录仍可手动清空。
- 控制台通过 `lumapier-desktop://` 选择目标。客户端重新核对站点、账号、设备 ID 和记录号，仍需手工发起连接。链接不提供连接授权。
- 「设置」按常规、安全、键盘和网络分组。切换账户前请退出登录。设备目录、登录记录、控制状态分别核对。

### 1、无线副屏

右上角的「无线副屏」按系统提供的逻辑坐标绘制本机屏幕布局，可选择屏幕查看尺寸、方向和主屏标记。Windows 可点击「识别屏幕」短暂显示编号，未登录也可打开。Windows 支持的设备可按 [Microsoft 无线显示指南](https://support.microsoft.com/zh-cn/windows/hardware/display-graphics/screen-mirroring-and-projecting-to-your-pc-or-wireless-display)操作，使用 Win+K 选择接收端、Win+P 选择扩展。两台设备都要支持 Miracast。接收电脑可能需要单独启用「无线显示器」可选功能。应用只在用户点击后打开系统设置，不会安装驱动或主动连接。

本机显示器清单不代表发现了无线设备。现版没有 LumaPier 手机或平板副屏接收器。观看模式只显示已有画面，不增加桌面区域。

## 三、构建和打包

运行 `cargo build --locked --release`。输出为 `target/release/LumaPier.exe` 或 `target/release/LumaPier`。按目标系统选择打包命令，制品及 `SHA256SUMS` 在 `target/packages/release/`。使用默认 Cargo 目标目录。

| 系统 | 打包命令 | 制品与安装方式 |
| --- | --- | --- |
| Windows x64 | `pwsh -NoProfile -File packaging/windows.ps1` | 双击 `LumaPierSetup.exe` 进入中文安装向导。也可使用同包的 `LumaPier.msi` 或解压便携版 ZIP |
| macOS | `bash packaging/unix.sh` | ZIP 内含 `LumaPier.app` 与专用协议声明。使用本地临时签名，未做发行公证 |
| Linux | `bash packaging/unix.sh` | tar.gz 内含 `bin/LumaPier`、图标与桌面文件。解压后可直接启动。桌面环境接管链接还需按当前系统安装桌面文件并确保程序在 PATH 内 |

Windows 打包需要 PowerShell 7.2 以上版本、Python 3、CMake 和 Visual Studio C++ 工具。脚本使用 NuGet 本地缓存中的 WiX 4.0.5，缺包时从 NuGet 下载固定版本，先核对 SHA-256 再提取。打包前复核主程序版本和图标，打包后检查 MSI 文件清单、当前用户协议注册和安装器内嵌 MSI 的摘要。打包脚本不会执行安装。

安装版位于当前用户的 `%LOCALAPPDATA%\Programs\LumaPier`，独立维护开始菜单、卸载项及 `lumapier-desktop://`。不替换原有系统服务，不改写原 `lumapier://` 协议。便携版不向系统注册协议。调试构建可用 `pwsh -NoProfile -File packaging/windows.ps1 -Profile debug` 在独立的 `target/packages/debug/` 目录检查制品，勿作正式分发。

## 四、验证

```shell
cargo test --locked --manifest-path ../libs/lumapier-media/Cargo.toml
cargo test --locked
cargo test --locked offline_screens -- --ignored --nocapture
# Windows 桌面，已安装 WebView2
cargo test --locked hidden_view_loads_loopback_and_closes_on_logout -- --ignored
```

截图测试需要图形后端和中文字体，用模拟账户与设备离线渲染，结果写入单独的临时目录。主分支相关路径变动、拉取请求和手动触发会执行构建。CI 制品为 `LumaPier-Windows`、`LumaPier-macOS`、`LumaPier-Linux`，保存 14 天。实际安装卸载、原生会话、签名公证和跨机控制需分别验收。
