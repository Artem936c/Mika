using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using EnvDTE;
using EnvDTE80;
using EnvDTE90a;
using Microsoft.VisualStudio.Text;
using Microsoft.VisualStudio.Text.Editor;
using Microsoft.VisualStudio.Text.Operations;
using Microsoft.VisualStudio.Text.Tagging;
using Newtonsoft.Json.Linq;
using Process = System.Diagnostics.Process;

namespace Mika.VisualStudio
{
    internal sealed class VisualStudioEditor : IEditor, IDisposable
    {
        private readonly IWpfTextView view;
        private readonly ITextDocument file;
        private readonly ITextUndoHistoryRegistry history;
        private readonly ITagAggregator<IErrorTag> tags;
        private readonly DTE dte;
        private readonly string approvedSolution;
        private readonly string window = Guid.NewGuid().ToString("N");
        private readonly int pid = Process.GetCurrentProcess().Id;

        internal VisualStudioEditor(IWpfTextView view, ITextDocument file,
            ITextUndoHistoryRegistry history, IViewTagAggregatorFactoryService factory, DTE dte, string approvedSolution)
        {
            this.view = view;
            this.file = file;
            this.history = history;
            this.dte = dte;
            this.approvedSolution = approvedSolution;
            tags = factory.CreateTagAggregator<IErrorTag>(view);
        }

        public void Dispose() => tags.Dispose();

        private static string Full(string path)
        {
            if (path.Length < 4 || path[1] != ':' || path[2] != '\\' || path.Substring(2).Contains(":"))
                throw new InvalidDataException();
            return Path.GetFullPath(path);
        }

        private static bool InFolder(string root, string path) =>
            path.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);

        private int? DebugProcess()
        {
            try
            {
                var debugger = dte.Debugger;
                if (debugger.CurrentMode == dbgDebugMode.dbgBreakMode &&
                    debugger.CurrentStackFrame is StackFrame2 frame &&
                    string.Equals(frame.FileName, file.FilePath, StringComparison.OrdinalIgnoreCase))
                    return debugger.CurrentProcess.ProcessID;
            }
            catch (COMException) { }
            return null;
        }

        public JObject? Current()
        {
            view.VisualElement.Dispatcher.VerifyAccess();
            if (view.IsClosed || !view.VisualElement.IsVisible || !dte.Solution.IsOpen ||
                view.TextBuffer != file.TextBuffer || view.Selection.Mode != TextSelectionMode.Stream ||
                view.Selection.Start.IsInVirtualSpace || view.Selection.End.IsInVirtualSpace ||
                view.Selection.SelectedSpans.Count != 1 || view.TextSnapshot.Length > 2097152) return null;
            var active = dte.ActiveDocument;
            var path = Full(file.FilePath);
            if (active == null || !string.Equals(Full(active.FullName), path, StringComparison.OrdinalIgnoreCase)) return null;
            var solution = Full(dte.Solution.FullName);
            if (solution != approvedSolution) return null;
            var root = Path.GetDirectoryName(solution);
            var project = active.ProjectItem?.ContainingProject;
            if (string.IsNullOrEmpty(root) || project?.ConfigurationManager?.ActiveConfiguration == null ||
                !(dte.Solution.SolutionBuild.ActiveConfiguration is SolutionConfiguration2 config)) return null;
            var projectConfig = project.ConfigurationManager.ActiveConfiguration;
            var source = Full(project.FullName);
            if (!InFolder(root, source) || !InFolder(root, path)) return null;
            var selection = view.Selection.StreamSelectionSpan.SnapshotSpan;
            if (selection.Snapshot != view.TextSnapshot) return null;
            var canEdit = !active.ReadOnly && !view.TextBuffer.IsReadOnly(selection.Span) &&
                view.TextBuffer.CheckEditAccess() && history.TryGetHistory(view.TextBuffer, out _);
            return new JObject {
                ["identity"] = new JObject {
                    ["product"] = "visual_studio", ["pid"] = pid,
                    ["window"] = window + "-" + dte.ActiveWindow.HWnd.ToString("X"),
                    ["root"] = root, ["path"] = path,
                    ["solution"] = new JObject {
                        ["solution"] = solution, ["project"] = source, ["configuration"] = config.Name,
                        ["platform"] = config.PlatformName,
                        ["project_configuration"] = projectConfig.ConfigurationName,
                        ["project_platform"] = projectConfig.PlatformName,
                        ["process"] = DebugProcess()
                    }
                },
                ["version"] = view.TextSnapshot.Version.VersionNumber,
                ["dirty"] = file.IsDirty || !active.Saved, ["trusted"] = true,
                ["selection"] = new JArray(selection.Start.Position, selection.End.Position),
                ["features"] = new JObject {
                    ["reveal"] = true, ["edit"] = canEdit, ["diagnostics"] = true,
                    ["tests"] = false, ["debug"] = false
                }
            };
        }

        public bool DiskMatches(string digest)
        {
            var path = Full(file.FilePath);
            for (var item = new FileInfo(path).Directory; item != null; item = item.Parent)
                if ((item.Attributes & FileAttributes.ReparsePoint) != 0) return false;
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) return false;
            using (var stream = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read))
            using (var sha = SHA256.Create())
            {
                if (stream.Length > 2097152) return false;
                return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant() == digest;
            }
        }

        public JObject Inspect()
        {
            var snapshot = view.TextSnapshot;
            var text = snapshot.GetText();
            var diagnostics = new JArray();
            foreach (var row in tags.GetTags(new SnapshotSpan(snapshot, 0, snapshot.Length)).Take(32))
            {
                var spans = row.Span.GetSpans(snapshot);
                if (spans.Count != 1) continue;
                var message = row.Tag.ToolTipContent as string ?? row.Tag.ErrorType;
                diagnostics.Add(new JObject {
                    ["line"] = spans[0].Start.GetContainingLine().LineNumber + 1,
                    ["error"] = row.Tag.ErrorType.IndexOf("error", StringComparison.OrdinalIgnoreCase) >= 0,
                    ["message"] = message.Substring(0, Math.Min(message.Length, 512))
                });
            }
            var data = new JObject {
                ["text"] = text, ["diagnostics"] = diagnostics,
                ["tests"] = EditorSession.Discover(file.FilePath, text)
            };
            int? process = DebugProcess();
            if (process.HasValue && !file.IsDirty && dte.ActiveDocument.Saved)
            {
                var frames = new JArray();
                try
                {
                    int seen = 0;
                    foreach (StackFrame frame in dte.Debugger.CurrentThread.StackFrames)
                    {
                        if (frames.Count == 12 || ++seen > 64) break;
                        if (frame is StackFrame2 site &&
                            string.Equals(site.FileName, file.FilePath, StringComparison.OrdinalIgnoreCase) &&
                            site.LineNumber > 0 && site.LineNumber <= snapshot.LineCount)
                            frames.Add(new JObject { ["line"] = site.LineNumber, ["name"] = site.FunctionName });
                    }
                    if (frames.Count != 0) data["stack"] = new JObject { ["pid"] = process.Value, ["frames"] = frames };
                }
                catch (COMException) { /* No stack is safer than a different thread. */ }
            }
            return data;
        }

        public bool Reveal(int line)
        {
            var snapshot = view.TextSnapshot;
            if (line < 1 || line > snapshot.LineCount) return false;
            view.ViewScroller.EnsureSpanVisible(snapshot.GetLineFromLineNumber(line - 1).Extent);
            return true;
        }

        public bool Replace(int start, int end, string value)
        {
            var buffer = view.TextBuffer;
            var before = view.TextSnapshot;
            var selected = view.Selection.StreamSelectionSpan.SnapshotSpan;
            if (selected.Snapshot != before || selected.Start.Position != start || selected.End.Position != end ||
                file.IsDirty || !buffer.CheckEditAccess() || buffer.IsReadOnly(selected.Span) ||
                !history.TryGetHistory(buffer, out var undo)) return false;
            using (var transaction = undo.CreateTransaction("Mika"))
            using (var edit = buffer.CreateEdit())
            {
                if (edit.Snapshot != before || !edit.Replace(selected.Span, value) || edit.HasFailedChanges) return false;
                var after = edit.Apply();
                if (edit.Canceled || after.Version.VersionNumber <= before.Version.VersionNumber) return false;
                transaction.Complete();
                return true;
            }
        }
    }
}
