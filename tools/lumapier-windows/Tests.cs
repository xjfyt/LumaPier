using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace LumaPier
{
    internal static class Tests
    {
        private static readonly string Key = Convert.ToBase64String(new byte[32]);
        private static int passed;

        private static void Check(bool result, string name)
        {
            if (!result) throw new Exception(name);
            passed++;
        }

        private static void Invalid(Action parse, string name)
        {
            try { parse(); }
            catch (ProfileError) { passed++; return; }
            throw new Exception(name);
        }

        private static void Profiles(string folder)
        {
            var json = "{\"host\":\"id.invalid:21116\",\"relay\":\"relay.invalid\",\"api\":\"https://api.invalid\",\"key\":\"" + Key + "\"}";
            var chars = Convert.ToBase64String(Encoding.UTF8.GetBytes(json)).Replace('+', '-').Replace('/', '_').ToCharArray();
            Array.Reverse(chars);
            var encoded = new string(chars);
            var profile = Profile.Decode(json);
            Check(profile.Encode() == encoded, "RustDesk encoder");
            Check(Profile.Decode(encoded).Relay == "relay.invalid", "RustDesk decoder");
            Check(Profile.Decode(encoded.TrimStart('=')).Encode() == encoded, "Unpadded decoder");
            Check(Profile.Decode("{\"key\":\"" + Key + "\",\"host\":\"[2001:db8::1]\"}").Relay == "", "Optional relay");
            Check(Profile.ConsoleUrl("http://localhost:21114/").AbsoluteUri == "http://localhost:21114/_admin/", "Loopback console");
            Check(Profile.ConsoleUrl("https://[2001:db8::1]:443").IsDefaultPort, "IPv6 console");
            Check(Profile.WebClientUrl("http://127.0.0.1:21114/").AbsoluteUri == "http://127.0.0.1:21114/webclient/", "Loopback browser client");
            Check(Profile.WebClientUrl("https://desk.invalid:8443").AbsoluteUri == "https://desk.invalid:8443/webclient/", "Browser client with TLS port");
            Invalid(() => Profile.WebClientUrl("http://desk.invalid"), "Browser client requires HTTPS off loopback");
            var file = Path.Combine(folder, "local.json");
            File.WriteAllText(file, json, Encoding.UTF8);
            Check(Profile.ReadFile(file).Host == "id.invalid:21116", "UTF-8 BOM");
            var export = Path.Combine(folder, "other.txt");
            profile.Export(export);
            Check(File.ReadAllText(export) == encoded, "Exported contents");
            try { profile.Export(export); throw new Exception("Unexpected overwrite"); }
            catch (IOException) { Check(File.ReadAllText(export) == encoded, "No overwrites"); }
            Invalid(() => Profile.Decode(json.Replace("{", "{\"extra\":\"discard\",")), "Unsupported field");
            Invalid(() => Profile.Decode(json.Replace("{", "{\"host\":\"extra.invalid\",")), "Duplicate field");
            Invalid(() => Profile.Decode(json.Replace("\"relay.invalid\"", "true")), "Non-text field");
            Invalid(() => Profile.Decode(json.PadRight(8193)), "Oversized input");
            Invalid(() => Profile.Decode("malformed"), "Unrecognized input");
            Invalid(() => Profile.Decode(json.Replace(Key, "bad")), "Invalid key");
            Invalid(() => Profile.Decode(json.Replace("21116", "65536")), "Invalid port");
            Invalid(() => Profile.Decode(json.Replace("id.invalid", "999.1.1.1")), "Malformed IPv4");
            Invalid(() => Profile.ConsoleUrl("https://name@api.invalid"), "Userinfo");
            Invalid(() => Profile.ConsoleUrl("https://api.invalid/path"), "Unexpected path");
            Invalid(() => Profile.ConsoleUrl("file:///folder"), "Scheme");
            var options = Client.StartOptions(profile, false);
            Check(!options.UseShellExecute && options.Arguments == "--no-server", "Start in controller mode");
            Check(options.EnvironmentVariables["RUSTDESK_APPNAME"] == "rustdesk--" + encoded + ".exe", "Portable wrapper compatibility");
            Check(Client.StartOptions(profile, true).Arguments == "", "Explicit registration");
            Invalid(() => Client.StartOptions(new Profile("id.invalid", "", "", Key), false), "No implicit API fallback");
            Invalid(() => Client.StartOptions(new Profile("id.invalid", "", "https://api.invalid:21114", Key), false), "HTTPS port normalization");
            Check(!Client.Verify(folder), "Reject incomplete release");
            Check(Client.Start(profile, false, new CancellationToken(true)).IsCanceled, "Closed window cancels launch before checking the machine");
            var health = "{\"status\":\"ok\",\"database\":{\"status\":\"ok\"}}";
            ApiHealth.Validate(Encoding.UTF8.GetBytes(health));
            passed++;
            Invalid(() => ApiHealth.Validate(Encoding.UTF8.GetBytes(health.Replace("\"ok\"}", "\"down\"}"))), "Database unavailable");
            Invalid(() => ApiHealth.Validate(Encoding.UTF8.GetBytes("{\"status\":\"ok\"}")), "Missing database status");
            Invalid(() => ApiHealth.Validate(Encoding.UTF8.GetBytes(health.Replace("{\"status\"", "{\"status\":\"down\",\"status\""))), "Conflicting service status");
            Invalid(() => ApiHealth.Validate(Encoding.UTF8.GetBytes("<html>offline</html>")), "Unexpected service response");
        }

        private sealed class HealthHandler : HttpMessageHandler
        {
            internal int Calls;
            internal int FirstCode, LegacyCode;
            internal string FirstBody;
            internal const string Ok = "{\"status\":\"ok\",\"database\":{\"status\":\"ok\"}}";

            protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
            {
                var path = Calls++ == 0 ? "/api/client-health" : "/health";
                if (Calls > 2 || request.Method != HttpMethod.Get || request.RequestUri.AbsoluteUri != "https://api.invalid:8443" + path)
                    throw new Exception("Unexpected health request");
                return Task.FromResult(new HttpResponseMessage((HttpStatusCode)(Calls == 1 ? FirstCode : LegacyCode)) {
                    Content = new StringContent(Calls == 1 ? FirstBody : Ok)
                });
            }
        }

        private static void HealthRequests()
        {
            var root = new Uri("https://api.invalid:8443/");
            foreach (var code in new[] { 200, 302, 403, 404, 503 }) {
                using (var handler = new HealthHandler { FirstCode = code, FirstBody = HealthHandler.Ok, LegacyCode = 200 }) {
                    var result = ApiHealth.Probe(root, handler, CancellationToken.None).GetAwaiter().GetResult();
                    Check(handler.Calls == (code == 404 ? 2 : 1) && result.Healthy == (code == 200 || code == 404),
                        "Only a missing health endpoint allows legacy fallback: " + code);
                }
            }
            using (var handler = new HealthHandler { FirstCode = 404, FirstBody = "", LegacyCode = 404 }) {
                var result = ApiHealth.Probe(root, handler, CancellationToken.None).GetAwaiter().GetResult();
                Check(handler.Calls == 2 && result.Text.Contains("HTTP 404"), "Stop after a second 404");
            }
            using (var handler = new HealthHandler { FirstCode = 404, FirstBody = new string('x', 8191), LegacyCode = 200 }) {
                var result = ApiHealth.Probe(root, handler, CancellationToken.None).GetAwaiter().GetResult();
                Check(handler.Calls == 2 && !result.Healthy && result.Text.Contains("请求未完成"), "Retries share the response limit");
            }
        }

        private static void Reports(string folder)
        {
            var sample = Encoding.UTF8.GetBytes("{\"status\":\"ok\",\"database\":{\"status\":\"ok\"},\"version\":\"DO_NOT_SHARE\"}");
            var report = ApiHealth.Inspect(200, sample, 42);
            Check(report.Healthy && report.Text.Contains("HTTP 200") && report.Text.Contains("42 毫秒")
                && report.Text.Contains("UTC") && !report.Text.Contains("DO_NOT_SHARE"), "Safe successful diagnostic");
            var error = ApiHealth.Inspect(503, sample, 11);
            Check(!error.Healthy && error.Text.Contains("HTTP 503") && error.Text.Contains("数据库是否可用")
                && !error.Text.Contains("DO_NOT_SHARE"), "Safe HTTP diagnostic");
            var invalid = ApiHealth.Inspect(200, Encoding.UTF8.GetBytes("DO_NOT_SHARE"), 8);
            Check(!invalid.Healthy && invalid.Text.Contains("健康状态未确认") && !invalid.Text.Contains("DO_NOT_SHARE"), "Safe malformed diagnostic");
            var path = Path.Combine(folder, "diagnostics.txt");
            report.Save(path);
            try { error.Save(path); throw new Exception("Unexpected diagnostic overwrite"); }
            catch (IOException) { Check(File.ReadAllText(path) == report.Text, "Save only the displayed report"); }
        }

        private static void Layout(Window window, int width, int height)
        {
            var page = (FrameworkElement)window.Content;
            var size = new Size(width, height);
            page.Measure(size);
            page.Arrange(new Rect(size));
            page.UpdateLayout();
        }

        private static void Controls(string folder)
        {
            var window = new Launcher(folder).Window;
            var profiles = (ComboBox)window.FindName("Profiles");
            var host = (TextBox)window.FindName("Host");
            var register = (CheckBox)window.FindName("Register");
            Check((string)profiles.SelectedItem == "本机配置" && host.Text == "id.invalid:21116", "Local profile selected");
            Check(register.IsChecked == false && !((Button)window.FindName("Start")).IsEnabled, "Safe startup defaults");
            var editor = (ScrollViewer)window.FindName("Editor");
            var key = (TextBox)window.FindName("Key");
            Layout(window, 824, 568);
            Check(editor.ScrollableHeight == 0 && profiles.Focusable && profiles.IsTabStop &&
                host.ViewportWidth > 0 && host.IsTabStop && register.IsTabStop, "Profile editor fits and supports keyboard navigation");
            Layout(window, 700, 350);
            editor.ScrollToBottom();
            Layout(window, 700, 350);
            var corner = key.TranslatePoint(new Point(key.ActualWidth, key.ActualHeight), editor);
            Check(editor.VerticalOffset > 0 && corner.Y > 0 && corner.Y <= editor.ActualHeight &&
                corner.X <= editor.ActualWidth && key.ViewportWidth > 0, "Last field remains reachable in compact windows");
            register.IsChecked = true;
            host.Text = "manual.invalid";
            Check(profiles.SelectedIndex == 0 && register.IsChecked == false && host.Text == "manual.invalid", "Reset consent after edit");
            profiles.SelectedIndex = 2;
            Check((string)profiles.SelectedItem == "配置 1" && host.Text == "id.invalid:21116", "Opaque profile selection");
            profiles.SelectedIndex = 0;
            Check(host.Text == "", "Manual edit state");
            var start = (Button)window.FindName("Start");
            start.IsEnabled = true;
            start.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(start.IsEnabled && host.IsEnabled && (string)start.Content == "启动 RustDesk", "Restore controls after profile validation fails");
            start.IsEnabled = false;
            var details = (Button)window.FindName("Diagnostics");
            Check(details.Visibility == Visibility.Collapsed, "No diagnostic before checking");
            ((Button)window.FindName("Health")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(((TextBlock)window.FindName("Notice")).Text == "请先填写 API 根地址。", "Empty API guidance");
            details.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var text = (TextBox)window.FindName("DiagnosticText");
            Check(text.IsReadOnly && text.Text.Contains("未发送请求") && editor.Visibility == Visibility.Collapsed,
                "Invalid input report hides the profile");
            Layout(window, 700, 350);
            text.ScrollToEnd();
            Layout(window, 700, 350);
            Check(text.ViewportHeight >= 50 && text.VerticalOffset > 0 && text.IsTabStop,
                "Compact diagnostic shows two lines and scrolls to the report footer");
            ((Button)window.FindName("Back")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            ((TextBox)window.FindName("Api")).Text = "http://desk.invalid";
            Check(details.Visibility == Visibility.Collapsed && text.Text.Length == 0, "Discard diagnostics after edits");
            ((Button)window.FindName("WebClient")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(((TextBlock)window.FindName("Notice")).Text.Contains("HTTPS") && register.IsChecked == false, "Browser action explains transport requirement");
            window.Close();
        }

        [STAThread]
        private static int Main(string[] args)
        {
            if (args.Length == 2 && args[0] == "runtime") {
                if (!Client.Verify(args[1])) return 1;
                Console.WriteLine("RustDesk 1.5.5 runtime verified (104 files).");
                return 0;
            }
            var folder = Directory.CreateDirectory(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, Guid.NewGuid().ToString())).FullName;
            try {
                Profiles(folder);
                HealthRequests();
                Controls(folder);
                Reports(folder);
                Console.WriteLine("LumaPier: {0} checks passed.", passed);
                return 0;
            } catch (Exception e) {
                Console.Error.WriteLine(e);
                return 1;
            } finally {
                File.Delete(Path.Combine(folder, "local.json"));
                File.Delete(Path.Combine(folder, "other.txt"));
                File.Delete(Path.Combine(folder, "diagnostics.txt"));
                Directory.Delete(folder);
            }
        }
    }
}
