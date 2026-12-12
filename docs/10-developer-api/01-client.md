# 客户端接入约定

> **状态** — CURRENT · Windows 工具与 RustDesk 1.5.5<br>
> **对应代码** — [Profile.cs](../../tools/lumapier-windows/Profile.cs)、[Client.cs](../../tools/lumapier-windows/Client.cs)、[ApiHealth.cs](../../tools/lumapier-windows/ApiHealth.cs)<br>
> **维护提示** — 配置字段、路径、权限、健康响应或原版客户端版本变化时复测。<br>
> **最后验证** — 2026-12-12

## 一、配置输入与输出

| 字段 | 约束与用途 |
|---|---|
| `host` | 必填。ID 服务器主机名、IPv4 或带方括号的 IPv6，可附端口 |
| `relay` | 允许省略或留空。写入标准配置串，指定中继需在原版内导入 |
| `api` | 导出时允许为空，检测、管理台和直接启动时必填。仅接受 HTTP 或 HTTPS 根地址，可带端口及一个结尾斜杠 |
| `key` | 必填。标准 Base64 公钥，解码后 32 字节。仅填服务器公钥，请勿提供私钥或密码 |

工具读取 UTF-8 JSON 对象或原版配置串。文件上限为 8 KiB，字段值必须是字符串，不接受重复字段。端口范围为 1 至 65535。API 地址不得带用户信息、查询参数、路径或片段。原版可能移除 HTTPS 上的 `21114` 端口，工具因此会拒绝使用该组合直接启动。

导出遵循 [ServerConfig.encode](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/common.dart) 的字段顺序。紧凑 JSON 按 `host`、`relay`、`api`、`key` 排列，转换成带填充的 Base64URL 后反转字符顺序。该编码可以还原。导出文件不覆盖已有文件，复制操作会替换剪贴板内容。

## 二、启动器访问管理服务

| 入口 | 用户动作 | 行为和失败反馈 |
|---|---|---|
| `GET /health` | 点击「检测 API」 | 对当前 API 根地址执行一次无身份请求，不发送 Cookie、配置内容或系统凭据，不跟随跳转，不使用系统代理。请求超时设为 5 秒，响应缓冲上限 8 KiB |
| `/_admin/` | 点击「打开管理台」并确认 | 使用默认浏览器打开同源管理入口。用户在浏览器内独立登录，启动器不代为登录 |

只有 HTTP 200 且 JSON 的 `status` 和 `database.status` 均为字符串 `ok` 才显示正常。超时、不可达、状态异常或响应不符合约定时，界面提示用户检查地址、转发与服务。旧服务未提供此入口时仍可使用配置功能。

## 三、原版客户端的联调范围

下表列出隔离测试中观察到的路由。它们由原版客户端发起，具体请求与响应以 [1.5.5 用户模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/user_model.dart)、[地址簿模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/ab_model.dart)、[分组模型](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/models/group_model.dart)和[服务端契约](https://github.com/xjfyt/lumapier-server)为准。

| 用户操作 | 路由 | 验收结果 |
|---|---|---|
| 用普通测试账户登录 | `GET /api/login-options`、`POST /api/login` | 200，原版进入地址簿 |
| 刷新地址簿 | `POST /api/ab/personal`、`/api/ab/settings`、`/api/ab/shared/profiles`、`/api/ab/peers`、`/api/ab/tags/{book}` | 200，界面显示后台新建的合成联系人别名 |
| 查看可访问设备 | `GET /api/device-group/accessible`、`/api/users`、`/api/peers` | 服务端修正普通用户分组查询后，三项均为 200。选中分组可看到对应设备别名和主机名 |
| 登出 | `POST /api/logout` | 200，原版恢复登录按钮 |

分组查询只传 `current` 和 `pageSize`，不依赖 `accessible` 查询字段。普通账户的可见范围由服务端授权决定。上述记录只证明本次隔离联调的行为。

[返回文档中心](../README.md)
