// This fixed worker alone is compiled. Project texts enter Roslyn's parser
// without a compilation, references, source generators, project or evaluator.
using System;
using System.IO;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

static class Inspector {
    static Diagnostic First(string source, bool audit) {
        var tree = CSharpSyntaxTree.ParseText(source);
        var errors = audit ? tree.GetRoot().GetDiagnostics() : tree.GetDiagnostics();
        foreach (var error in errors)
            if (error.Severity == DiagnosticSeverity.Error) return error;
        return null;
    }

    static int Main() {
        using var request = JsonDocument.Parse(File.ReadAllBytes("sources.json"));
        var input = request.RootElement;
        var audit = input.GetProperty("audit").GetBoolean();
        bool control = First("class Price { int n = 1; }", audit) == null
            && First("class Price { int n = 1 }", audit) != null;
        using var output = new Utf8JsonWriter(Console.OpenStandardOutput());
        output.WriteStartObject();
        output.WriteString("version", input.GetProperty("version").GetString());
        output.WriteBoolean("audit", audit);
        output.WriteBoolean("control", control);
        output.WriteStartArray("files");
        int status = 0;
        foreach (var item in input.GetProperty("files").EnumerateArray()) {
            if (item.GetProperty("format").GetString() != "csharp") return 2;
            var text = item.GetProperty("source").GetString();
            var error = First(text, audit);
            var hash = SHA256.HashData(Encoding.UTF8.GetBytes(text));
            output.WriteStartObject();
            output.WriteNumber("id", item.GetProperty("id").GetInt32());
            output.WriteString("sha256", Convert.ToHexString(hash).ToLowerInvariant());
            output.WriteBoolean("ok", error == null);
            if (error == null) {
                output.WriteNull("error");
            } else {
                // Physical offsets only. A #line directive cannot choose a path.
                var position = error.Location.GetLineSpan().StartLinePosition;
                string message = error.GetMessage(CultureInfo.InvariantCulture);
                output.WriteStartObject("error");
                output.WriteString("code", error.Id);
                output.WriteNumber("line", 1 + position.Line);
                output.WriteNumber("column", 1 + position.Character);
                output.WriteString("message", message.Substring(0, Math.Min(300, message.Length)));
                output.WriteEndObject();
                status = 1;
            }
            output.WriteEndObject();
        }
        output.WriteEndArray();
        output.WriteEndObject();
        output.Flush();
        return status;
    }
}
