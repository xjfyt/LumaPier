using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Runtime.Serialization.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Xml;
using System.Xml.Linq;

namespace LumaPier
{
    internal sealed class ApiReport
    {
        internal enum Outcome { Healthy, InvalidInput, TimedOut, Unreachable, HttpError, Unconfirmed, Failed }

        internal readonly bool Healthy;
        internal readonly string Summary, Text;

        // Only locally defined phrases and numeric measurements may enter a shared report.
        internal ApiReport(Outcome outcome, long? elapsed = null, int? http = null)
        {
            Healthy = outcome == Outcome.Healthy;
            var duration = elapsed.HasValue ? elapsed.Value.ToString(CultureInfo.InvariantCulture) + " 毫秒" : "未测量";
            var response = http.HasValue ? "HTTP " + http.Value.ToString(CultureInfo.InvariantCulture)
                : outcome == Outcome.InvalidInput ? "未发送请求" : "未取得完整响应";
            string reason, action;
            switch (outcome) {
                case Outcome.Healthy:
                    Summary = "API 和数据库正常，本次检测耗时 " + duration + "。";
                    reason = "无";
                    action = "可以继续登录，设备在线状态需单独确认。";
                    break;
                case Outcome.InvalidInput:
                    Summary = "尚未发出健康检查。";
                    reason = "地址格式";
                    action = "填写管理员提供的 API 根地址，去掉路径和查询参数。";
                    break;
                case Outcome.TimedOut:
                    Summary = "API 请求超时，请检查服务和本机转发。";
                    reason = "请求超时";
                    action = "检查服务和本机转发是否运行，再重新检测。";
                    break;
                case Outcome.Unreachable:
                    Summary = "无法访问 API，请确认地址、服务和本机转发。";
                    reason = "请求未完成";
                    action = "请管理员核对网络、证书、转发和健康响应大小。";
                    break;
                case Outcome.HttpError:
                    Summary = "健康检查返回 " + response + "，请检查服务状态。";
                    reason = "HTTP 状态异常";
                    action = http == 503 ? "请管理员检查服务和数据库是否可用。"
                        : "请管理员检查健康入口、代理转发和访问策略。";
                    break;
                case Outcome.Unconfirmed:
                    Summary = "未能确认 API 和数据库均正常，请核对 LumaPier 服务的健康状态。";
                    reason = "健康状态未确认";
                    action = "请管理员检查数据库状态和健康响应格式。";
                    break;
                default:
                    Summary = "未能读取服务状态，请检查健康接口。";
                    reason = "检测未完成";
                    action = "请重新检测，若仍失败请联系管理员。";
                    break;
            }
            Text = string.Join(Environment.NewLine,
                "服务状态      " + (Healthy ? "API 和数据库正常" : "尚未确认"),
                "请求响应      " + response,
                "检测耗时      " + duration,
                "失败类型      " + reason,
                "下一步建议    " + action, "",
                "检测时间      " + DateTime.UtcNow.ToString("yyyy-MM-dd HH:mm:ss 'UTC'", CultureInfo.InvariantCulture),
                "操作系统      Windows " + (Environment.Is64BitOperatingSystem ? "64" : "32") + " 位",
                "启动器版本    LumaPier " + typeof(ApiReport).Assembly.GetName().Version.ToString(3));
        }

        internal void Save(string path)
        {
            using (var stream = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            using (var writer = new StreamWriter(stream, System.Text.Encoding.UTF8))
                writer.Write(Text);
        }
    }

    internal static class ApiHealth
    {
        internal static async Task<ApiReport> Measure(string text)
        {
            var root = new Uri(Profile.RequiredApi(text));
            using (var handler = new HttpClientHandler {
                AllowAutoRedirect = false, UseCookies = false, UseDefaultCredentials = false, UseProxy = false
            })
            using (var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(5)))
                return await Probe(root, handler, deadline.Token).ConfigureAwait(false);
        }

        internal static async Task<ApiReport> Probe(Uri root, HttpMessageHandler handler, CancellationToken deadline)
        {
            var timer = Stopwatch.StartNew();
            var remaining = 8192;
            var path = "/api/client-health";
            try {
                while (true) {
                    // Buffer limits are fixed after a client's first request. Reuse the handler
                    // but give a legacy retry only the remaining bytes and time.
                    using (var client = new HttpClient(handler, false) { MaxResponseContentBufferSize = remaining })
                    using (var response = await client.GetAsync(new Uri(root, path), deadline).ConfigureAwait(false)) {
                        var body = await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
                        deadline.ThrowIfCancellationRequested();
                        if (response.StatusCode != HttpStatusCode.NotFound || path == "/health")
                            return Inspect((int)response.StatusCode, body, timer.ElapsedMilliseconds);
                        remaining -= body.Length;
                        if (remaining <= 0) return new ApiReport(ApiReport.Outcome.Unreachable, timer.ElapsedMilliseconds);
                        path = "/health";
                    }
                }
            } catch (OperationCanceledException) { return new ApiReport(ApiReport.Outcome.TimedOut, timer.ElapsedMilliseconds); }
              catch (HttpRequestException) { return new ApiReport(ApiReport.Outcome.Unreachable, timer.ElapsedMilliseconds); }
        }

        internal static ApiReport Inspect(int code, byte[] body, long elapsed)
        {
            if (code != 200) return new ApiReport(ApiReport.Outcome.HttpError, elapsed, code);
            try { Validate(body); }
            catch (ProfileError) { return new ApiReport(ApiReport.Outcome.Unconfirmed, elapsed, code); }
            return new ApiReport(ApiReport.Outcome.Healthy, elapsed, code);
        }

        internal static void Validate(byte[] payload)
        {
            const string message = "未能确认 API 和数据库均正常，请核对 LumaPier 服务的健康状态。";
            try {
                using (var reader = JsonReaderWriterFactory.CreateJsonReader(payload, new XmlDictionaryReaderQuotas { MaxDepth = 6 })) {
                    var root = XElement.Load(reader);
                    if (root.Elements("database").Count() != 1 || !IsOk(root) || !IsOk(root.Element("database")))
                        throw new ProfileError(message);
                }
            } catch (XmlException) { throw new ProfileError(message); }
        }

        private static bool IsOk(XElement section)
        {
            var status = section.Element("status");
            return (string)section.Attribute("type") == "object" && section.Elements("status").Count() == 1
                && (string)status.Attribute("type") == "string" && status.Value == "ok";
        }
    }
}
