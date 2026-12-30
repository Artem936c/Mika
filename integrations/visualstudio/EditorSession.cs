// Single-threaded. The host dispatches a complete request to the editor's UI
// thread. Identity, version and cancellation are checked again after dispatch.
using System;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Newtonsoft.Json.Linq;

namespace Mika.VisualStudio
{
    internal interface IEditor
    {
        JObject? Current();
        bool DiskMatches(string digest);
        JObject Inspect();
        bool Reveal(int line);
        bool Replace(int start, int end, string value);
    }

    internal sealed class EditorSession
    {
        private readonly IEditor editor;
        private string? task, disk;
        private JObject? identity, last;

        internal EditorSession(IEditor editor) => this.editor = editor;

        internal JObject Handle(JObject request, CancellationToken stop, Func<bool>? connected = null)
        {
            var owner = (string?)request["task"] ?? "";
            var action = (string?)request["action"];
            JObject Fail(string error) => new JObject { ["task"] = owner, ["error"] = error };
            var until = (long?)request["deadline"] ?? 0;
            bool Expired() => stop.IsCancellationRequested || connected?.Invoke() == false ||
                until < DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() ||
                until > DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() + 5000;

            if (Expired()) return Fail("expired");
            var current = editor.Current();
            if (current == null || (bool?)current["trusted"] != true) return Fail("restricted");
            var id = current["identity"] as JObject;
            var digest = (string?)request["disk"] ?? "";
            if (id == null || !Regex.IsMatch(owner, @"^\d+\.\d+\z") ||
                !Regex.IsMatch(digest, @"^[0-9a-f]{64}\z") ||
                (string?)request["root"] != (string?)id["root"] ||
                (string?)request["path"] != (string?)id["path"] ||
                (identity != null && !JToken.DeepEquals(identity, id)) ||
                (task != null && task != owner) || (disk != null && disk != digest))
                return Fail("wrong_editor");

            JObject Describe(JObject document, JObject? details = null)
            {
                if (!JToken.DeepEquals(document, editor.Current())) return Fail("changed");
                var reply = details ?? new JObject();
                reply["document"] = document;
                reply["task"] = owner;
                return reply;
            }

            if (action == "ping") return Describe(current);
            if (!editor.DiskMatches(digest)) return Fail("changed");
            if (action == "read")
            {
                var details = editor.Inspect();
                if (Encoding.UTF8.GetByteCount((string?)details["text"] ?? "") > 2097152)
                    return Fail("unsupported");
                task = owner;
                disk = digest;
                identity = (JObject)id.DeepClone();
                last = (JObject)current.DeepClone();
                return Describe(current, details);
            }
            if (last == null || !JToken.DeepEquals(last, current) ||
                !JToken.DeepEquals(current, request["expected"])) return Fail("changed");
            var features = current["features"];
            if (action == "reveal")
            {
                if ((bool?)features?["reveal"] != true || request["line"]?.Type != JTokenType.Integer)
                    return Fail("unsupported");
                var line = (int?)request["line"] ?? 0;
                if (Expired()) return Fail("expired");
                return line > 0 && editor.Reveal(line) ? Describe(current) : Fail("unsupported");
            }
            if (action != "replace") return Fail("unsupported");
            if ((bool?)features?["edit"] != true || (bool?)current["dirty"] != false ||
                request["replacement"]?.Type != JTokenType.String) return Fail("restricted");
            var replacement = (string?)request["replacement"] ?? "";
            var start = (int?)current["selection"]?[0] ?? -1;
            var end = (int?)current["selection"]?[1] ?? -1;
            var before = (string?)editor.Inspect()["text"] ?? "";
            if (start < 0 || end <= start || end > before.Length || replacement.Length > 8192 ||
                before.Substring(start, end - start) == replacement) return Fail("restricted");
            var expected = before.Substring(0, start) + replacement + before.Substring(end);
            last = null;
            if (!JToken.DeepEquals(current, editor.Current()) || !editor.DiskMatches(digest)) return Fail("changed");
            if (Expired()) return Fail("expired");
            if (!editor.Replace(start, end, replacement)) return Fail("unknown");
            var after = editor.Current();
            if (after == null || !JToken.DeepEquals(after["identity"], id) ||
                (long?)after["version"] <= (long?)current["version"] ||
                (bool?)after["dirty"] != true || (bool?)after["trusted"] != true) return Fail("unknown");
            var readback = editor.Inspect();
            return (string?)readback["text"] == expected ? Describe(after, readback) : Fail("unknown");
        }

        // Scope is this buffer only. Test signatures are navigation hints and
        // do not confer execution authority or prove that a test was run.
        internal static JArray Discover(string path, string text)
        {
            var examples = new JArray();
            var ext = Path.GetExtension(path).ToLowerInvariant();
            bool managed = ext == ".cs";
            if (!managed && ext != ".c" && ext != ".cpp" && ext != ".cc" && ext != ".cxx") return examples;
            var attribute = new Regex(@"^\s*\[(?:Fact|Theory|Test|TestCase|TestMethod|DataTestMethod)\b");
            var method = new Regex(@"(?:^|\s)(\w+)\s*\(");
            var native = new Regex(@"^\s*(?:(?:TEST(?:_F|_P)?|TEST_METHOD)\s*\(([^)]{1,120})\)|(?:static\s+)?void\s+(test_\w{1,115})\s*\()");
            bool annotated = false;
            int line = 0;
            using (var reader = new StringReader(text))
            {
                string? source;
                while (examples.Count < 32 && (source = reader.ReadLine()) != null)
                {
                    line++;
                    if (source.Length > 512) { annotated = false; continue; }
                    if (managed && attribute.IsMatch(source))
                    {
                        annotated = true;
                        source = source.Substring(source.LastIndexOf(']') + 1);
                    }
                    if (managed && (!annotated || string.IsNullOrWhiteSpace(source))) continue;
                    annotated = false;
                    var match = (managed ? method : native).Match(source);
                    if (!match.Success) continue;
                    var name = match.Groups[1].Success ? match.Groups[1].Value : match.Groups[2].Value;
                    if (name.Length <= 120) examples.Add(new JObject { ["name"] = name, ["line"] = line });
                }
            }
            return examples;
        }
    }
}
