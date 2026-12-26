# 客户端本轮变更和回归范围

> **状态** — CURRENT · 现行预发行版核对表<br>
> **对应代码** — 对照客户端基线 [41fb7b97](https://github.com/xjfyt/LumaPier/commit/41fb7b97178c0d233849f3e8679b048f061f1ced)<br>
> **维护提示** — 更换构建来源、平台、工具版本、预设或打包流程时逐项复核。<br>
> **最后验证** — 2026-12-26（Windows 桌面开发版，原有交付路径保留历史记录）

## 一、已有运行路径

| 既有文件 | 用户会遇到的变化与必要性 |
| --- | --- |
| `tools/lumapier-windows/Profile.cs` | 浏览器接入需要独立构造网页根地址。仅允许 HTTPS 或本机回环的明文入口，沿用配置导入和服务器字段。 |
| `tools/lumapier-windows/ApiHealth.cs` | 将健康检查结果转换成可核对的脱敏报告。只保留结果、版本、HTTP 状态和耗时等有限信息。处理无效响应、连接失败和超时，避免把站点内容和配置放进报告。 |
| `tools/lumapier-windows/Window.xaml`、`tools/lumapier-windows/Window.cs` | 在管理台入口旁增加网页连接，提供诊断预览、主动复制和另存。切换配置后需重新检测。启动主控后解释「未就绪」，注册本机仍需主动勾选和确认。 |
| `tools/lumapier-windows/Tests.cs` | 覆盖正常与异常地址、网页入口、健康状态、脱敏和输出文件行为。原版包仍须通过 104 个运行文件的检查。 |

原生 Rust 端、Flutter 界面、FFI、上游子模块版本和会话传输路径未修改。带启动器的 Windows 包沿用官方 x64 运行程序，多平台源码包保留上游应用标识。两种 Windows 包的下载方式及签名范围见[选包指南](../02-getting-started/01-download.md)。

## 二、构建和交付

| 既有文件 | 发生变化的构建路径 |
| --- | --- |
| `.github/workflows/lumapier-windows.yml` | 为分发带启动器的便携包，在主分支运行打包、解压、摘要和原始运行文件复验。PR 保留离线检查。制品名增加 Launcher，避免和同架构源码包混淆。 |
| `.github/workflows/third-party-RustDeskTempTopMostWindow.yml` | Windows 原生构建调用同一可复用流程。使用调用方显式传入的架构和工具链，缺失 DLL 时失败，并限定中间制品保留期。 |
| `.gitignore` | 原仓忽略所有 PNG。仅为两张经检查的启动器和诊断示例图增加例外。 |
| `tools/check-docs.ps1` | 将首页、开发约定、拉取请求模板、中文上游入口、三级标题和图片索引纳入严格校验，防止新入口断链或编号重置错误。 |

新增工作流将[源码编译](../../.github/workflows/lumapier-source.yml)、[独立验收](../../.github/workflows/lumapier-verify.yml)与预发行版分开。平台检查和版本边界见[构建手册](../06-build/02-source.md)。常规测试不会为上游代码签名或替换用户已有客户端。

## 三、说明与规则

| 既有文件 | 必要性 |
| --- | --- |
| `AGENTS.md`、`docs/00-doc-rules.md`、`.github/pull_request_template.md` | 统一光渡开发约定、贡献模板和手册的中文章节编号。写明主分支编译、独立验收和主动发布的不同触发条件。 |
| `README.md`、`docs/README.md`、`docs/README-ZH.md`、`tools/lumapier-windows/README.md` | 首页、索引、中文指南和分发包需要统一选包、接入、主控模式和故障判断。 |
| `docs/06-build/01-windows.md`、`docs/10-developer-api/01-client.md`、`docs/11-hosts/01-windows/01-overview.md` | 说明基础包来源、健康检查、网页入口与已验证平台，区分单机界面与实际远控。 |
| `docs/07-inspired/projects/rustdesk.md`、`docs/07-inspired/projects/crossdesk.md` | 保留来源，说明上游二进制与光渡独立实现的本地诊断范围。 |
| `docs/CONTRIBUTING-ZH.md`、`docs/CODE_OF_CONDUCT-ZH.md`、`docs/SECURITY.md` | 中文入口标清适用项目，避免把光渡反馈误投给 RustDesk 上游。其他语言原始译文保留。 |
| `docs/08-progress/01-changelog.md` | 分开登记本地结果、各平台托管验收、附件来源和未覆盖场景。 |

## 四、桌面控制中心与带宽

| 已有路径 | 用户体验和回归范围 |
| --- | --- |
| `desktop-gpui/src/live/screen*`、`resident.rs` | 顶栏按钮移入控制中心。覆盖菜单切换、缩放、键鼠暂停、观看模式和退出消息。Windows 托盘驻留时另需手动检查窗口关闭行为。 |
| `desktop-gpui/src/live.rs`、`account/socket.rs`、`live/preferences.rs` | 仅协商成功才发送带宽目标，旧偏好读为自动，结束后清除会话能力。 |
| `desktop-gpui/src/live/host*`、`live/transport*` | 减少光标移动和滚动的冗余数据。覆盖确认、跳过中间帧、旧端回退、手动限速与空闲补画。 |
| `desktop-gpui/src/live/windows*`、`live/capture.m` | 避免重复像素转换。Windows 覆盖逐行判重，macOS 仍需真机核验按需读取、分辨率变化和采集停止。 |

## 五、Tailscale 与接收反馈

- `live/lan*`、`account/socket.rs` 与 `live/transport*` 增加双端协商。覆盖普通局域网优先、Tailscale /32 与保留地址，确保非协商或跨账号会话保留原有路径。系统路由和真实尾网互通仍需跨机核验。
- `live/host*` 与 `live.rs` 根据主控反馈调节自动带宽。检查丢失反馈、持续低速、恢复、手动限速、静止底图确认和画面变化后的重新发送。连续滚动对照同时覆盖快速确认和延迟四帧确认，检查后者没有额外重发。
- `live/screen*` 展示路径、接收与解码数据。复制当前连接信息时只使用固定指标。新增硬件编码实验独立构建，不改变会话格式和客户端依赖。

## 六、连续画面的 H.264 编解码

- `live/avc*` 核对首帧、序号、尺寸、颜色转换、裁剪和解码失败。Windows 硬编依赖设备与驱动，单独运行发布模式的可选测试。macOS 的编译、颜色与双向兼容待验证。
- `live/host*` 通过同一文档序列核对小更新、连续运动、停止补画和强制回退。带宽目标应同时观察启动开销与稳定阶段。
- `account/socket.rs`、`live/transport*`、`live.rs` 和控制中心核对旧端、未协商、消息方向、队列过载和单次停用。真机验收时在控制中心确认实际路径与编码，停止滚动或解码失败后应仍可操作桌面。

## 七、连续画面恢复

- `live/transport/route*` 覆盖旧端、单向请求、同一次缺帧不重复请求、恢复超时、队列再次溢出与停用。`lost_picture_recovers` 在真实编解码器间丢一张预测帧，检查没有下一张输入时仍能唤醒请求、解码替代帧并继续解码下一张预测帧。
- `live/avc/motion.rs` 和 `live/host/encoder.rs` 核对大图启动等待预算、小图直通、硬件失败降级。`rolling_desktop_paced` 分别记录启动和稳定阶段的解码帧数，避免全程均值掩盖开头的停顿。

## 八、直连和接收队列

- `live/lan*` 验证候选交错顺序、单独使用尾网、两个可用网段选中同一通道、持续进展的大包及半包停滞。保持既有授权、身份校验和消息上限。
- `live/transport*` 覆盖接收窗口忙时底图仍可确认、最终画面保留、断开清空、控制事件先处理、迟到和过期的延迟探测。真机分别记录画面完成解码与呈现时刻。
- 站点中转另需验证下行持续背压时仍能处理上行操作、结束会话和授权失效。跨网切换、实际 Wi-Fi 和 Tailscale 实网尚待验收。

## 九、视频和画面稳定性

- Windows 运行 `cargo test --release --locked rolling_desktop_paced -- --ignored --nocapture`。设置环境变量 `LUMAPIER_FRAME_TRACE=1` 可得到逐帧微秒计时、载荷和帧类型。再设置 `LUMAPIER_FRAME_SOAK=1` 可将测试切换为两组 68 秒长测，设置 `LUMAPIER_FRAME_QUIC=1` 则使用本机双向 QUIC 通道测试两档 60 帧配置，可和长测组合。测试结束后移除变量。对比首帧、全程和去掉前四秒的帧率、码率、P99、最大间隔及超过 100 毫秒的次数。
- `rolling_desktop_hybrid_roundtrip` 比较固定序列画质，`lost_picture_recovers` 验证缺帧后的主动恢复。测试需使用支持 Media Foundation 硬编的 Windows 机器。额外检查无硬解时的回退、竖屏缩放、光标变化、停止滚动补清晰图和物理屏幕变更。
- 测量两端实际版本、协商编码和传输路径。用同一份桌面内容对比静置、滚动、拖窗、短暂停顿，分别记录线路吞吐、按键到可见反馈的延迟以及断开耗时。macOS 默认与 `macos-avc` 构建分开验证，不能用本地编解码数据替代这些结果。

## 十、Windows 双机反馈到的三类问题

本节以 `f6cbd8179` 为起点，路径相对 `desktop-gpui`，Rust 源文件相对 `desktop-gpui/src`。区别代码测试和[两台电脑实际运行的轮次](07-desktop-lab.md)。保留原站点授权、旧客户端协商与单帧上限。

| 变更路径 | 原因与回归范围 |
| --- | --- |
| `live/lan.rs`、`live/lan/{candidates,race}.rs` | 可路由的不同私网子网、虚拟网卡和单向握手会导致长期中转。验证同网段优先、双方发起、同时成功选同一路、超时回退与地址范围 |
| `live/transport.rs`、`live/transport/route.rs`、`live/transport/route/{burst,recovery,transit}.rs` | 缺帧后过早停用视频或重放旧输入会加剧卡顿。覆盖中转和直连切换、迟到帧、底图确认、旧端协商、按键释放、匹配样本的有效期、JPEG 与关键帧分段后不跨段估速、连续突发上限和出队字节归还 |
| `live/transport/route/backlog.rs`、`live/avc.rs`、`live/avc/decode.cpp` | 连续等待显卡读回会阻塞预绘。检查每张预测帧都送入解码器、最多合并三张、读回图及其后续参考逐字节一致、软件路径和失败回退。单次抖动与没有排队的慢帧不触发切换 |
| `live/avc/color.rs` | 对照 AVX2、SSE2 与标量版的 BGRA 输出。检查全范围色度、行尾、未对齐地址、边界哨兵以及超过 1080p 像素总量的回退 |
| `live/windows.rs`、`live/windows/{duplication,rows,scale}.rs` | 主屏 GDI 采集和缩图影响滚动。检查 DXGI、GDI 回退、鼠标与静止复查、尺寸及行跨度、旋转与不支持的输出。多屏切换和受保护桌面仍待实机验证 |
| `live/host.rs`、`live/host/pacer.rs`、`live/host/rate.rs`、`live/host/rate/feedback.rs` | 避免将本轮刚提交的画面算作积压，限制慢链路的在途帧。覆盖手动带宽、自动调节、补画、静置、提前采样、在途字节辅助判断、降档后第二次提速的最大视频帧、回声时间和截止时间、重新降档与纯 JPEG 低速确认 |
| `live/host/encoder.rs`、`live/host/encoder/updates.rs`、`live/avc.rs`、`live/avc/{motion.rs,encode.cpp}` | 小字彩边、负载突增和频繁重建编码器。检查静止补画色度、超限缓冲、增量兼容、可解码的首帧、升降码率、复用失败时重建和无硬件回退 |
| `live/avc/encode.cpp`、`live/avc/motion.rs` | 创建输入纹理偶发超时。检查普通异步启动、弱网首屏、调速重建、分配器不可用或已满、归还后继续出图、独立关键帧前后的图像顺序和故障后不再复用 |
| `live/avc/{encode.cpp,motion.rs}`、`live/host/encoder/updates/motion_test.rs` | 硬编线程晚醒后可能整段改发 JPEG。检查普通帧到期时已有输出、空队列、强制关键帧、时间戳、驱动退出顺序、降档重建期间的新请求、二次退避上限、稳定出帧和末十秒的视频数量 |
| `live/transport.rs`、`live/transport/route.rs`、`live/transport/route/recovery_loopback.rs` | 主控窗口繁忙或旧设备仍在释放。验证统计单独唤醒、控制优先、换会话、阻塞解码器退出前交付断线，以及首图解码慢于静止期限后的丢帧恢复 |
| `chrome.rs`、`ui.rs`、`resident.rs`、`detail.rs`、`live.rs` | 断线或全屏后标题栏点击失效。检查设备页、进入桌面按钮、会话页 ×、系统关闭、托盘与全屏还原。确认结束后不保留画面和待发送输入 |
| `live/screen.rs`、`live/screen/{panel,toolbar,prepaint,click_tests,pointer_tests}.rs`、`live/fit.rs`、`live/fit/area.rs` | 明确接收、解码、预绘、缩放与中转原因。覆盖静止无新图、等待 JPEG、H.264 停用与重新连接、复制信息脱敏、高 DPI 边缘、黑边、显示切换、静态重算和纹理回收 |
| `Cargo.toml`、`live/office.rs`、`tools/.gitattributes`、`tools/office*`、`tools/test_office_stats.py` | 在相同离线页面复验基线和新版。独立验证标记解析、计时边界、重复帧和不完整样本，确保默认构建无观测入口 |
| `packaging/{windows.ps1,unix.sh,check_client.py,test_check_client.py}` | 防止带观测入口或实验原生对象的构建进入安装包。覆盖正常程序、带开关的反例及字节编码。Windows 核对实物，Unix 只检查脚本和公共检查器 |

[复验方法与样本边界](04-current.md) · [返回文档中心](../README.md)
