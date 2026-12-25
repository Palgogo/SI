using Avalonia;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Threading;
using SImulator.Implementation;
using SImulator.Implementation.RemoteBoard;
using SImulator.Properties;
using SImulator.ViewModel.Model;
using System.ComponentModel;

namespace SImulator.Views;

/// <summary>
/// Board volume and sound test. The data context is <see cref="AppSettings" />.
/// </summary>
public partial class SoundPanel : UserControl
{
    private readonly DispatcherTimer _outputTimer = new() { Interval = TimeSpan.FromSeconds(3) };
    private AppSettings? _settings;

    public SoundPanel()
    {
        InitializeComponent();
        _outputTimer.Tick += (_, _) => UpdateOutput();
        UpdateButton();
    }

    protected override void OnDataContextChanged(EventArgs e)
    {
        base.OnDataContextChanged(e);

        if (_settings != null)
        {
            _settings.PropertyChanged -= Settings_PropertyChanged;
        }

        _settings = DataContext as AppSettings;

        if (_settings != null)
        {
            _settings.PropertyChanged += Settings_PropertyChanged;
            RemoteBoardServer.Volume = _settings.BoardVolume / 100.0;
        }
    }

    protected override void OnAttachedToVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnAttachedToVisualTree(e);
        RemoteBoardHost.Instance.PropertyChanged += Host_PropertyChanged;
        UpdateButton();
        _outputTimer.Start();
        Dispatcher.UIThread.Post(UpdateOutput, DispatcherPriority.Background);
    }

    protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnDetachedFromVisualTree(e);
        RemoteBoardHost.Instance.PropertyChanged -= Host_PropertyChanged;
        _outputTimer.Stop();
    }

    private void Settings_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(AppSettings.BoardVolume) && _settings != null)
        {
            RemoteBoardServer.Volume = _settings.BoardVolume / 100.0;
        }
    }

    private void Host_PropertyChanged(object? sender, PropertyChangedEventArgs e) => Dispatcher.UIThread.Post(UpdateButton);

    private void UpdateButton() =>
        testButton.Content = RemoteBoardHost.Instance.IsSoundTest ? AvaloniaResources.SoundTestStop : AvaloniaResources.SoundTestStart;

    private async void Test_Click(object? sender, RoutedEventArgs e)
    {
        try
        {
            await RemoteBoardHost.Instance.ToggleSoundTestAsync();
        }
        catch (Exception exc)
        {
            output.Text = exc.Message;
        }
    }

    private async void UpdateOutput()
    {
        // The settings page stays in the window during the game
        if (!IsEffectivelyVisible)
        {
            return;
        }

        var sound = await SystemSound.GetOutputAsync();
        output.IsVisible = sound != null;

        if (sound != null)
        {
            var isQuiet = sound.IsMuted || sound.Volume < 50;
            output.Text = string.Format(sound.IsMuted ? AvaloniaResources.SoundOutputMuted : AvaloniaResources.SoundOutput, sound.Name, sound.Volume);
            output.FontWeight = isQuiet ? FontWeight.SemiBold : FontWeight.Normal;
            output.Foreground = isQuiet ? Brushes.OrangeRed : null;

            if (!isQuiet)
            {
                output.ClearValue(TextBlock.ForegroundProperty);
            }
        }
    }
}
