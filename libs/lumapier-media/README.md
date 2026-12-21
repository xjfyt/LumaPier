# LumaPier 桌面画面交付

本库只使用 Rust 标准库。视频解码、协议参考帧、输入、音频、授权与窗口都留在队列之外。旧版 Flutter 和 Sciter 默认继续接收各自的画面回调。

## 接入原生宿主

1. 每个远程会话创建一个 `Arc<librustdesk::native_host::FrameOutput>`，让同会话的所有处理器副本共享它。实现 `InvokeUiSession::frame_output` 时返回对它的引用。把 `output.inbox.clone()` 交给渲染线程。
2. 引擎在解码前通过 `Session::prepare_frame` 取得票据。完成解码且原视频队列仍有效时，才把 CPU 像素交给对应屏幕的槽位。直接使用本库的其他生产者也应在异步处理前调用 `ticket(display, sequence)`，同一屏幕的序号须递增。
3. 视口按刷新节奏调用 `take(display)`，得到行紧密排列的 BGRA 数据。经过异步上传后，在显示前再次调用 `is_current(frame.ticket)`。没有新帧时保留当前画面。
4. 显示器布局改变或编号复用时，宿主调用 `invalidate()` 并清除旧画面。断开或撤权时调用 `close()` 并释放已取走的纹理。重连应创建新输出。队列不会自动清除视口持有的画面。

每个会话仅接收 0 至 63 的屏幕编号。每屏只保留一帧未消费的画面，所有待显示帧按缓冲区容量合计限制在 256 MiB 内。解码器和渲染器各自持有的内存另计。原有的紧密 BGRA 帧直接移交 `Vec<u8>`，带行填充的帧原地压紧，RGBA 在原缓冲区交换红蓝通道。被替换的缓冲区可交还解码器。调用后解码器须重新填充缓冲区。

## 验证

在客户端仓库根目录执行以下命令。

```sh
cargo test --locked --manifest-path libs/lumapier-media/Cargo.toml
cargo clippy --locked --manifest-path libs/lumapier-media/Cargo.toml --all-targets -- -D warnings
cargo check --locked --lib --no-default-features --features native-host
```

前两条可独立运行。第三条需要主工程的子模块、系统库和编译工具。Cargo 特性会叠加，构建纯原生宿主时须关闭默认特性，否则仍会编入旧版 Sciter 依赖。此接口只支持 CPU 解码画面，GPU 纹理直通和实际设备连接需要另行验证。

执行 `cargo run --locked --release --manifest-path libs/lumapier-media/Cargo.toml --example handoff` 对 1080p 和 4K 的内存帧做本机对照。预热 10 次后，各记录 100 次提交和取出的 P50、P95，并检查同一个像素缓冲区能否回收。分别记录紧密 BGRA、需换色的 RGBA 和切屏后迟到的 RGBA。结果只覆盖单线程内存交接，不包含采集、解码、GPU 上传、窗口呈现或网络时间。
