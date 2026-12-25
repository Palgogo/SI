using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Windows.Input;
using Utils.Commands;
using Utils.Web;

namespace SImulator.Implementation.RemoteBoard;

/// <summary>
/// Manages the lifetime of the external browser game board and exposes it to the UI.
/// </summary>
public sealed class RemoteBoardHost : INotifyPropertyChanged
{
    /// <summary>
    /// Local port of the board. A second copy of the app needs another one.
    /// </summary>
    private static readonly int Port = int.TryParse(Environment.GetEnvironmentVariable("SIMULATOR_BOARD_PORT"), out var port) ? port : 8090;

    public static RemoteBoardHost Instance { get; } = new();

    private readonly SemaphoreSlim _lock = new(1, 1);
    private RemoteBoardServer? _server;

    /// <summary>
    /// Was the server started only for the sound test, without a game.
    /// </summary>
    private bool _isTestServer;

    /// <summary>
    /// Is the board server running.
    /// </summary>
    public bool IsRunning => _server != null;

    /// <summary>
    /// Board URL (contains the session access token).
    /// </summary>
    public string? Url => _server?.Url;

    /// <summary>
    /// Opens the board in the default browser.
    /// </summary>
    public ICommand Open { get; }

    /// <summary>
    /// Running board server.
    /// </summary>
    internal RemoteBoardServer? Server => _server;

    public event PropertyChangedEventHandler? PropertyChanged;

    /// <summary>
    /// Does the board play the sound test.
    /// </summary>
    public bool IsSoundTest => RemoteBoardServer.IsSoundTest;

    private RemoteBoardHost() => Open = new SimpleCommand(_ => OpenBrowser());

    /// <summary>
    /// Starts or stops the sound test on the board. Without a game the board is opened only for the test.
    /// </summary>
    public async Task ToggleSoundTestAsync()
    {
        var start = !RemoteBoardServer.IsSoundTest;
        RemoteBoardServer.IsSoundTest = start;
        OnPropertyChanged(nameof(IsSoundTest));

        if (start && !RemoteBoardServer.IsAnyRunning)
        {
            await StartAsync(new EmptyInterop(), true);
        }
        else if (!start && _isTestServer)
        {
            _server?.CloseBoard();
            await Task.Delay(300);

            // The game or another test could be started meanwhile
            if (_isTestServer && !RemoteBoardServer.IsSoundTest)
            {
                await StopAsync();
            }
        }
    }

    private sealed class EmptyInterop : IWebInterop
    {
        public event Action<string> SendJsonMessage { add { } remove { } }
    }

    /// <summary>
    /// Starts the board server for the game and opens the board in the browser.
    /// </summary>
    public Task StartAsync(IWebInterop interop)
    {
        RemoteBoardServer.IsSoundTest = false;
        OnPropertyChanged(nameof(IsSoundTest));
        return StartAsync(interop, false);
    }

    private async Task StartAsync(IWebInterop interop, bool isTest)
    {
        await _lock.WaitAsync();

        try
        {
            if (_server != null)
            {
                if (_isTestServer)
                {
                    _server.CloseBoard();
                    await Task.Delay(300);
                }

                await _server.DisposeAsync();
                _server = null;
            }

            _server = await RemoteBoardServer.StartAsync(interop, Port);
            _isTestServer = isTest;
        }
        finally
        {
            _lock.Release();
            OnPropertyChanged(nameof(IsRunning));
            OnPropertyChanged(nameof(Url));
        }

        OpenBrowser();
    }

    /// <summary>
    /// Stops the board server and waits until the port is released.
    /// </summary>
    public async Task StopAsync()
    {
        RemoteBoardServer.IsSoundTest = false;
        OnPropertyChanged(nameof(IsSoundTest));
        await _lock.WaitAsync();

        try
        {
            if (_server != null)
            {
                // The board closes its window itself; without it the browser shows "Connection to SImulator is lost"
                // after every game
                await _server.CloseBoardAsync().WaitAsync(TimeSpan.FromSeconds(1)).ContinueWith(_ => { });
                await _server.DisposeAsync();
                _server = null;
            }
        }
        finally
        {
            _lock.Release();
            OnPropertyChanged(nameof(IsRunning));
            OnPropertyChanged(nameof(Url));
        }
    }

    private void OpenBrowser()
    {
        var url = Url;

        if (url == null)
        {
            return;
        }

        try
        {
            // A launcher may provide its own command that opens the board (e.g. fullscreen on the second monitor)
            var opener = Environment.GetEnvironmentVariable("SIMULATOR_BOARD_OPENER");

            Process.Start(string.IsNullOrEmpty(opener)
                ? new ProcessStartInfo(url) { UseShellExecute = true }
                : new ProcessStartInfo(opener, [url]) { UseShellExecute = false });
        }
        catch (Exception exc)
        {
            Trace.TraceError(exc.ToString());
        }
    }

    private void OnPropertyChanged([CallerMemberName] string? propertyName = null) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
}
