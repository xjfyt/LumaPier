using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.Versioning;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Markup;
using System.Windows.Media;
using Ellipse = System.Windows.Shapes.Ellipse;
using Microsoft.Win32;

[assembly: AssemblyTitle("LumaPier")]
[assembly: AssemblyProduct("LumaPier")]
[assembly: AssemblyDescription("Windows 服务器配置与 RustDesk 启动工具")]
[assembly: AssemblyVersion("0.1.0.0")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

namespace LumaPier
{
    internal sealed class Launcher
    {
        internal readonly Window Window;
        private readonly ComboBox profiles;
        private readonly List<string> paths = new List<string> { null };
        private readonly TextBox host, relay, api, key;
        private readonly CheckBox register;
        private bool filling;
        private bool discardHealthResult;
        private ApiReport report;

        [STAThread]
        private static void Main()
        {
            var app = new Application();
            var launcher = new Launcher(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "profiles"));
            app.Run(launcher.Window);
        }

        internal Launcher(string directory)
        {
            using (var xaml = Assembly.GetExecutingAssembly().GetManifestResourceStream("Window.xaml"))
                Window = (Window)XamlReader.Load(xaml);
            Window.Height = Math.Min(Window.Height, SystemParameters.WorkArea.Height);
            Window.Width = Math.Min(Window.Width, SystemParameters.WorkArea.Width);
            profiles = Find<ComboBox>("Profiles");
            host = Find<TextBox>("Host");
            relay = Find<TextBox>("Relay");
            api = Find<TextBox>("Api");
            key = Find<TextBox>("Key");
            register = Find<CheckBox>("Register");
            foreach (var field in new[] { host, relay, api, key }) {
                field.TextChanged += delegate {
                    if (filling) return;
                    ClearReport();
                    filling = true;
                    profiles.SelectedIndex = 0;
                    register.IsChecked = false;
                    filling = false;
                    Note("正在编辑，修改只在本次窗口中生效。");
                };
            }
            profiles.Items.Add("手动填写");
            profiles.SelectionChanged += delegate {
                if (!filling) Run(SelectProfile);
            };
            profiles.SelectedIndex = 0;
            Run(() => LoadProfiles(directory));
            OnClick("Open", Open);
            OnClick("Paste", () => Fill(Profile.Decode(Clipboard.GetText()), 0));
            OnClick("Copy", Copy);
            OnClick("Export", Export);
            OnClick("Console", OpenConsole);
            OnClick("WebClient", OpenWebClient);
            Find<Button>("Health").Click += async delegate { await CheckHealth(); };
            OnClick("Diagnostics", () => ShowReport(true));
            OnClick("Back", () => ShowReport(false));
            OnClick("CopyReport", () => {
                Clipboard.SetText(report.Text);
                Note("已复制上方诊断内容。");
            });
            OnClick("SaveReport", SaveReport);
            var lifetime = new CancellationTokenSource();
            var cancellation = lifetime.Token;
            Window.Closed += delegate {
                lifetime.Cancel();
                lifetime.Dispose();
            };
            Find<Button>("Start").Click += async delegate { await Start(cancellation); };
            OnClick("Help", () => MessageBox.Show(Window,
                "1. 打开管理员提供的本机配置文件，或粘贴 RustDesk 配置串。请核对服务器和公钥。\n\n" +
                "2. 点击「检测 API」查看服务状态，点击「启动 RustDesk」打开原版。已有安装时请复制配置串，进入原版设置中的「网络」导入。\n\n" +
                "3. 如需保存全部四项设置或指定中继，请在原版网络设置中导入并确认。\n\n" +
                "4. 点击「网页连接」可以直接使用浏览器。请核对地址后登录，并请对方确认连接请求。\n\n" +
                "配置串可以还原服务器信息，请只通过可信渠道分享。使用本机转发时，请先建立隧道。",
                "LumaPier 使用说明", MessageBoxButton.OK, MessageBoxImage.Information));
            Window.Loaded += async delegate {
                try {
                    var ready = await Task.Run(() => Client.Verify(Client.Runtime, cancellation), cancellation);
                    if (cancellation.IsCancellationRequested) return;
                    Find<Button>("Start").IsEnabled = ready;
                    Find<Ellipse>("RuntimeDot").Fill = ready ? Brushes.SeaGreen : Brushes.DarkOrange;
                    Find<TextBlock>("RuntimeState").Text = ready ? "RustDesk 1.5.5 已校验" : "原版客户端缺失或有改动，仅可管理配置";
                } catch (Exception) {
                    if (cancellation.IsCancellationRequested) return;
                    Find<TextBlock>("RuntimeState").Text = "无法校验原版客户端，仅可管理配置";
                }
            };
        }

        private T Find<T>(string name) where T : class { return (T)Window.FindName(name); }
        private void OnClick(string name, Action action) { Find<Button>(name).Click += delegate { Run(action); }; }

        private void Run(Action action)
        {
            try { action(); }
            catch (ProfileError ex) { Note(ex.Message, true); }
            catch (IOException) { Note("无法读取或写入文件。导出时请选择一个尚不存在的文件名。", true); }
            catch (UnauthorizedAccessException) { Note("无法访问所选文件，请检查权限或更换目录。", true); }
            catch (Exception) { Note("操作未完成，请检查文件、剪贴板或系统默认应用。", true); }
        }

        private void Note(string text, bool error = false)
        {
            var note = Find<TextBlock>("Notice");
            note.Text = text;
            note.Foreground = error ? Brushes.Firebrick : Brushes.DarkSlateGray;
        }

        private void LoadProfiles(string directory)
        {
            if (!Directory.Exists(directory)) return;
            var files = Directory.GetFiles(directory);
            Array.Sort(files, StringComparer.OrdinalIgnoreCase);
            int local = 0, count = 0;
            foreach (var path in files) {
                var ext = Path.GetExtension(path).ToLowerInvariant();
                if (ext != ".json" && ext != ".txt") continue;
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) continue;
                var isLocal = Path.GetFileName(path).Equals("local.json", StringComparison.OrdinalIgnoreCase);
                if (isLocal) local = paths.Count;
                paths.Add(path);
                profiles.Items.Add(isLocal ? "本机配置" : "配置 " + (++count));
            }
            if (local > 0) profiles.SelectedIndex = local;
        }

        private void SelectProfile()
        {
            var index = profiles.SelectedIndex;
            if (index < 0) return;
            Fill(null, index);
            if (index > 0) Fill(Profile.ReadFile(paths[index]), index);
        }

        private void Fill(Profile profile, int index)
        {
            ClearReport();
            filling = true;
            profiles.SelectedIndex = index;
            host.Text = profile == null ? "" : profile.Host;
            relay.Text = profile == null ? "" : profile.Relay;
            api.Text = profile == null ? "" : profile.Api;
            key.Text = profile == null ? "" : profile.Key;
            register.IsChecked = false;
            filling = false;
            if (profile == null) Note("打开配置文件、粘贴配置串，或直接填写服务器信息。");
            else if (api.Text != "" && Profile.ConsoleUrl(api.Text).IsLoopback)
                Note("API 指向本机，请先启动本地服务或建立隧道，再登录或打开管理台。");
            else Note("已读取配置。请核对服务器地址和公钥，确认来源可信。");
        }

        private Profile Current() { return new Profile(host.Text, relay.Text, api.Text, key.Text); }

        private void Open()
        {
            var dialog = new OpenFileDialog { Filter = "服务器配置|*.json;*.txt", Title = "选择服务器配置" };
            if (dialog.ShowDialog(Window) == true) Fill(Profile.ReadFile(dialog.FileName), 0);
        }

        private void Copy()
        {
            Clipboard.SetText(Current().Encode());
            Note("已复制到剪贴板，请在 RustDesk 网络设置中导入。配置串可以还原，请勿公开。");
        }

        private void Export()
        {
            var profile = Current();
            var dialog = new SaveFileDialog { FileName = "LumaPier.txt", Filter = "RustDesk 配置串|*.txt", Title = "导出可还原的服务器配置", OverwritePrompt = false };
            if (dialog.ShowDialog(Window) != true) return;
            profile.Export(dialog.FileName);
            Note("已保存 RustDesk 配置串。请通过可信渠道分发，不要公开上传。");
        }

        private bool Confirm(string text, Uri url)
        {
            if (!url.IsLoopback && url.Scheme == "http") text += "\n\n该地址使用未加密的 HTTP，请勿输入登录凭据。";
            return MessageBox.Show(Window, text, "确认服务器", MessageBoxButton.OKCancel,
                MessageBoxImage.Information, MessageBoxResult.Cancel) == MessageBoxResult.OK;
        }

        private async Task CheckHealth()
        {
            var button = Find<Button>("Health");
            ClearReport();
            discardHealthResult = false;
            button.IsEnabled = false;
            button.Content = "检测中…";
            Note("正在检测 API，超时设置为 5 秒。");
            ApiReport result;
            string guidance = null;
            try {
                result = await ApiHealth.Measure(api.Text);
            } catch (ProfileError ex) {
                guidance = ex.Message;
                result = new ApiReport(ApiReport.Outcome.InvalidInput);
            } catch (Exception) {
                result = new ApiReport(ApiReport.Outcome.Failed);
            } finally {
                button.Content = "检测 API";
                button.IsEnabled = true;
            }
            if (discardHealthResult) return;
            report = result;
            Find<Button>("Diagnostics").Visibility = Visibility.Visible;
            Note(guidance ?? result.Summary, !result.Healthy);
        }

        private void ClearReport()
        {
            discardHealthResult = true;
            report = null;
            Find<TextBox>("DiagnosticText").Clear();
            Find<Button>("Diagnostics").Visibility = Visibility.Collapsed;
        }

        private void ShowReport(bool visible)
        {
            if (report == null) return;
            Find<ScrollViewer>("Editor").Visibility = visible ? Visibility.Collapsed : Visibility.Visible;
            Find<Border>("DiagnosticPane").Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
            Find<Button>("Diagnostics").Visibility = visible ? Visibility.Collapsed : Visibility.Visible;
            Find<TextBox>("DiagnosticText").Text = visible ? report.Text : "";
            if (visible) {
                Note("复制会替换剪贴板内容。仅在需要时分享这份诊断。");
                Find<Button>("Back").Focus();
            } else {
                Note(report.Summary, !report.Healthy);
                Find<Button>("Diagnostics").Focus();
            }
        }

        private void SaveReport()
        {
            var dialog = new SaveFileDialog { FileName = "LumaPier-diagnostics.txt", Filter = "诊断文本|*.txt",
                                              Title = "保存本次 API 诊断", OverwritePrompt = false };
            if (dialog.ShowDialog(Window) != true) return;
            report.Save(dialog.FileName);
            Note("已保存上方诊断内容。");
        }

        private void OpenConsole()
        {
            var url = Profile.ConsoleUrl(api.Text);
            if (!Confirm("将使用默认浏览器打开以下管理台，请核对地址。\n\n" + url.AbsoluteUri, url)) return;
            Process.Start(new ProcessStartInfo(url.AbsoluteUri) { UseShellExecute = true });
        }

        private void OpenWebClient()
        {
            var url = Profile.WebClientUrl(api.Text);
            if (!Confirm("将在默认浏览器中打开网页客户端。请核对下方地址，并在网页中登录。\n\n" +
                         url.AbsoluteUri + "\n\n此操作不会启动或注册本机的 RustDesk。", url)) return;
            Process.Start(new ProcessStartInfo(url.AbsoluteUri) { UseShellExecute = true });
        }

        private async Task Start(CancellationToken cancellation)
        {
            var button = Find<Button>("Start");
            if (!button.IsEnabled || cancellation.IsCancellationRequested) return;
            // Keep the confirmed configuration and registration choice fixed until launch.
            var content = (FrameworkElement)Window.Content;
            content.IsEnabled = false;
            try {
                var profile = Current();
                var hostMode = register.IsChecked == true;
                if (!ConfirmStart(profile, hostMode)) return;
                button.Content = "正在复检 RustDesk…";
                await Client.Start(profile, hostMode, cancellation);
                Note(hostMode ? "已请求启动并注册本机。请核实对方身份后再接受连接。"
                              : "已请求打开主控窗口。本机没有注册为被控端，底部可能显示「未就绪」。");
            } catch (ProfileError ex) {
                Note(ex.Message, true);
            } catch (Exception) {
                if (!cancellation.IsCancellationRequested) Note("无法校验或启动 RustDesk，请检查客户端文件及访问权限。", true);
            } finally {
                button.Content = "启动 RustDesk";
                content.IsEnabled = true;
            }
        }

        private bool ConfirmStart(Profile profile, bool hostMode)
        {
            var url = Profile.ConsoleUrl(profile.Api);
            var action = hostMode ? "本机会向服务器注册并可接收连接，请核实请求方身份。" : "本次仅打开主控窗口。";
            if (profile.Relay.Length > 0) action += "\n便携启动时中继由 ID 服务器下发，指定中继请在原版中导入。";
            return Confirm(action + "\n\nID 服务器  " + profile.Host + "\nAPI  " + profile.Api + "\n\n原版客户端会使用当前 Windows 用户的 RustDesk 数据。", url);
        }
    }
}
