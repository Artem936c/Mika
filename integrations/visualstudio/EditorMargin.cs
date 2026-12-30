using System;
using System.ComponentModel.Composition;
using System.Globalization;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using EnvDTE;
using Microsoft.VisualStudio.Shell;
using Microsoft.VisualStudio.Text;
using Microsoft.VisualStudio.Text.Editor;
using Microsoft.VisualStudio.Text.Operations;
using Microsoft.VisualStudio.Text.Tagging;
using Microsoft.VisualStudio.Utilities;

namespace Mika.VisualStudio
{
    [Export(typeof(IWpfTextViewMarginProvider))]
    [Name("MikaEditor")]
    [MarginContainer(PredefinedMarginNames.Bottom)]
    [Order(After = PredefinedMarginNames.HorizontalScrollBar)]
    [ContentType("code")]
    [TextViewRole(PredefinedTextViewRoles.Document)]
    internal sealed class MarginProvider : IWpfTextViewMarginProvider
    {
        [Import(typeof(SVsServiceProvider))]
        internal IServiceProvider Services { get; set; } = null!;
        [Import] internal ITextDocumentFactoryService Documents { get; set; } = null!;
        [Import] internal ITextUndoHistoryRegistry History { get; set; } = null!;
        [Import] internal IViewTagAggregatorFactoryService Tags { get; set; } = null!;

        public IWpfTextViewMargin? CreateMargin(IWpfTextViewHost host, IWpfTextViewMargin container)
        {
            var view = host.TextView;
            if (!Documents.TryGetTextDocument(view.TextBuffer, out var file)) return null;
            return new EditorMargin(view, file, this);
        }
    }

    internal sealed class EditorMargin : IWpfTextViewMargin
    {
        private readonly StackPanel panel = new StackPanel { Orientation = Orientation.Horizontal };
        private readonly Button button = new Button { Content = "Mika", Padding = new Thickness(7, 1, 7, 1) };
        private readonly PasswordBox code = new PasswordBox { Width = 170, MaxLength = 38, Visibility = Visibility.Collapsed };
        private readonly CheckBox trusted = new CheckBox {
            Content = Label("I trust this solution", "Я доверяю этому решению"),
            Visibility = Visibility.Collapsed, Margin = new Thickness(5, 2, 5, 2)
        };
        private string? solution;
        private readonly TextBlock message = new TextBlock { Margin = new Thickness(5, 2, 5, 2) };
        private readonly IWpfTextView view;
        private readonly ITextDocument file;
        private readonly MarginProvider services;
        private CancellationTokenSource? connection;
        private static string Label(string en, string ru) =>
            CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "ru" ? ru : en;

        internal EditorMargin(IWpfTextView view, ITextDocument file, MarginProvider services)
        {
            this.view = view;
            this.file = file;
            this.services = services;
            code.ToolTip = Label("One-time code from Mika", "Одноразовый код из Мики");
            button.ToolTip = Label("Pair this tab in a trusted solution", "Подключить вкладку в доверенном решении");
            button.Click += Click;
            panel.Children.Add(button);
            panel.Children.Add(code);
            panel.Children.Add(trusted);
            panel.Children.Add(message);
            view.Closed += OnClosed;
        }

        private async void Click(object sender, RoutedEventArgs args)
        {
            if (connection != null) { connection.Cancel(); return; }
            CancellationTokenSource? stop = null;
            try
            {
                if (!(services.Services.GetService(typeof(DTE)) is DTE dte) || !dte.Solution.IsOpen ||
                    string.IsNullOrWhiteSpace(dte.Solution.FullName)) throw new InvalidOperationException();
                if (code.Visibility != Visibility.Visible || dte.Solution.FullName != solution)
                {
                    solution = dte.Solution.FullName;
                    button.Content = Label("Pair", "Подключить");
                    message.Text = solution;
                    code.Clear();
                    code.Visibility = Visibility.Visible;
                    trusted.Visibility = Visibility.Visible;
                    trusted.IsChecked = false;
                    code.Focus();
                    return;
                }
                if (trusted.IsChecked != true || solution == null) return;
                var invitation = Connection.Parse(code.Password);
                stop = connection = new CancellationTokenSource();
                code.Clear();
                code.Visibility = trusted.Visibility = Visibility.Collapsed;
                button.Content = Label("Disconnect", "Отключить");
                message.Text = Label("Checking editor…", "Сверяю вкладку…");
                using (var editor = new VisualStudioEditor(view, file, services.History, services.Tags, dte, solution))
                {
                    var session = new EditorSession(editor);
                    await Connection.Run(invitation, stop.Token, (request, cancel, connected) =>
                        panel.Dispatcher.InvokeAsync(() =>
                        {
                            var reply = session.Handle(request, cancel, connected);
                            if (reply["document"] != null)
                                message.Text = Label("Mika · local", "Мика · локально");
                            return reply;
                        }, DispatcherPriority.Normal, cancel).Task);
                }
            }
            catch (Exception) when (stop?.IsCancellationRequested != true)
            {
                code.Clear();
                trusted.IsChecked = false;
                solution = null;
                message.Text = Label("Session ended. Check the tab and code.", "Связь закрыта. Проверь вкладку и код.");
            }
            catch (Exception) when (stop?.IsCancellationRequested == true) { }
            finally
            {
                if (stop != null)
                {
                    if (stop.IsCancellationRequested) message.Text = "";
                    code.Clear();
                    code.Visibility = trusted.Visibility = Visibility.Collapsed;
                    trusted.IsChecked = false;
                    solution = null;
                    button.Content = "Mika";
                    stop.Dispose();
                    connection = null;
                }
            }
        }

        private void OnClosed(object sender, EventArgs args) => Dispose();
        public FrameworkElement VisualElement => panel;
        public bool Enabled => true;
        public double MarginSize => panel.ActualHeight;
        public ITextViewMargin? GetTextViewMargin(string name) => name == "MikaEditor" ? this : null;
        public void Dispose()
        {
            view.Closed -= OnClosed;
            button.Click -= Click;
            connection?.Cancel();
            code.Clear();
        }
    }
}
