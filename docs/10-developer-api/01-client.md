# 客户端接入约定

> **状态** — CURRENT · 原生客户端、Windows 工具与 RustDesk 1.5.5 接入约定<br>
> **对应代码** — [桌面账号](../../desktop-gpui/src/account.rs)、[桌面通道](../../desktop-gpui/src/account/socket.rs)、[原生首次接入](../../src/public_profile.rs)、[构建校验](../../src/public_profile/format.rs)、[Profile.cs](../../tools/lumapier-windows/Profile.cs)、[Client.cs](../../tools/lumapier-windows/Client.cs)、[ApiHealth.cs](../../tools/lumapier-windows/ApiHealth.cs)<br>
> **维护提示** — 配置字段、路径、权限、健康响应或原版客户端版本变化时复测。<br>
> **最后验证** — 2026-12-22（v0.1.2 发行附件、v0.1.3 首轮源码与本地改动核对，历史验收按原日期）

## 一、配置输入与输出

下表适用于 Windows 接入工具。移动端和历史桌面的构建预设见第五节，独立桌面工作区见第六节。

| 字段 | 约束与用途 |
|---|---|
| `host` | 必填。ID 服务器主机名、IPv4 或带方括号的 IPv6，可附端口 |
| `relay` | 允许省略或留空。写入标准配置串，指定中继需在原版内导入 |
| `api` | 导出时允许为空，检测、网页连接、管理台和直接启动时必填。仅接受 HTTP 或 HTTPS 根地址，可带端口及一个结尾斜杠 |
| `key` | 必填。标准 Base64 公钥，解码后 32 字节。仅填服务器公钥，请勿提供私钥或密码 |

工具读取 UTF-8 JSON 对象或原版配置串。文件上限为 8 KiB，字段值必须是字符串，不接受重复字段。端口范围为 1 至 65535。API 地址不得带用户信息、查询参数、路径或片段。原版可能移除 HTTPS 上的 `21114` 端口，工具因此会拒绝使用该组合直接启动。

导出遵循 [ServerConfig.encode](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/common.dart) 的字段顺序。紧凑 JSON 按 `host`、`relay`、`api`、`key` 排列，转换成带填充的 Base64URL 后反转字符顺序。该编码可以还原。导出文件不覆盖已有文件，复制操作会替换剪贴板内容。

## 二、启动器访问管理服务

| 入口 | 用户动作 | 行为和失败反馈 |
|---|---|---|
| `GET /api/client-health` | 点击「检测 API」 | 匿名请求当前 API 根地址，仅在 HTTP 404 时允许同源回退一次到 `GET /health`。不发送 Cookie、配置内容或系统凭据，不跟随跳转，不使用系统代理。两次请求共用 5 秒和累计 8 KiB 正文上限 |
| `/webclient/` | 点击「网页连接」并确认 | 仅使用 HTTPS 或本机回环地址。交给默认浏览器打开同源网页客户端，用户在网页中独立登录。需要服务端提供网页和相应 WebSocket 转发 |
| `/_admin/` | 点击「打开管理台」并确认 | 使用默认浏览器打开同源管理入口。用户在浏览器内独立登录，启动器不代为登录 |

网页连接和管理台均先显示目标地址，取消后不打开浏览器。只向浏览器传递由 API 根地址构造的固定入口，不附带服务器配置串、账户、令牌或设备标识。浏览器可按自身设置使用已有登录状态。网页连接不会启动原版程序或注册本机。

### 1、健康响应

LumaPierServer 的新接口只返回服务与数据库状态，反向代理可继续隐藏含版本、提交和运行时间的 `/health`。返回 404 的旧服务若也屏蔽了 `/health`，请从服务器本机复查。只有 HTTP 200 且 JSON 对象中的 `status` 和 `database.status` 均为字符串 `ok` 才显示正常。`database` 和这两个状态字段在各自层级必须唯一。其余字段不参与判断。最小成功响应为 `{"status":"ok","database":{"status":"ok"}}`。

[管理服务](https://github.com/xjfyt/LumaPierServer/blob/main/crates/server/src/http/observability.rs)的数据库检查失败时可返回 HTTP 503。启动器按 HTTP 状态提示检查服务和数据库，不直接显示错误正文。重定向、请求超时、连接失败、响应过大以及状态缺失或异常都不能算作成功。健康入口不可用时仍可管理配置。

### 2、诊断输出

「查看诊断」使用刚才的检测结果，不增加请求。点击「复制诊断」或「另存为 TXT」才会输出窗口内的同一份文本。报告只含本机启动器版本、Windows 位数、检测结束时间（UTC）、服务状态、HTTP 状态码、耗时和预设的失败类型与建议。输入错误时显示未发送请求和未测量。

启动器版本取自[程序集声明](../../tools/lumapier-windows/Window.cs)的前三段。当前显示 `0.1.0`。发行标签 `v0.1.0-beta.9`、RustDesk 版本和远端服务版本不参与这个字段的计算。

报告不包含配置内容、文件路径、服务端返回的版本或原始字段、异常文本、密钥、账户或会话。编辑表单或切换配置会清空报告，未结束的旧请求不会更新新配置的结果。毫秒数包括本次请求建立与响应读取时间，不测量桌面会话延迟。

## 三、原版客户端的联调范围

下表列出隔离测试中观察到的路由。它们由原版客户端发起，具体请求与响应以 [1.5.5 用户模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/user_model.dart)、[地址簿模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/ab_model.dart)、[分组模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/group_model.dart)和[服务端契约](https://github.com/xjfyt/LumaPierServer)为准。

| 用户操作 | 路由 | 验收结果 |
|---|---|---|
| 用普通测试账户登录 | `GET /api/login-options`、`POST /api/login` | 200，原版进入地址簿 |
| 刷新地址簿 | `POST /api/ab/personal`、`/api/ab/settings`、`/api/ab/shared/profiles`、`/api/ab/peers`、`/api/ab/tags/{book}` | 200，界面显示后台新建的合成联系人别名 |
| 查看可访问设备 | `GET /api/device-group/accessible`、`/api/users`、`/api/peers` | 服务端修正普通用户分组查询后，三项均为 200。选中分组可看到对应设备别名和主机名 |
| 登出 | `POST /api/logout` | 200，原版恢复登录按钮 |

分组查询只传 `current` 和 `pageSize`，不依赖 `accessible` 查询字段。普通账户的可见范围由服务端授权决定。上述记录只证明本次隔离联调的行为。

## 四、历史桌面与移动端的心跳和连接审计

非 iOS 自编端约每 3 秒检查一次活跃连接，最后一个连接消失后在下一轮省略 `conns`，通知服务端清空。清空请求失败下一轮重试，持续失败时空闲重试间隔回到 15 秒。空闲设置支持 15 至 300 秒。成功响应的 `max_idle_seconds` 在此区间内时取两者较小值，切换心跳地址会重新协商。旧服务端缺字段时沿用本地设置。

被控端为每次连接生成独立 UUID，建立、补报对端和关闭发到 `/api/audit/conn` 时共用 `audit_instance`。重试仍使用当前事件的 nonce。旧端不带该字段时，同号且同会话标识的重连可能无法与迟到上报区分。详见[服务端接口说明](https://github.com/xjfyt/LumaPierServer/blob/main/docs/10-developer-api/01-contract.md)。

## 五、移动端和历史桌面的首次接入

[多平台源码构建](../../.github/workflows/lumapier-source.yml)读取同名仓库变量 `LUMAPIER_PUBLIC_PROFILE`。本地编译时可在启动 Cargo 前设置这个环境变量。省略或留空时保留通用构建。变量内容会进入安装包，也可能显示在构建日志中，只能使用允许公开的接入信息。

变量为 JSON 对象，四个字段都必须提供且仅能出现一次。`host` 和 `relay` 是带端口的主机名、IPv4 或方括号包围的 IPv6 地址，`api` 是 HTTPS 根地址，`key` 是标准 Base64 编码的 32 字节服务器公钥。禁止填写私钥、账号、密码、访问令牌或完整的服务端配置。字段缺失、多余或格式错误会使构建失败。

桌面端和移动端在新配置目录首次启动时一次写入四项网络设置。用户可在网络设置中更换服务器或清空配置。保留配置目录升级、重新安装或重启时，已有身份文件、网络配置或本地账户设置都会阻止再次预填。定制文件、Windows 文件名携带的配置和手动导入优先。预设仅指定服务地址和公钥，登录和远程授权仍需单独完成。

## 六、桌面版设备注册与会话

[公开版 v0.1.2](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.2)支持协议 v2 和同账号单文件传输。[v0.1.3 首轮源码](https://github.com/xjfyt/LumaPier/commit/2330074afd9375ab614f1b64e0df3632f702e289)已推送，尚未公开发行。画质偏好、原屏尺寸元数据、新的自适应策略及发送队列均来自这次提交。第八节是另行开发、尚未推送的内容。该版本将分辨率与画质分开处理，切换分辨率保留当前自适应状态。

[桌面工作区](../../desktop-gpui/src/main.rs)从构建变量 `LUMAPIER_PUBLIC_PROFILE` 的 JSON 对象中仅读取 `api`，值为可信的 HTTPS 根地址。未提供预设时，在「设置 → 网络」保存站点。此工作区使用 LumaPierServer 分配的设备编号，无需填写原版 ID 服务器、密钥或中继设置。

| 客户端操作 | 路由 | 用途 |
| --- | --- | --- |
| 保持登录 | `POST /api/desktop/remember` | Windows 和 macOS 启用保持登录时，在完成原生登录后、注册设备前用当前 Bearer 令牌提交 `{}`。成功返回 `code=0` 和新的 `access_token`，原令牌立即失效，登录记录编号不变 |
| 登录后注册 | `POST /api/desktop/register` | 请求体为 `{}`。服务端根据原生登录的账号与本站安装标识分配 10 位数字字符串 `id`。保留原配置可重复注册 |
| 同步设备 | `GET /api/desktop/devices` | `data` 只含本人设备，包含本机。客户端核对 `local_id` 与注册结果，排除本机和重复编号 |
| 保存备注或收藏 | `POST /api/desktop/preference` | 提交设备 `id`、`expected_version` 和 `alias` 或 `favorite`。版本冲突后先刷新 |
| 保持在线与远程协助 | `GET /api/desktop/live` | 同站点 WSS 升级，用于授权、在线检查、直连协商和中转。观看模式禁用键鼠控制 |

[安装标识](../../desktop-gpui/src/account/identity.rs)按站点在当前系统用户目录保存随机 UUID。它与设备 ID、电脑名和登录凭据分别使用。不要跨电脑复制该配置。注册、目录、偏好和 WSS 握手都使用当前有效令牌的授权请求头，禁止把凭据放进 URL 或记录完整请求头。

Windows 和 macOS 默认通过[系统凭据库](../../desktop-gpui/src/account/remembered.rs)保存登录会话。启动后核对站点和安装标识，使用 `GET /api/user/info` 核对账号，再恢复桌面登记。配置目录中的安装标识不能恢复登录。恢复已有登录时不会再次兑换令牌。

通过密码或直接选择 OIDC 提供商完成原生登录并按要求通过二步验证后，可续期的会话可以换取桌面专用令牌。每次签发或续期后有效 30 天，使用时自动续期。该会话仅可核验本人信息、退出登录、管理本人的桌面登录和使用桌面设备接口，不能访问管理台或再次兑换。管理台确认的 Web SSO 仍受来源会话时限约束。

旧站点不支持兑换或当前登录不具备兑换资格时，客户端仅在明确收到 HTTP 404、405 或 403 后沿用原会话和原到期时间。若网络中断导致兑换结果不明，请重新登录。关闭「保持登录」清除本地保存的登录信息，登录后再打开需等下次完整登录才申请续期。

反向代理需向上游转发授权请求头、`X-LumaPier-Desktop: 2` 和 `X-LumaPier-Catalog: 1`，允许 `/api/desktop/live` 的 WebSocket 升级和长连接。登录服务检测成功只能说明 HTTP 接口可达。在线状态和会话路由在服务端进程内维护，应将所有桌面请求送至同一实例。服务端重启会断开活动会话，恢复在线后需重新发起。

被控端依据站点返回的账号关系决定是否弹出确认。两端声明支持协议 v2，且服务端在接受后的 `started` 返回 `v=2`，才启用 `profile` 画面参数和 `probe`、`echo` 往返测量。与 v0.1.1 混用时继续走原有 WSS 中转。协商要求两端均为 v0.1.2 或更高版本且服务端支持桌面协议 v2。旧被控端的传输尺寸限制为 1600 × 1000，16:9 主屏最大 1600 × 900。

**v0.1.3 首轮源码中的画质偏好**　主控收到匹配当前会话的 `started` 后，按站点、账号、目标设备 ID 和可用的目录记录编号读取[本机偏好](../../desktop-gpui/src/live/preferences.rs)。只保存 `height`、`quality`、`fps` 和 `auto`。仅 v2 会话会向对方发送画质更新。旧协议的「预设下次画质」打开独立子面板，只写本机配置。手动选择分辨率会设置 `auto=false`，点选当前档位也同样处理。快捷项「1080p 清晰」设置 `height=1080`、`quality=85`、`fps=30`、`auto=false`。观看模式可以调画质，暂停或恢复本机键鼠转发不能提升会话权限。

**画面尺寸**　v0.1.3 源码构建的被控端在 [JPEG APP15 段](../../desktop-gpui/src/live/dimensions.rs)附带原屏像素尺寸。主控只将该信息用于显示。实际接收尺寸取自解码画面。来自旧被控端的画面缺少原屏尺寸时，仅显示实收尺寸。元数据随 JPEG 一起传输，无需向已经支持 v2 的服务端增加接口。两端均运行该构建时可同时核对原屏与实收。原「2K」档显示为 1440p，协议仍发送 `height=1440`。

**编码策略**　[被控端编码器](../../desktop-gpui/src/live/host/encoder.rs)以源主屏像素为限，保持比例且不放大。v0.1.2 在持续积压时可降低传输尺寸。v0.1.3 首轮源码在所有档位只自动调整帧率和 JPEG 质量。单帧 JPEG 另受 1 MiB 限制，手动模式同样适用。降低编码质量后仍超限的画面会继续等比缩小。

仅同账号的 v2 会话可通过 `lan` 交换临时公钥证书和候选地址。[局域网传输](../../desktop-gpui/src/live/lan.rs)只尝试当前私有 IPv4 子网内对端公布的地址，使用会话证书双向认证的 QUIC。失败时用 `relay` 通知对方切回 WSS，不能绕过站点授权。经服务器中转的内容对服务器可见。部署与数据库变更见 [LumaPierServer](https://github.com/xjfyt/LumaPierServer)。

## 七、同账号设备工具

服务端对支持工具的 v2 客户端返回 `ready.tools=true`。客户端据此显示可用状态，目标能力、账号归属和占用情况由服务端再次校验。工具消息经 `/api/desktop/live` 发送。服务端未声明工具能力或目标仍使用 v0.1.1 时，请先升级。

| 操作 | 请求与处理 |
| --- | --- |
| [快速启动](../../desktop-gpui/src/live/desktop_tools.rs) | 主控点击已分享的快捷项，建立同账号控制会话，首帧到达后发送一次 `app`。字段 `app` 为目标电脑分配的应用标识。目标端检查授权并重新匹配本机应用，返回 `app_result`。观看模式和旧版不能调用 |
| [单文件传输](../../desktop-gpui/src/transfer.rs) | 从空闲设备发 `file_offer`，携带目标 `id`、基础文件名 `name`、字节数 `size` 和小写十六进制 `sha256`。收到 `file_waiting` 后等待目标主动选择新路径并发 `file_accept`。双方收到 `file_started` 后开始逐块传输 |
| [电源请求](../../desktop-gpui/src/power.rs) | 从空闲设备发 `power_request`，携带目标 `id` 和 `action`（`restart` 或 `shutdown`）。目标收到 `power_offer` 后手动批准，回送 `power_result`。收到 `power_ended` 且原因为 `completed` 才尝试打开系统窗口。此结果不能用来判断电脑是否已经重启或关机 |

### 1、应用分享和启动

`ready.tools` 只声明桌面工具。应用目录还需要双方声明版本头 `X-LumaPier-Catalog: 1` 且站点在 `ready` 中返回 `catalog=true`。缺少目录能力时保留基本桌面连接，不发送旧版固定应用名。

1. 两端空闲时，主控发 `catalog_request`，携带目标设备 `peer` 和本次请求编号 `rid`。目标收到 `catalog_offer`，其中 `peer` 是请求设备。请求端可以用 `catalog_cancel` 和 `rid` 取消。
2. [目标端](../../desktop-gpui/src/catalog.rs)首次通过[应用分享确认](../../desktop-gpui/src/catalog_consent.rs)按站点、账号和请求设备保存用户勾选的应用。再次请求时只返回仍获许可的应用。`catalog_result` 携带 `rid` 和最多 48 项的 `apps`。每项仅含 `id`、`name` 和 `icon`。应用标识和请求编号均为 32 个小写十六进制字符。拒绝、取消或超时由 `catalog_error` 结束。
3. 请求端将快捷项与排序保存在本机，移除快捷项不会撤销目标端授权。目标端可从安全设置清除当前站点和账号在此电脑上对所有请求设备的授权。再次点击旧快捷项时，目标端按请求设备核验授权和本机目标，拒绝未授权的标识。`app_result.ok` 仅表示是否将打开请求交给操作系统。

[Windows](../../desktop-gpui/src/known_apps/windows.rs) 与 [macOS](../../desktop-gpui/src/known_apps/macos.rs) 分别在目标端查找本地应用，应用路径、快捷方式及启动参数只在目标端处理。应用目录由服务端经 WSS 转发，服务端可以看到分享的名称和图标。目录请求和应用启动分属两次操作，获得目录不授予控制权。

### 2、文件和电源

文件和电源请求使用独立任务编号，双方不能同时处于远控或其他任务中。使用 `file_end`、`power_end` 取消或拒绝。中断的单项请求无法续传。

**v0.1.3 源码中的发送队列**　[发送队列](../../desktop-gpui/src/transfer/queue.rs)由主控本机维护，同账号一次选 1 至 32 个非空普通文件。发送端按顺序读取当前文件、核对文件是否变化并计算摘要。逐项复用单文件协议，每个文件各自发出 `file_offer`、取得任务编号、由接收者单独确认路径。兼容已有的单文件接收端，不支持文件协议的旧端仍需升级。

后续发送遵守站点邀请间隔。拒绝、忙、超时或单项失败均会暂停，包括最后一项。「重试此文件」要求重新选择单个同名文件，核对名字、大小和接收设备后点「确认重试」。发送端重新读取文件、计算摘要并从头发起新邀请。确认前可取消重试并回到暂停状态。「发送剩余文件」跳过失败项，不会重新发送失败文件。跳过当前项、停止剩余队列和网络断开都不会删除已经保存的文件。队列不跨连接恢复。

[文件块](../../desktop-gpui/src/transfer/wire.rs)以 `LPF1`、36 字节 UUID 文本和大端 `u64` 起始偏移开头。文件为 1 字节至 64 MiB，文件名最多 240 个 UTF-8 字节。每块最多 64 KiB，仅通过 WSS 中转，收到累计字节数 `file_ack.offset` 后才发送下一块。末块由[接收端](../../desktop-gpui/src/transfer/storage.rs)核对 SHA-256，在目标目录准备临时文件，以硬链接创建尚不存在的最终文件后再确认。若文件已保存但最终确认未送达，应先在接收端检查。原生桌面文件请求与旧协议文件管理独立。

## 八、本地开发中的路由与区域编码

### 1、选择连接路径

[地址选择](../../desktop-gpui/src/live/lan/candidates.rs)结合系统到对端的路由、网卡类型和子网去重排序，最多公布四个候选地址。同账号会话优先尝试对端公布的同一私有 IPv4 子网地址，经协商还可尝试 Tailscale。多条路径[并发握手](../../desktop-gpui/src/live/lan/race.rs)，最终使用一条经双向认证的 QUIC 连接。

[路由层](../../desktop-gpui/src/live/transport/route.rs)在协商期间暂缓发送画面，保持 WSS 可处理信令。直连失败或中断时切回 WSS，控制中心提示原因。WSS 授权通道中断时停止会话。跨账号协助仍使用服务器中转。

双方均使用 v2 且声明 `X-LumaPier-Tailnet: 1` 时，同账号会话可收到 `started.tailnet=true`。本机识别 Tailscale 接口后，为其保留一个候选位置。仅支持 100.64.0.0/10 中的设备地址，排除保留地址、重复地址和本机地址。允许 /32。通用 utun 接口还须有相应的 Tailscale IPv6 地址。候选配对前校验系统路由选用的源地址。QUIC 走 Tailscale 时保持 1200 字节载荷，较大的包按大小延长传输期限。路径标签只表示应用层连接方式，无法确认 Tailscale 是否正在使用 DERP。

会话路径与画质能力分别协商。完整 JPEG、单矩形更新和多区域更新均可经直连或中转传输。

### 2、区域编码与带宽协商

原屏尺寸可以随完整 JPEG 传递。区域更新和手动带宽另需配套的 LumaPierServer。[双方连接](../../desktop-gpui/src/account/socket.rs) `/api/desktop/live` 时声明能力，代理应原样透传每个版本头一次。最终按接受连接后 `started` 的返回值启用功能。表中每一行都需要满足前一行的条件。

| 双方声明 | 服务端确认 | 本次可用能力 |
| --- | --- | --- |
| `X-LumaPier-Desktop: 2` | `v=2` | 完整 JPEG，可用基本画质设置，不发底图确认 |
| 另有 `X-LumaPier-Regions: 1` | 另有 `regions=true` | 增加底图确认和单矩形更新 |
| 再有 `X-LumaPier-Atlas: 1` | 再有 `atlas=true` | 增加多区域更新、垂直滚动复用和手动视频带宽目标 |

若任一端或服务端只支持上一层能力，继续使用已确认的功能。仅支持单矩形时，两个相距较远的变化点可能仍需发送整幅画面。协商结果不改变观看或控制权限。

**独立视频协商**　双方 v2 客户端都声明 `X-LumaPier-AVC: 1`，且服务端返回 `started.avc=true` 时才允许 H.264。与上表的区域能力独立，不改变观看和控制授权。同账号局域网、Tailscale 及站点中转可复用同一格式。跨账号仍由站点中转。

- [视频封装](../../desktop-gpui/src/live/avc.rs)在 36 字节会话编号后依次写入 `LPH1`、非零序号（大端 `u32`）、帧类型（`u8`，1 为 IDR、0 为预测帧）、传输宽高和原屏宽高（四个大端 `u16`）、一帧 Annex B。除会话编号外共用 1 MiB 上限。桌面编解码仅接受 64×64 到 3840×2160 的偶数宽高。解码端核对实际布局与传输尺寸。
- [连续变化判定](../../desktop-gpui/src/live/avc/motion.rs)连续两次观察到滚动补丁或至少 12 KiB 的 JPEG 消息后，在下一张符合条件的画面启动硬编。初始化不阻塞 JPEG。编码目标受用户画质和可用预算限制，避免轻微预算波动导致频繁重建。帧间预测与 JPEG 底图独立，确认静止后回到 JPEG。
- [接收队列](../../desktop-gpui/src/live/transport/route.rs)最多缓存四张已协商视频画面。允许合并编码前的原始画面或丢弃解码后的过渡画面，预测帧须按序解码。主控遇到缺帧、队列溢出或解码失败，通过 WSS 发送一次 `{"type":"avc_stop","sid":"…"}`。被控端停止本会话的视频编码并请求补画。服务端忽略停用后迟到的视频，保留 JPEG 和控制消息。
- Windows 通过 [Media Foundation 硬件编码](../../desktop-gpui/src/live/avc/encode.cpp)与[系统解码](../../desktop-gpui/src/live/avc/decode.cpp)处理 NV12。macOS 的 [VideoToolbox 实现](../../desktop-gpui/src/live/avc/video.m)受 `macos-avc` 编译开关控制。已知验证范围见[开发记录](../08-progress/04-current.md)。

### 3、完整底图和局部更新

| 消息 | 字段与处理 |
| --- | --- |
| 完整底图 | [JPEG APP15](../../desktop-gpui/src/live/dimensions.rs) 内携带 `LPK1`、原屏宽高（各 `u16`）和非零底图编号（`u32`） |
| 底图确认 | 主控解码底图后通过 WSS 发送 `frame_ack`，携带会话编号 `sid` 和底图编号 `base`。观看模式也可确认。直连时仍通过 WSS 确认 |
| 单矩形 | 36 字节会话编号后依次为 `LPR1`、底图编号（`u32`）、`x`、`y`、宽、高（各 `u16`）及矩形 JPEG |
| 多区域 | 36 字节会话编号后依次为 `LPA1`、底图编号（`u32`）、拼图宽高（各 `u16`）、矩形数（`u8`）、矩形表和一张拼图 JPEG |
| 垂直滚动 | 会话编号后依次为 `LPS1`、底图编号、复制区域（六个 `u16`），随后沿用多区域消息的拼图宽高、矩形数、矩形表和拼图 JPEG |

以上二进制整数均为大端序。`LPA1` 含 2 至 32 个矩形，`LPS1` 含 1 至 32 个补画矩形。每项由六个 `u16` 组成，依次为底图上的目标位置 `x`、`y`，矩形宽、高，以及拼图中的来源位置 `sx`、`sy`。每个矩形须同时落在两幅图内，矩形面积之和不能超过拼图面积。拼图最大 3840 × 2160。除去会话编号，局部消息头、矩形表和 JPEG 共用 1 MiB 上限。

[编码端](../../desktop-gpui/src/live/host/encoder/updates.rs)仅相对已确认的完整底图计算[变化范围](../../desktop-gpui/src/live/host/encoder/regions.rs)。相距较远的变化可按 16 像素网格合并，排进[同一张拼图](../../desktop-gpui/src/live/host/encoder/atlas.rs)。拼图不划算或放不下时，尝试单矩形或改发完整画面。底图未确认、已满 8 秒、尺寸或质量不符时也发送完整画面。

[滚动检测](../../desktop-gpui/src/live/host/encoder/scroll.rs)只在大块画面变化时尝试寻找相同内容的垂直位移。复制区域依次给出目标坐标、宽高和来源坐标。两处都须在同一张已确认底图内，横坐标相同、纵坐标不同。发送端逐行核对移动后的画面并打包差异。接收端先从不可变底图复制，再覆盖补画矩形。检测不到可靠位移或拼图成本过高时，沿用单矩形或整帧。

[解码端](../../desktop-gpui/src/live/transport/regions.rs)核对底图编号、矩形边界和 JPEG 实际尺寸。拼图只解码一次，逐块复制到完整底图的副本上。每次更新都独立于上一次局部更新，丢弃较旧的局部帧不影响后续还原。

实时信息里的「局部帧占比」按最近一次收到画面的采样区间计算，分子是收到的 `LPR1`、`LPA1` 和 `LPS1` 消息总数，分母是收到的全部画面帧数。离线样本及跨机复验范围见[测试记录](../08-progress/04-current.md)。

### 4、视频带宽与自适应

[主控](../../desktop-gpui/src/live.rs)按设备保存的画质配置新增 `mbps`。旧配置缺少该字段时使用自动带宽。`profile.mbps` 取 1 至 100 的整数，单位为 Mbit/s。自动档为 0，发送时省略。只有 `atlas=true` 时才发送非零值。未协商却发送非零值或填写超范围值时，服务端不转发整条配置。旧端仍可接收支持的分辨率、帧率、画质和自适应设置。

[采集调度](../../desktop-gpui/src/live/host/rate.rs)按已入队视频消息的字节数计算下一次采集时间。自动带宽时，普通局域网不额外限速。Tailscale 和服务器中转根据画面尺寸与帧率估算 1.5 至 16 Mbit/s 的初始目标，并限制单次等待时长。手动带宽对三种路径都生效。大帧之后允许一次较快的更新，后续大帧再分摊等待。短时间实收码率可能高于目标，网络头、信令和文件流量不计入该目标。

`auto` 控制画质自适应，与 `mbps` 分开。持续积压时可降帧率和 JPEG 质量，连续大帧还可触发额外的质量下调。静止后可请求一次清晰补帧。关闭自适应不会取消带宽调度，也不会解除单帧上限。分辨率档位约束传输尺寸，不改变对方的系统分辨率。

双方均使用 v2 且声明 `X-LumaPier-Feedback: 1` 时，会话可收到 `started.feedback=true`。主控在 Tailscale 或服务器中转路径上约每秒通过 WSS 发送一次 `feedback`。消息携带会话编号 `sid`、视频接收码率 `kbps`、采样周期内的收到帧数 `received`、完成解码帧数 `decoded` 和最近一次解码用时 `decode_ms`。四项指标上限依次为 1000000、240、240、5000。两类帧计数可跨采样边界，彼此不作大小限制。仅主控可发，服务端每秒最多接受三条。未协商时沿用原估算。

[反馈调度](../../desktop-gpui/src/live/host/rate/feedback.rs)只影响自动带宽。连续有效窗口才会改变目标，三秒未收到反馈或切换路径时重新估计。上一轮底图仍对应最新采集帧且已经确认时，静止刷新间隔由 4 秒延至 45 秒。图像变化仍按采集节奏更新，单独的质量修复、队列丢帧重试和切换路径无需等到定时刷新。

[返回文档中心](../README.md)
