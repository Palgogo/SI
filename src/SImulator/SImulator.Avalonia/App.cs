using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Themes.Fluent;
using SImulator.Implementation;
using SImulator.ViewModel;
using SImulator.Views;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using Utils;

namespace SImulator;

/// <summary>
/// Avalonia SImulator application.
/// </summary>
internal sealed class App : Application
{
    private readonly AvaloniaPlatformManager _manager = new();

    internal AvaloniaPlatformManager PlatformManager => _manager;

    // Kept in a field so the registrations are not collected
    private readonly List<PosixSignalRegistration> _signals = [];

    private int _signalled;

    internal ViewModel.Model.AppSettings Settings { get; } = SettingsStorage.Load();

    public override void Initialize()
    {
        Name = MainViewModel.ProductName;
        Styles.Add(new FluentTheme());
    }

    public override void OnFrameworkInitializationCompleted()
    {
        UI.Initialize();

        if (Settings.Language != null)
        {
            CultureInfo.CurrentUICulture = CultureInfo.DefaultThreadCurrentUICulture = new CultureInfo(Settings.Language);
        }
        else
        {
            var currentLanguage = CultureInfo.CurrentUICulture.Name;
            Settings.Language = currentLanguage.StartsWith("ru") ? "ru-RU" : "en-US";
            CultureInfo.CurrentUICulture = CultureInfo.DefaultThreadCurrentUICulture = new CultureInfo(Settings.Language);
        }

        // Ports below 1024 require root on macOS
        if (Settings.WebPort < 1024)
        {
            Settings.WebPort = 8080;
        }

        if (ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop)
        {
            // The window must exist before the view model: screens are enumerated through it
            var window = new MainWindow();
            _manager.MainWindow = window;

            var main = new MainViewModel(Settings, _manager);

            if (desktop.Args is { Length: > 0 } args)
            {
                main.PackageSource = new FilePackageSource(args[0]);
            }

            window.DataContext = main;
            desktop.MainWindow = window;
            desktop.ShutdownMode = ShutdownMode.OnMainWindowClose;

            desktop.Exit += (_, _) =>
            {
                _manager.ClearMedia();
                SettingsStorage.Save(Settings);
            };

            HandleSignals(window);
        }

        base.OnFrameworkInitializationCompleted();
    }

    /// <summary>
    /// Ends the app on SIGTERM, SIGINT and SIGHUP. The web hosts of the board and the phone buttons register their own
    /// handlers, which only stop those hosts, so without this a game window ignored kill and logout.
    /// </summary>
    private void HandleSignals(MainWindow window)
    {
        if (OperatingSystem.IsWindows())
        {
            return;
        }

        foreach (var signal in new[] { PosixSignal.SIGTERM, PosixSignal.SIGINT, PosixSignal.SIGHUP })
        {
            _signals.Add(PosixSignalRegistration.Create(signal, context =>
            {
                // The app ends itself, so that settings are saved and the launcher can remove unpacked files
                context.Cancel = true;

                if (Interlocked.Exchange(ref _signalled, 1) == 1)
                {
                    return;
                }

                // Saved before anything else: other signal handlers can end the process before the UI thread runs
                var error = SettingsStorage.Save(Settings);

                if (error != null)
                {
                    Trace.TraceError($"Settings were not saved: {error}");
                }

                Avalonia.Threading.Dispatcher.UIThread.Post(window.CloseWithoutConfirmation);

                // A game that does not stop in time must not keep the process alive
                _ = Task.Delay(TimeSpan.FromSeconds(5)).ContinueWith(_ =>
                {
                    try
                    {
                        _manager.ClearMedia();
                        SettingsStorage.Save(Settings);
                    }
                    finally
                    {
                        Environment.Exit(ExitCode(signal));
                    }
                });
            }));
        }
    }

    private static int ExitCode(PosixSignal signal) => signal switch
    {
        PosixSignal.SIGHUP => 129,
        PosixSignal.SIGINT => 130,
        _ => 143,
    };
}
