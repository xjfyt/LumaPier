# LumaPier 桌面版 v0.1.4

> **状态** — CURRENT · v0.1.4 升级说明，公开附件以 [GitHub 发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4) 为准<br>
> **对应代码** — [桌面工作区](../../desktop-gpui/README.md) · [三平台构建](../../.github/workflows/lumapier-gpui.yml) · [会话约定](../10-developer-api/01-client.md)<br>
> **维护提示** — 变更包名、移动端兼容条件或实际测试范围时复核。<br>
> **最后验证** — 2026-12-29（本地交互回归，发行校验见构建记录）

## 一、从 v0.1.3 升级

先结束会话，备份站点并在隔离环境确认可恢复，再升级 [LumaPierServer v0.1.4](https://github.com/xjfyt/LumaPierServer/releases/tag/v0.1.4)。更新两端的桌面应用，Windows 上从托盘完全退出旧程序。在「设置 → 网络」确认站点，在「设置 → 安全」核对同账号连接策略。

## 二、日常操作

- **找设备**　「全部设备」和「收藏设备」支持 Ctrl+F 或 ⌘F 查找名称及分段设备号。搜索临时展开命中的分组，Esc 返回原列表。设备行可直接收藏、观看或进入桌面。
- **开始协助**　选择最近打开或收藏的在线设备可以补全编号，核对设备后再选观看或控制。最近记录可按原模式重新发出请求。
- **会话中**　顶栏可暂停控制，全屏底栏可恢复。网络状态可收起或关闭。控制中心显示连接阶段耗时，文件队列显示已送达字节、均速和预计剩余时间。
- **连接手机**　Windows 可与配套移动预发行版配合。Android 与 iOS 可请求观看、操作 Windows 或显示只读副屏。Android 还可主动开启接听，允许同账号 Windows 发起观看或控制请求。每次连接都需要对端同意。

## 三、安装包与限制

| 系统 | 文件 |
|---|---|
| Windows x64 | `LumaPierSetup.exe`、`LumaPier.msi` 或免安装 `LumaPier-windows-x64.zip` |
| macOS Apple 芯片 | `LumaPier-macos-arm64.zip` |
| Linux x86_64 | `LumaPier-linux-x86_64.tar.gz`，只支持发起桌面会话 |

按[下载说明](../02-getting-started/01-download.md)检查本版本的 `SHA256SUMS`。手机相关功能只适用于 Windows 桌面端。直连需要可达的网络和在线的站点，失败时可经站点中转。副屏需要独立扩展屏或兼容的虚拟屏驱动，应用不会自动安装驱动。移动端单独预发行，尚未完成真机双向控制和虚拟屏插拔验证。

[返回文档中心](../README.md)
