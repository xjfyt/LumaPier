# Windows 硬件编码离线验证

> **状态** — CURRENT · 独立的 Windows 本机实验，未接入桌面会话<br>
> **对应代码** — [合成帧与编解码](main.cpp) · [独立构建](CMakeLists.txt)<br>
> **维护提示** — 改变图案、帧数、计时范围或编码参数时重新测量。<br>
> **最后验证** — 2026-12-22（本机 Windows x64，Visual Studio 2022，Windows SDK 10.0.26100）

## 一、如何运行

在 `desktop-gpui` 下打开 PowerShell。需要 CMake 3.21 或以上、Visual Studio 2022 C++ 桌面工具、Windows SDK 和带 Media Foundation 的 Windows 10/11。默认测试 8 Mbps，也可传入 1 至 100 的整数。工具只生成合成图，不读桌面、不联网、不写帧文件。

```powershell
$build = Join-Path $env:TEMP "lumapier-mf-probe"
cmake -S tools/mf-probe -B $build -G "Visual Studio 17 2022" -A x64
cmake --build $build --config Release
foreach ($target in 2, 4, 8) {
    & (Join-Path $build "Release/mf-probe.exe") $target
    if ($LASTEXITCODE) { throw "编码回环失败，目标 $target Mbps" }
}
```

返回 0 表示有一条候选路径完整通过。返回 1 表示未完成，可能缺少硬件编码器、解码器或系统组件。返回 2 表示参数错误。构建输出在临时目录，和 LumaPier 主程序分离。

## 二、测量范围

- 合成 1920 × 1080 的 NV12 画面，固定边栏，模拟文档每帧纵向滚动 5 像素，另有横向移动的色块。目标每秒 60 帧，共 180 帧，按时间节奏送入编码器。
- 用 [MFTEnum2 按适配器筛选](https://learn.microsoft.com/en-us/windows/win32/medfound/mft-enum-adapter-luid)硬件 H.264 编码器，检查[硬件转换器属性](https://learn.microsoft.com/en-us/windows/win32/medfound/mft-enum-hardware-url-attribute)，绑定 D3D11 设备并提交纹理。请求低延迟和关闭 B 帧。首个完整通过的候选即结束，不对适配器排名，不回退到软件编码。
- 编码延迟从调用 `ProcessInput` 前算到异步取得输出样本，包含事件轮询开销。按时间戳配对，统计全部帧。该值不含生成画面、上传纹理、网络、解码或渲染。`wall_fps` 使用帧数除以实际耗时，首帧立即提交，短测结果可能略高于目标。
- `payload_Mbps` 按所有编码样本字节除以 3 秒视频时长统计，计入首帧，不含传输开销。目标码率允许短时超出。编码结束后用本机同步解码器还原 NV12 并校验顺序和数量。`luma_psnr_db` 按全部帧亮度误差、峰值 255 计算，不评价颜色和文字可读性。

## 三、本机单次结果

| 目标 Mbps | 实际视频 Mbps | 编出 / 解码帧数 | 编码 p95 毫秒 | 亮度 PSNR 分贝 |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 2.605 | 180 / 180 | 8.78 | 21.47 |
| 4 | 4.723 | 180 / 180 | 8.86 | 30.21 |
| 8 | 8.538 | 180 / 180 | 9.94 | 42.80 |

相同帧数下，低目标码率的亮度误差显著增大。该实验未验证 HEVC、远程会话、网络拥塞、真实桌面采集或长期稳定性。驱动、硬件和前台负载会影响复测结果。

[返回桌面说明](../../README.md)
