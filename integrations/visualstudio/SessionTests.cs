using System;
using System.Linq;
using System.IO;
using System.Threading.Tasks;
using System.Threading;
using Newtonsoft.Json.Linq;
using Mika.VisualStudio;

internal static class SessionTests
{
    private sealed class Fake : IEditor
    {
        public string Text = "int held = 0;";
        public int Replaced, Revealed;
        public bool SameDisk = true;
        public JObject Document = new JObject {
            ["identity"] = new JObject {
                ["product"] = "visual_studio", ["pid"] = 19, ["window"] = "h123",
                ["root"] = @"D:\app", ["path"] = @"D:\app\source.cpp",
                ["solution"] = new JObject {
                    ["solution"] = @"D:\app\Test.sln", ["project"] = @"D:\app\Demo.vcxproj",
                    ["configuration"] = "Debug", ["platform"] = "x64", ["process"] = 101,
                    ["project_configuration"] = "Debug", ["project_platform"] = "x64"
                }
            },
            ["version"] = 4, ["dirty"] = false, ["trusted"] = true,
            ["selection"] = new JArray(4, 8),
            ["features"] = new JObject {
                ["edit"] = true, ["reveal"] = true, ["diagnostics"] = true, ["tests"] = false, ["debug"] = false
            }
        };
        public JObject? Current() => (JObject)Document.DeepClone();
        public bool DiskMatches(string digest) => SameDisk;
        public JObject Inspect() => new JObject {
            ["text"] = Text, ["diagnostics"] = new JArray(), ["tests"] = new JArray()
        };
        public bool Reveal(int line) { Revealed++; return line == 1; }
        public bool Replace(int start, int end, string value)
        {
            Replaced++;
            Text = Text.Substring(0, start) + value + Text.Substring(end);
            Document["dirty"] = true;
            Document["version"] = 5;
            return true;
        }
    }

    private static void Check(bool ok, string label)
    {
        if (!ok) throw new InvalidOperationException(label);
    }

    // Only in the portable tests executable. The Windows extension never
    // obtains an invitation or path from the environment.
    static int Paired()
    {
        var code = Environment.GetEnvironmentVariable("MIKA_PAIR_CODE") ?? throw new InvalidOperationException();
        var root = Environment.GetEnvironmentVariable("MIKA_FIXTURE") ?? throw new InvalidOperationException();
        var mock = new Fake { Text = "int held = 0;\n" };
        var identity = mock.Document["identity"]!;
        identity["root"] = root;
        identity["path"] = Path.Combine(root, "source.cpp");
        identity["solution"]!["solution"] = Path.Combine(root, "Demo.sln");
        identity["solution"]!["project"] = Path.Combine(root, "Demo.vcxproj");
        var packaged = Environment.GetEnvironmentVariable("MIKA_TEST_PACKAGED") == "1";
        try
        {
            if (packaged) Packaged.Run(code, mock).GetAwaiter().GetResult();
            else
            {
                var session = new EditorSession(mock);
                Connection.Run(Connection.Parse(code), CancellationToken.None, (request, stop, connected) =>
                    Task.FromResult(session.Handle(request, stop, connected))).GetAwaiter().GetResult();
            }
        }
        catch (EndOfStreamException)
        {
            Check(mock.Replaced == 1 && mock.Revealed == 1 && mock.Text == "int seen = 0;\n", "paired exercise");
            if (packaged) Console.WriteLine("MIKA_PACKAGE_OK visual_studio");
            return 0;
        }
        return 1;
    }

    static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--paired") return Paired();
        foreach (var name in new[] { "configuration", "platform", "solution", "project", "project_configuration", "project_platform", "process" })
        {
            var editor = new Fake();
            var session = new EditorSession(editor);
            var read = Request("read");
            var view = session.Handle(read, CancellationToken.None);
            Check((string?)view["text"] == editor.Text, "initial read");
            var expected = view["document"];
            editor.Document["identity"]!["solution"]![name] = "changed";
            Check(session.Handle(read, CancellationToken.None)["error"] != null, "changed " + name);
            var write = Request("replace");
            write["expected"] = expected;
            write["replacement"] = "seen";
            Check(session.Handle(write, CancellationToken.None)["error"] != null && editor.Replaced == 0, name);
        }
        var file = new Fake();
        var live = new EditorSession(file);
        var first = live.Handle(Request("read"), CancellationToken.None);
        var job = Request("reveal");
        job["line"] = 1;
        job["expected"] = first["document"];
        Check(live.Handle(job, CancellationToken.None)["error"] == null && file.Revealed == 1, "reveal");
        job["action"] = "replace";
        job["replacement"] = "seen";
        file.SameDisk = false;
        Check(live.Handle(job, CancellationToken.None)["error"] != null, "changed disk");
        file.SameDisk = true;
        Check(live.Handle(job, new CancellationToken(true))["error"] != null, "revocation");
        int checks = 0;
        var dropped = new EditorSession(file);
        dropped.Handle(Request("read"), CancellationToken.None);
        Check(dropped.Handle(job, CancellationToken.None, () => ++checks == 1)["error"] != null &&
            checks > 1 && file.Replaced == 0, "disconnected on UI dispatch");
        Check(dropped.Handle(job, CancellationToken.None)["error"] != null && file.Replaced == 0, "grant spent");
        file.Document["selection"] = new JArray(0, 3);
        Check(live.Handle(job, CancellationToken.None)["error"] != null, "selection");
        file.Document["selection"] = new JArray(4, 8);
        var result = live.Handle(job, CancellationToken.None);
        Check((string?)result["text"] == "int seen = 0;" && file.Replaced == 1, "exact edit");
        Check(live.Handle(job, CancellationToken.None)["error"] != null && file.Replaced == 1, "replay");
        var dirty = live.Handle(Request("read"), CancellationToken.None);
        job["expected"] = dirty["document"];
        Check(live.Handle(job, CancellationToken.None)["error"] != null && file.Replaced == 1, "dirty buffer");
        Check(EditorSession.Discover("file.cs", "[Fact]\npublic void Hold() {}").Count == 1, "C# test");
        Check(EditorSession.Discover("file.cpp", "TEST(Hold, Press) {}").Count == 1, "C++ test");
        Check(EditorSession.Discover("file.c", "void test_hold(void) {}").Count == 1, "C test");
        var code = Connection.Parse("54321-" + new string('a', 32));
        Check(code.Port == 54321 && code.Key.Length == 16, "pair code");
        var tag = Connection.Sign(code.Key, new byte[32], (byte)'I', 1, new byte[] {1,2,3});
        Check(tag.SequenceEqual(Convert.FromHexString("e97069ae810d7d61f3e4a2681d0e4b25748310517c095629f1727348cda3eb36")), "wire interoperability");
        Console.WriteLine("Visual Studio session tests passed, including solution/platform changes, dirty edits, C#, C, C++ and wire format.");
        return 0;
    }

    static JObject Request(string action) => new JObject {
        ["action"] = action, ["task"] = "8.3", ["root"] = @"D:\app", ["path"] = @"D:\app\source.cpp",
        ["disk"] = new string('e',64), ["deadline"] = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds() + 4000
    };
}
