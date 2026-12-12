using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.Serialization.Json;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace LumaPier
{
    internal sealed class ProfileError : Exception
    {
        internal ProfileError(string message) : base(message) { }
    }

    internal sealed class Profile
    {
        private const int Limit = 8192;
        private const string Invalid = "请使用 RustDesk 导出的配置串，或只含服务器字段的 UTF-8 JSON 文件。";
        private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);

        internal readonly string Host, Relay, Api, Key;

        internal Profile(string host, string relay, string api, string key)
        {
            Host = Endpoint(host.Trim(), "ID 服务器");
            Relay = relay.Trim().Length == 0 ? "" : Endpoint(relay.Trim(), "中继服务器");
            Api = ApiRoot(api);
            Key = key.Trim();
            if (Regex.IsMatch(Key, @"\A[A-Za-z0-9+/]{43}=?\z")) {
                Key = Key.PadRight(44, '=');
                if (Convert.ToBase64String(Convert.FromBase64String(Key)) == Key) return;
            }
            throw new ProfileError("请粘贴服务器提供的 32 字节 Base64 公钥，不要输入私钥或密码。");
        }

        private static string Endpoint(string input, string label)
        {
            var parts = Regex.Match(input, @"\A(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9.-]{1,253})(?::([0-9]{1,5}))?\z");
            if (parts.Success) {
                var address = parts.Groups[1].Value;
                var port = parts.Groups[2].Value;
                IPAddress ip;
                bool valid;
                if (address[0] == '[') {
                    valid = IPAddress.TryParse(address, out ip) && ip.AddressFamily == AddressFamily.InterNetworkV6;
                } else if (IPAddress.TryParse(address, out ip)) {
                    valid = ip.ToString() == address;
                } else {
                    valid = !Regex.IsMatch(address, @"\A[0-9.]+\z") && Uri.CheckHostName(address) == UriHostNameType.Dns;
                    foreach (var segment in address.Split('.')) {
                        if (segment.Length == 0 || segment.Length > 63 || segment.StartsWith("-") || segment.EndsWith("-"))
                            valid = false;
                    }
                }
                if (valid && (port.Length == 0 || (port[0] != '0' && int.Parse(port) <= 65535))) return input;
            }
            throw new ProfileError(label + "需为主机名或 IP 地址，可附 1 至 65535 的端口。IPv6 地址请用方括号包裹。");
        }

        internal static string ApiRoot(string text)
        {
            var api = text.Trim();
            if (api.Length == 0) return "";
            var match = Regex.Match(api, @"\A(https?://)([^/\s]+)/?\z");
            if (!match.Success)
                throw new ProfileError("请输入以 https:// 或 http:// 开头的 API 根地址，不含路径、账号和参数。");
            return match.Groups[1].Value + Endpoint(match.Groups[2].Value, "API 服务器");
        }

        internal static string RequiredApi(string text)
        {
            var api = ApiRoot(text);
            if (api.Length == 0) throw new ProfileError("请先填写 API 根地址。");
            return api;
        }

        internal static Uri ConsoleUrl(string text) { return new Uri(RequiredApi(text) + "/_admin/"); }

        internal static Uri WebClientUrl(string text)
        {
            var url = new Uri(RequiredApi(text) + "/webclient/");
            if (!url.IsLoopback && url.Scheme != Uri.UriSchemeHttps)
                throw new ProfileError("网页连接需要 HTTPS 或本机回环地址，请向管理员确认入口。");
            return url;
        }

        internal static Profile ReadFile(string path)
        {
            using (var stream = File.OpenRead(path)) {
                if (stream.Length > Limit) throw new ProfileError(Invalid);
                using (var reader = new StreamReader(stream, Utf8, false)) {
                    try { return Decode(reader.ReadToEnd()); }
                    catch (DecoderFallbackException) { throw new ProfileError(Invalid); }
                }
            }
        }

        private static string Reverse(string input)
        {
            var chars = input.ToCharArray();
            Array.Reverse(chars);
            return new string(chars);
        }

        internal static Profile Decode(string text)
        {
            if (string.IsNullOrWhiteSpace(text) || text.Length > Limit) throw new ProfileError(Invalid);
            text = text.TrimStart('\uFEFF').Trim();
            try {
                if (!text.StartsWith("{")) {
                    var encoded = Reverse(text).Replace('_', '/').Replace('-', '+');
                    encoded = encoded.PadRight((encoded.Length + 3) / 4 * 4, '=');
                    text = Utf8.GetString(Convert.FromBase64String(encoded));
                }
                var values = new Dictionary<string, string> { { "host", "" }, { "relay", "" }, { "api", "" }, { "key", "" } };
                var seen = new HashSet<string>();
                using (var reader = JsonReaderWriterFactory.CreateJsonReader(Utf8.GetBytes(text), new XmlDictionaryReaderQuotas { MaxDepth = 3 })) {
                    var root = XElement.Load(reader);
                    if ((string)root.Attribute("type") != "object" || root.Attribute("__type") != null)
                        throw new ProfileError(Invalid);
                    foreach (var entry in root.Elements()) {
                        var name = entry.Name.ToString();
                        if (!values.ContainsKey(name) || !seen.Add(name) || (string)entry.Attribute("type") != "string")
                            throw new ProfileError(Invalid);
                        values[name] = entry.Value;
                    }
                }
                return new Profile(values["host"], values["relay"], values["api"], values["key"]);
            } catch (FormatException) { throw new ProfileError(Invalid); }
              catch (XmlException) { throw new ProfileError(Invalid); }
              catch (ArgumentException) { throw new ProfileError(Invalid); }
        }

        // Match flutter/lib/common.dart ServerConfig.encode, including field order and padding.
        internal string Encode()
        {
            var json = new XElement("root", new XAttribute("type", "object"),
                new XElement("host", Host), new XElement("relay", Relay),
                new XElement("api", Api), new XElement("key", Key));
            using (var output = new MemoryStream()) {
                using (var writer = JsonReaderWriterFactory.CreateJsonWriter(output, Utf8, false))
                    json.WriteTo(writer);
                var text = Utf8.GetString(output.ToArray()).Replace(@"\/", "/");
                return Reverse(Convert.ToBase64String(Utf8.GetBytes(text)).Replace('/', '_').Replace('+', '-'));
            }
        }

        internal void Export(string path)
        {
            using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            using (var writer = new StreamWriter(output, Utf8))
                writer.Write(Encode());
        }
    }
}
