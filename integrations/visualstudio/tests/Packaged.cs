// Test code only. Exercise the assembly shipped inside the VSIX with a
// synthetic IEditor. The extension never needs a reference to this project.
using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using Mika.VisualStudio;
using Newtonsoft.Json.Linq;

public class TestPort : DispatchProxy
{
    internal IEditor Target { private get; set; } = null!;
    protected override object? Invoke(MethodInfo? method, object?[]? args)
        => typeof(IEditor).GetMethod(method!.Name)!.Invoke(Target, args);
}

internal static class Packaged
{
    private static Assembly Release()
    {
        string root = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../../.."));
        using var archive = ZipFile.OpenRead(Path.Combine(root, "mika-visualstudio.vsix"));
        var entry = archive.Entries.Single(e => e.FullName == "MikaBridge.dll");
        var local = File.ReadAllBytes(Path.Combine(root, "bin/Release/net472/MikaBridge.dll"));
        if (entry.Length != local.Length || local.Length > 1024 * 1024)
            throw new InvalidDataException("Build and verify the Release VSIX first");
        using var stream = entry.Open();
        var shipped = new byte[local.Length];
        stream.ReadExactly(shipped);
        if (stream.ReadByte() != -1 || !shipped.SequenceEqual(local))
            throw new InvalidDataException("Release assembly mismatch");
        return Assembly.Load(shipped);
    }

    internal static Task Run(string code, IEditor editor)
    {
        // The adapter and protocol are internal to the extension. Bind them
        // here without changing the public API or shipping a test facility.
        var release = Release();
        Type Part(string name) => release.GetType("Mika.VisualStudio." + name, true)!;
        const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic;
        const BindingFlags Static = BindingFlags.Static | BindingFlags.NonPublic;
        var port = (TestPort)DispatchProxy.Create(Part("IEditor"), typeof(TestPort));
        port.Target = editor;
        var session = Part("EditorSession").GetConstructors(Instance).Single().Invoke(new object[] { port });
        var handle = Part("EditorSession").GetMethod("Handle", Instance)!
            .CreateDelegate<Func<JObject, CancellationToken, Func<bool>, JObject>>(session);
        var connection = Part("Connection");
        var invitation = connection.GetMethod("Parse", Static)!.Invoke(null, new object[] { code })!;
        Func<JObject, CancellationToken, Func<bool>, Task<JObject>> dispatch =
            (request, stop, live) => Task.FromResult(handle(request, stop, live));
        return (Task)connection.GetMethod("Run", Static)!
            .Invoke(null, new object[] { invitation, CancellationToken.None, dispatch })!;
    }
}
