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
    private readonly HashSet<Key> _nextKeysDown = new();
    private DateTime _lastSeek;
    private (bool, bool, bool)? _layout;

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
        AddHandler(PointerMovedEvent, OnPointerMoved, RoutingStrategies.Tunnel);
        Deactivated += (_, _) => _nextKeysDown.Clear();
        Closing += OnClosing;
        SizeChanged += (_, e) => ApplyLayout(e.NewSize);
        ApplyLayout(new Size(Width, Height));
    }

    /// <summary>
    /// Adapts the layout to the window size: a tiling window manager may give the window half of the screen or less.
    /// </summary>
    private void ApplyLayout(Size size)
    {
        var isNarrow = size.Width < 1150;
        var isTiny = size.Width < 640;
        var isShort = size.Height < 640;
        var layout = (isNarrow, isTiny, isShort);

        if (_layout != layout)
        {
            _layout = layout;
            Classes.Set("narrow", isNarrow);
            Classes.Set("tiny", isTiny);
            Classes.Set("short", isShort);

            startPage.Margin = new Thickness(isNarrow || isShort ? 10 : 20);
            gameGrid.Margin = new Thickness(isNarrow || isShort ? 8 : 12);

            var gap = isShort ? 6 : 10;
            topBar.Margin = new Thickness(0, 0, 0, gap);
            mediaBar.Margin = bottomBar.Margin = new Thickness(0, gap, 0, 0);

            // Settings: two columns or one
            settingsGrid.ColumnDefinitions = new ColumnDefinitions(isNarrow ? "*" : "*,20,*");
            Grid.SetColumn(moreSettings, isNarrow ? 0 : 2);
            Grid.SetRow(moreSettings, isNarrow ? 1 : 0);
            moreSettings.Margin = new Thickness(0, isNarrow ? 12 : 0, 0, 0);

            // Players: beside the questions or below them
            var isStacked = isTiny || isNarrow && !isShort;
            var columns = gameGrid.ColumnDefinitions;
            columns[1].Width = new GridLength(isStacked ? 0 : 12);
            columns[2].MinWidth = isStacked ? 0 : isNarrow ? 320 : 380;
            columns[2].Width = isStacked ? new GridLength(0) : new GridLength(10, GridUnitType.Star);
            columns[2].MaxWidth = 440;
            Grid.SetColumn(playersTable, isStacked ? 0 : 2);
            Grid.SetRow(playersTable, isStacked ? 2 : 1);
            playersTable.Margin = new Thickness(0, isStacked ? 8 : 0, 0, 0);

            // Media: the position slider gets its own line
            DockPanel.SetDock(mediaButtons, isTiny ? Dock.Top : Dock.Left);
            mediaButtons.Margin = new Thickness(0, 0, 0, isTiny ? 4 : 0);

            // Timers: beside the main buttons or above them
            bottomBar.ColumnDefinitions = new ColumnDefinitions(isNarrow ? "0,Auto,*" : "*,Auto,Auto");
            Grid.SetColumnSpan(timers, isNarrow ? 3 : 1);
            Grid.SetRow(backButton, isNarrow ? 1 : 0);
            Grid.SetRow(nextButton, isNarrow ? 1 : 0);
            timers.Margin = isNarrow ? new Thickness(0, 0, 0, isShort ? 0 : 6) : new Thickness(0, 0, 20, 0);
        }

        playersTable.MaxHeight = Grid.GetRow(playersTable) == 2 ? Math.Max(120, size.Height * 0.35) : double.PositiveInfinity;
    }

    /// <summary>
    /// Address of this computer for phones, without the port.
    /// </summary>
    private static string GetPhoneAddress()
    {
        try
        {
            var address = NetworkInterface.GetAllNetworkInterfaces()
                .Where(network => network.OperationalStatus == OperationalStatus.Up && network.NetworkInterfaceType != NetworkInterfaceType.Loopback)
                .Select(network => network.GetIPProperties())
                .OrderByDescending(properties => properties.GatewayAddresses.Count)
                .SelectMany(properties => properties.UnicastAddresses)
                .FirstOrDefault(unicast => unicast.Address.AddressFamily == AddressFamily.InterNetwork)?.Address;

            return address != null ? $"http://{address}:" : AvaloniaResources.NoNetwork + " : ";
        }
        catch (NetworkInformationException)
        {
            // The offline host works even when interface enumeration is unavailable.
            return AvaloniaResources.NoNetwork + " : ";
        }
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

    private void SelectionTimePreset_Click(object? sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string value } && int.TryParse(value, out var seconds) && DataContext is MainViewModel main)
        {
            main.Settings.SelectionTime = seconds;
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

            // A held key must not skip several steps, even if Next was disabled on the first press.
            var firstPress = _nextKeysDown.Count == 0;
            _nextKeysDown.Add(e.Key);
            if (firstPress && game.Next.CanExecute(null))
            {
                game.Next.Execute(null);
            }

            return;
        }

        e.Handled = KeyboardHub.OnKeyPressed(e.Key);
    }

    private static bool IsNextKey(Key key) => key is Key.Space or Key.Right;

    private void OnKeyUp(object? sender, KeyEventArgs e)
    {
        // Avalonia buttons can activate on Space release. Consume it before a focused
        // Next Round button sees it, even when focus has changed since KeyDown.
        if (_nextKeysDown.Remove(e.Key)
            || (IsNextKey(e.Key) && e.KeyModifiers == KeyModifiers.None && e.Source is not TextBox
                && DataContext is MainViewModel { Mode: GameMode.Moderator }))
        {
            e.Handled = true;
        }
    }

    private void OnPointerMoved(object? sender, PointerEventArgs e)
    {
        if (e.Pointer.Type == PointerType.Mouse
            && (e.Source as Visual)?.FindAncestorOfType<StageView>(true) != null
            && DataContext is MainViewModel { Mode: GameMode.Moderator, Game: { } game })
        {
            game.ResetQuestionSelectionCountdown();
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

    /// <summary>
    /// Closes the window without asking, for a shutdown requested by the system.
    /// </summary>
    internal void CloseWithoutConfirmation()
    {
        _closeConfirmed = true;
        Close();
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
