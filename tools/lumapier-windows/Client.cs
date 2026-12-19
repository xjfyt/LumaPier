using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace LumaPier
{
    internal static class Client
    {
        // SHA-256 of the 104 extracted RustDesk 1.5.5 x64 files in ordinal path order.
        private const string Fingerprint = "4ab1573db51ffc44d67ee90459001258ed77341a7d1001ac90e22457d8c386a0";
        internal static readonly string Runtime = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "runtime");

        private static string Hex(byte[] bytes)
        {
            return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant();
        }

        private static void Collect(DirectoryInfo directory, int offset, List<string> names)
        {
            foreach (var item in directory.GetFileSystemInfos()) {
                if ((item.Attributes & FileAttributes.ReparsePoint) != 0)
                    throw new ProfileError("客户端目录中包含链接，请重新解压完整软件包。");
                if (item is DirectoryInfo) Collect((DirectoryInfo)item, offset, names);
                else names.Add(item.FullName.Substring(offset).Replace('\\', '/'));
            }
        }

        internal static bool Verify(string folder, CancellationToken cancellation = default(CancellationToken))
        {
            var root = new DirectoryInfo(folder);
            if (!root.Exists || (root.Attributes & FileAttributes.ReparsePoint) != 0) return false;
            var names = new List<string>();
            Collect(root, root.FullName.Length + 1, names);
            if (names.Count != 104) return false;
            names.Sort(StringComparer.Ordinal);
            var manifest = new StringBuilder();
            using (var sha = SHA256.Create()) {
                foreach (var name in names) {
                    cancellation.ThrowIfCancellationRequested();
                    using (var file = File.OpenRead(Path.Combine(folder, name)))
                        manifest.Append(name).Append('\t').Append(Hex(sha.ComputeHash(file))).Append('\n');
                }
                return Hex(sha.ComputeHash(Encoding.UTF8.GetBytes(manifest.ToString()))) == Fingerprint;
            }
        }

        internal static ProcessStartInfo StartOptions(Profile profile, bool register)
        {
            if (profile.Api.Length == 0) throw new ProfileError("启动前请填写 API 根地址，避免沿用先前的服务器。");
            if (profile.Api.StartsWith("https://") && profile.Api.EndsWith(":21114"))
                throw new ProfileError("原版客户端会移除 HTTPS 的 21114 端口。请向管理员确认 HTTPS 入口。");
            var start = new ProcessStartInfo(Path.Combine(Runtime, "rustdesk.exe"), register ? "" : "--no-server") {
                UseShellExecute = false, WorkingDirectory = Runtime
            };
            // Use the same process-scoped input as libs/portable/src/main.rs. Never
            // include the profile in an executable path, a command line or a log.
            start.EnvironmentVariables["RUSTDESK_APPNAME"] = "rustdesk--" + profile.Encode() + ".exe";
            return start;
        }

        internal static async Task Start(Profile profile, bool register, CancellationToken cancellation)
        {
            cancellation.ThrowIfCancellationRequested();
            var info = StartOptions(profile, register);
            using (var identity = WindowsIdentity.GetCurrent()) {
                if (new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator))
                    throw new ProfileError("请以普通用户运行 LumaPier，避免触发原版 RustDesk 的提权支持模式。");
            }
            const string existing = "检测到已安装或运行中的 RustDesk。请复制配置串，在原版客户端导入。";
            using (var uninstall = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\RustDesk"))
            using (var uninstall32 = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\RustDesk")) {
                if (uninstall != null || uninstall32 != null) throw new ProfileError(existing);
            }
            // Resume on the window dispatcher so closing it cancels even a completed hash check.
            var verified = await Task.Run(() => Verify(Runtime, cancellation), cancellation);
            cancellation.ThrowIfCancellationRequested();
            if (!verified) throw new ProfileError("客户端文件缺失或校验失败，请重新解压完整软件包。");
            var running = Process.GetProcessesByName("rustdesk");
            foreach (var process in running) process.Dispose();
            if (running.Length != 0) throw new ProfileError(existing);
            using (var launched = Process.Start(info)) {
                if (launched == null) throw new ProfileError("无法打开 RustDesk，请检查客户端文件。");
            }
        }
    }
}
