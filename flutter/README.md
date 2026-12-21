# LumaPier 移动端与 Web 共享代码

Android 和 iOS 的应用入口是 [lib/main.dart](lib/main.dart)。浏览器端沿用 `WebHomePage`，保留独立的键盘与输入法处理。部分文件位于 `lib/desktop/`，移动端或网页仍通过共享组件、会话模型和条件导入使用它们。

Windows、macOS 和 Linux 的桌面应用已迁往[独立桌面工程](../desktop-gpui/README.md)。此目录不再提供桌面窗口、安装器和平台启动工程。

移动端工具链版本见[源码构建工作流](../.github/workflows/lumapier-source.yml)。桥接文件使用 [CI 生成的制品](../.github/workflows/bridge.yml)，本地不运行桥代码生成器。构建和验证范围见[源码构建指南](../docs/06-build/02-source.md)。
