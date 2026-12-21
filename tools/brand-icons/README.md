# LumaPier 图标生成

以 `res/scalable.svg` 为母版。工具使用独立的 Cargo 工作区，需要 Rust 1.87 或以上，客户端构建不依赖此工具。

在客户端仓库根目录执行以下命令，依次生成、逐文件比对、运行格式测试。

```sh
cargo run --locked --manifest-path tools/brand-icons/Cargo.toml
cargo run --locked --manifest-path tools/brand-icons/Cargo.toml -- --check
cargo test --locked --manifest-path tools/brand-icons/Cargo.toml
```

也可用 `sh res/gen_icon.sh` 生成，或用 `sh res/gen_icon.sh --check` 只读校验。需要同时导出 Web 图标时，在生成命令和校验命令的工具参数中加入 `--web-dir DIR`，目录相对于当前工作路径。

- Windows 程序、EXE 安装器和 MSI 预处理共用多分辨率图标 `res/icon.ico`。
- macOS 应用使用 `desktop-gpui/assets/LumaPier.icns`，另生成深浅色菜单栏图标。Linux 使用 SVG 及各尺寸 PNG。
- Android 包含五种密度的启动、圆形、自适应前景和单色通知图标，以及 fastlane 图标。iOS 使用白底 RGB，文件名需匹配 AppIcon 资源目录。
- Web 可选导出 192 和 512 像素的透明及 maskable PNG。发布前需同步到服务端，并更新对应的静态资源缓存。
