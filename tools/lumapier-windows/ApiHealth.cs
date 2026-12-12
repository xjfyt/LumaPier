using System;
using System.Diagnostics;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Runtime.Serialization.Json;
using System.Threading.Tasks;
using System.Xml;
using System.Xml.Linq;

namespace LumaPier
{
    internal static class ApiHealth
    {
        internal static async Task<long> Measure(string text)
        {
            var url = new Uri(Profile.RequiredApi(text) + "/health");
            var options = new HttpClientHandler {
                AllowAutoRedirect = false, UseCookies = false, UseDefaultCredentials = false, UseProxy = false
            };
            using (var client = new HttpClient(options) { Timeout = TimeSpan.FromSeconds(5), MaxResponseContentBufferSize = 8192 }) {
                try {
                    var timer = Stopwatch.StartNew();
                    using (var response = await client.GetAsync(url).ConfigureAwait(false)) {
                        timer.Stop();
                        if (response.StatusCode != HttpStatusCode.OK)
                            throw new ProfileError("健康检查返回 HTTP " + (int)response.StatusCode + "，请检查服务状态。");
                        Validate(await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false));
                        return timer.ElapsedMilliseconds;
                    }
                } catch (TaskCanceledException) { throw new ProfileError("API 请求超时，请检查服务和本机转发。"); }
                  catch (HttpRequestException) { throw new ProfileError("无法访问 API，请确认地址、服务和本机转发。"); }
            }
        }

        internal static void Validate(byte[] payload)
        {
            const string message = "未能确认 API 和数据库均正常，请核对光渡服务的健康状态。";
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
