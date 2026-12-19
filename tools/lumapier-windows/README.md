# LumaPier · Windows 接入工具

> **状态** — CURRENT · 现行 Windows x64 试用版<br>
> **对应代码** — `Profile.cs`、`Client.cs`、`ApiHealth.cs`、`Window.xaml`、`Window.cs`、`build.ps1` 和 `Tests.cs`<br>
> **维护提示** — 更新原版版本、启动方式、配置字段、健康接口或管理台路径时，同步修改本页与测试。<br>
> **最后验证** — 2026-12-20

## 一、下载与校验

这份说明适用于带中文启动器的 Windows x64 便携包。LumaPier 预发布标签为 `v0.1.0-beta.10`，诊断中显示的启动器版本为 `0.1.0`，随包的官方 RustDesk 为 `1.5.5`。三者分别标识发行批次、启动器和桌面程序。

1. 在[LumaPier 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.10)核对标签。附件可用时，下载 `LumaPier-Windows-x64.zip` 与 `LumaPier-Windows-x64.zip.sha256` 到同一目录。文件尚未列出时，请向管理员索取已核验的包，或查阅[下载指南](https://github.com/xjfyt/LumaPier/blob/master/docs/02-getting-started/01-download.md)。
2. 在下载目录打开 PowerShell，运行下列命令。将结果中的 `Hash` 与校验文件开头的 64 个字符逐一核对，大小写可忽略。校验值不一致时停止使用。

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\LumaPier-Windows-x64.zip
Get-Content -LiteralPath .\LumaPier-Windows-x64.zip.sha256
```

SHA-256 用于检查文件是否一致。构建时验证的官方发布者签名只覆盖 RustDesk 原始便携程序。LumaPier 启动器及本次重新打包的 ZIP 未附 LumaPier 发布者签名。请从可信入口下载，不要将带有私人配置的目录重新打包分发。

## 二、首次使用

1. 在 Windows x64 上解压完整软件包。保留 `LumaPier.exe` 与 `runtime` 的相对位置，以普通用户双击 `LumaPier.exe`。LumaPier 是独立接入工具，远程桌面窗口使用 RustDesk 原版界面。
2. 选择配置，或点击「打开文件」读取管理员提供的 JSON / TXT 文件。也可以点击「粘贴配置串」读取剪贴板，或者手动填写。对照管理员提供的信息核对服务器、公钥和 API 地址。
3. 若 API 指向本机，请先建立管理员提供的本机转发，或启动本机服务。点击「检测 API」检查服务状态。点击「打开管理台」会在浏览器中打开 API 根地址下的 `/_admin/`，登录前请确认地址和连接可信。
4. 点击「启动 RustDesk」并确认。默认只打开主控端。需要从其他设备连接本机时，可在启动前勾选「同时注册本机为可连接设备」。请只接受自己确认的请求，结束后退出 RustDesk。
5. 也可点「网页连接」。核对地址后，默认浏览器打开同一 API 根地址下的 `/webclient/`。使用 HTTPS 或本机回环地址，登录后选择已获授权的设备。网页模式不会启动桌面程序，也不把本机注册到服务器。使用共享电脑时请在网页中退出登录。

需要向管理员说明检测结果时，点击底部「查看诊断」。确认内容后选择「复制诊断」或「另存为 TXT」。复制会替换剪贴板，另存请使用新文件名并避开 `profiles` 目录。诊断只记录本次检测的状态、耗时、建议、时间、系统位数和启动器版本。不会附带配置、原始响应或账户信息，也不会自动发送。点击「返回配置」继续操作。

默认的主控模式会传入 `--no-server`，本机不会主动注册为可连接设备。此时原版窗口底部可能出现「未就绪，请检查网络连接」。请用 LumaPier 的「检测 API」单独检查管理服务，账号登录和地址簿可以独立工作。需要注册时，先完全退出原版，勾选注册选项后再启动。

若已有安装或程序仍在运行，请改用「复制配置串」。打开 RustDesk 的「设置 › 网络 › ID/中继服务器」，点击粘贴图标「导入服务器配置」，核对并保存。该操作会修改原版网络设置，切换前请先导出并妥善保管原配置。

## 三、配置和分发

| 字段 | 输入要求 |
|---|---|
| `host` | ID 服务器主机名、IPv4 或带方括号的 IPv6，可以加端口 |
| `relay` | 可留空。便携启动使用 ID 服务器下发的中继地址，指定中继需要在原版网络设置中导入 |
| `api` | HTTP 或 HTTPS 根地址，不含登录信息、路径、查询和片段。直接启动及管理台访问均需要此项 |
| `key` | 服务器提供的 Base64 公钥，解码后为 32 字节。请勿填写私钥、口令或令牌 |

- 可在 `LumaPier.exe` 同级建立 `profiles` 目录。`profiles/local.json` 会自动填入表单，其他 JSON 和 TXT 文件按文件名排序，列表仅显示编号。选择文件不会自动打开网络连接。
- JSON 为 UTF-8 对象，仅接受上表中的字符串字段。「导出文件」写入 RustDesk 标准配置串，拒绝覆盖同名文件。「复制配置串」会更新系统剪贴板。配置串可还原，请勿上传到公开仓库或公共聊天。
- LumaPier 不安装服务、不修改注册表、不保存口令。原版程序沿用当前用户的 RustDesk 配置和日志目录。启动时为该次进程提供 ID 服务器、公钥和 API，切换配置需先完全退出原版。
- 使用 HTTPS 时请向管理员确认入口端口。RustDesk 1.5.5 可能移除 HTTPS 地址上的 `21114` 端口，LumaPier 会阻止该组合直接启动。非回环 HTTP 不适合提交登录凭据。

## 四、如何看检测结果

参考 [CrossDesk 的连接延迟显示](https://github.com/kunkundi/crossdesk/blob/58378cca5629abb7dc884df5827bc9ddecab321c/apps/desktop/src/gui/runtime/connection_latency.h)，LumaPier 在接入前显示本次检测的总耗时。这个数值包含 HTTP 处理时间及可能的旧版重试，不能代表远程画面延迟、ID 注册或中继质量。

仅在点击「检测 API」时向表单中的 API 根地址发送 `GET /api/client-health`。只有此路径返回 HTTP 404 且检测预算尚有余量时，才向同一协议、主机和端口的 `/health` 再请求一次，兼容旧版。两次请求合计最多等待 5 秒，响应正文累计上限 8,192 字节。不发送账号、公钥、Cookie 或系统凭据，不跟随重定向，不使用系统代理。

最终响应需为 HTTP 200，且 JSON 的 `status` 与 `database.status` 均为 `ok`。若最终仍为 404，请核对 API 地址、客户端与服务端版本以及代理转发规则。其他错误请检查本机转发、证书和服务状态，修改地址后重新检测。

## 五、构建与核验

仓库根目录运行以下命令。需要 Windows x64、PowerShell 7.2 或更新版本和系统 .NET Framework 4.8 的 C# 编译器。

```powershell
pwsh -NoProfile -File .\tools\lumapier-windows\build.ps1 -Bundle -Test
```

`-Bundle` 从 [RustDesk 1.5.5 官方发行页](https://github.com/rustdesk/rustdesk/releases/tag/1.5.5) 获取 Windows x64 便携程序，使用本地缓存前同样检查 SHA-256 和发布者签名。按照上游打包格式解出原始文件，核验整套运行文件的指纹。启动前会再次核验，文件缺少或被改动时仍可使用配置功能。LumaPier 启动器本身为本地编译，未附发布者签名。

`-Test` 在独立目录验证编解码、导入导出、表单选择、启动参数及错误处理。省略 `-Bundle` 可以离线构建 LumaPier。构建缓存位于 `target/lumapierBuild`，使用目录为 `target/lumapierWindows`。

需要分发时运行以下命令。它包含原版校验和测试，仅将 `LumaPier.exe`、`runtime`、`README.md`、`LICENCE` 放入压缩包，并重新核对文件清单。构建目录会生成 `LumaPier-Windows-x64.zip` 与 `LumaPier-Windows-x64.zip.sha256`。不要直接分享含有私有配置的使用目录。

```powershell
pwsh -NoProfile -File .\tools\lumapier-windows\build.ps1 -Package
```

参照 [1.5.5 便携打包代码](https://github.com/rustdesk/rustdesk/blob/1.5.5/libs/portable/src/bin_reader.rs)、[上游配置导入导出](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/common.dart) 和 [RustDesk 自建服务器配置说明](https://rustdesk.com/docs/en/self-host/client-configuration/)。

## 六、验证边界

在 Windows 11 x64 上核对了官方便携程序的签名和 SHA-256，验证了 104 个解包文件的指纹以及额外文件拒绝行为。LumaPier 窗口可以读取本机配置并通过「检测 API」取得真实健康结果。使用隔离的空白配置验证了原版 `--version` 及 `--no-server` 窗口启动与正常退出。

在独立测试后台使用一次性普通账户，通过原版 1.5.5 窗口完成登录。在后台加入合成联系人后，点击原版地址簿的刷新图标，界面显示了对应别名。在「可访问的设备」中刷新并选中测试分组，界面显示了正确的测试设备别名和主机名。随后从「设置 › 账户」登出，界面恢复为登录按钮。以上结果未覆盖本机作为被控端的注册、两台设备之间的远控、文件传输或中继链路。
