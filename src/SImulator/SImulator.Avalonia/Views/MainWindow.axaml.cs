using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;
using SImulator.Implementation;
using SImulator.Implementation.RemoteBoard;
using SImulator.Properties;
using SImulator.ViewModel;
using SImulator.ViewModel.Core;
using System.Net.NetworkInformation;
using System.Net.Sockets;

namespace SImulator.Views;

/// <summary>
/// SImulator control (moderator) window.
/// </summary>
public partial class MainWindow : Window
{
    private readonly DispatcherTimer _seekTimer = new() { Interval = TimeSpan.FromMilliseconds(120) };
    private bool _closeConfirmed;
    private bool _isMediaPlaying;
    private bool _isUpdatingPosition;
    private bool _isNextKeyDown;
    private DateTime _lastSeek;

    public MainWindow()
    {
        InitializeComponent();
        phoneAddress.Text = GetPhoneAddress();
        _seekTimer.Tick += SeekTimer_Tick;
        RemoteBoardServer.MediaStateChanged += OnMediaStateChanged;

        var version = typeof(MainWindow).Assembly.GetName().Version;
        Title = $"SImulator {version?.ToString(3)} (preview)";
        AddHandler(KeyDownEvent, OnKeyDown, RoutingStrategies.Tunnel);
        AddHandler(KeyUpEvent, OnKeyUp, RoutingStrategies.Tunnel);
        AddHandler(PointerPressedEvent, OnPointerPressed, RoutingStrategies.Tunnel);
        Closing += OnClosing;
    }

    /// <summary>
    /// Address of this computer for phones, without the port.
    /// </summary>
    private static string GetPhoneAddress()
    {
        var address = NetworkInterface.GetAllNetworkInterfaces()
            .Where(network => network.OperationalStatus == OperationalStatus.Up && network.NetworkInterfaceType != NetworkInterfaceType.Loopback)
            .Select(network => network.GetIPProperties())
            .OrderByDescending(properties => properties.GatewayAddresses.Count)
            .SelectMany(properties => properties.UnicastAddresses)
            .FirstOrDefault(unicast => unicast.Address.AddressFamily == AddressFamily.InterNetwork)?.Address;

        return address != null ? $"http://{address}:" : AvaloniaResources.NoNetwork + " : ";
    }

    private void RecentPackage_Click(object? sender, RoutedEventArgs e)
    {
        // Read the path first: closing the list clears its bindings
        var path = (sender as Button)?.Tag as string;
        recentFiles.Flyout?.Hide();

        if (path != null && DataContext is MainViewModel main)
        {
            main.SelectPackage.Execute(path);
        }
    }

    private void AddRoundTime_Click(object? sender, RoutedEventArgs e) => (DataContext as MainViewModel)?.Game?.AddRoundTime(300);

    private void AddAnswerTime_Click(object? sender, RoutedEventArgs e) => (DataContext as MainViewModel)?.Game?.AddAnswerTime(10);

    private static void ControlMedia(string action, double value = 0) =>
        (Avalonia.Application.Current as App)?.PlatformManager.ControlMedia(action, value);

    private void SkipBack_Click(object? sender, RoutedEventArgs e) => ControlMedia("skip", -10);

    private void SkipForward_Click(object? sender, RoutedEventArgs e) => ControlMedia("skip", 10);

    private void Restart_Click(object? sender, RoutedEventArgs e) => ControlMedia("restart");

    private void PlayPause_Click(object? sender, RoutedEventArgs e) => ControlMedia(_isMediaPlaying ? "pause" : "resume");

    private void MediaPosition_ValueChanged(object? sender, RangeBaseValueChangedEventArgs e)
    {
        if (_isUpdatingPosition)
        {
            return;
        }

        // Moving the slider produces many values; only the latest one is sent
        _lastSeek = DateTime.UtcNow;
        _seekTimer.Start();
        ShowMediaTime(e.NewValue);
    }

    private void SeekTimer_Tick(object? sender, EventArgs e)
    {
        _seekTimer.Stop();
        ControlMedia("seek", mediaPosition.Value);
    }

    private void OnMediaStateChanged(RemoteBoardServer.MediaState state) => Dispatcher.UIThread.Post(() =>
    {
        _isMediaPlaying = state.Playing;
        mediaBar.IsEnabled = state.Duration > 0;
        playPause.Content = state.Playing ? AvaloniaResources.PauseShort : AvaloniaResources.PlayShort;

        // Do not pull the slider back while the host is moving it
        if (DateTime.UtcNow - _lastSeek < TimeSpan.FromMilliseconds(700))
        {
            return;
        }

        _isUpdatingPosition = true;
        mediaPosition.Maximum = Math.Max(state.Duration, 0.1);
        mediaPosition.Value = state.Position;
        _isUpdatingPosition = false;
        ShowMediaTime(state.Position);
    });

    private void ShowMediaTime(double position) => mediaTime.Text = mediaBar.IsEnabled
        ? $"{FormatTime(position)} / {FormatTime(mediaPosition.Maximum)}"
        : AvaloniaResources.NoMedia;

    private static string FormatTime(double seconds) => TimeSpan.FromSeconds(seconds).ToString(seconds >= 3600 ? @"h\:mm\:ss" : @"m\:ss");

    private void OnKeyDown(object? sender, KeyEventArgs e)
    {
        if (DataContext is MainViewModel main && main.OnKeyboardPressed((GameKey)e.Key))
        {
            e.Handled = true;
            return;
        }

        if (e.Source is TextBox)
        {
            return;
        }

        if (IsNextKey(e.Key) && e.KeyModifiers == KeyModifiers.None && DataContext is MainViewModel { Mode: GameMode.Moderator, Game: { } game })
        {
            e.Handled = true;

            // A held key must not skip several steps
            if (!_isNextKeyDown && game.Next.CanExecute(null))
            {
                _isNextKeyDown = true;
                game.Next.Execute(null);
            }

            return;
        }

        e.Handled = KeyboardHub.OnKeyPressed(e.Key);
    }

    private static bool IsNextKey(Key key) => key is Key.Space or Key.Right;

    private void OnKeyUp(object? sender, KeyEventArgs e)
    {
        if (IsNextKey(e.Key))
        {
            _isNextKeyDown = false;
        }
    }

    /// <summary>
    /// Main game buttons also accept the right and the middle mouse button:
    /// a touchpad pressed with a second finger resting on it sends a right click.
    /// </summary>
    private void OnPointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (e.GetCurrentPoint(this).Properties.PointerUpdateKind is not (PointerUpdateKind.RightButtonPressed or PointerUpdateKind.MiddleButtonPressed)
            || (e.Source as Visual)?.FindAncestorOfType<Button>(true) is not { ClickMode: ClickMode.Press, IsEffectivelyEnabled: true, Command: { } command } button)
        {
            return;
        }

        e.Handled = true;

        if (command.CanExecute(button.CommandParameter))
        {
            command.Execute(button.CommandParameter);
        }
    }

    private async void OnClosing(object? sender, WindowClosingEventArgs e)
    {
        if (_closeConfirmed || DataContext is not MainViewModel main)
        {
            return;
        }

        e.Cancel = true;

        if (await main.RaiseStop())
        {
            _closeConfirmed = true;
            Close();
        }
    }
}
