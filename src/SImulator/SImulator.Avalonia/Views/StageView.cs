using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Data;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using SIPackages;
using SIPackages.Core;
using Avalonia.Media.TextFormatting;
using SImulator.Properties;
using SImulator.ViewModel;
using SIUI.ViewModel;
using System.ComponentModel;

namespace SImulator.Views;

/// <summary>
/// Shows the moderator view of the current game stage (round table, question, final etc.).
/// </summary>
internal sealed class StageView : ContentControl
{
    private const double MaxThemeFontSize = 18;
    private const double MinThemeFontSize = 7;

    private GameViewModel? _game;
    private TableInfoViewModel? _localInfo;

    public StageView() => DataContextChanged += (_, _) => Attach(DataContext as GameViewModel);

    private void Attach(GameViewModel? game)
    {
        if (_localInfo != null)
        {
            _localInfo.PropertyChanged -= LocalInfo_PropertyChanged;
            _localInfo.AnswerOptions.PropertyChanged -= Options_PropertyChanged;
        }

        _game = game;
        _localInfo = game?.LocalInfo;

        if (_localInfo != null)
        {
            _localInfo.PropertyChanged += LocalInfo_PropertyChanged;
            _localInfo.AnswerOptions.PropertyChanged += Options_PropertyChanged;
        }

        Rebuild();
    }

    private void LocalInfo_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(TableInfoViewModel.TStage) or nameof(TableInfoViewModel.LayoutMode))
        {
            Avalonia.Threading.Dispatcher.UIThread.Post(Rebuild);
        }
    }

    private void Options_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        // LayoutMode can stay AnswerOptions throughout a transition. Rebuild when the actual
        // option set arrives as well, including when the UI dispatcher sees the layout first.
        if (e.PropertyName == nameof(AnswerOptionsViewModel.Options))
        {
            Avalonia.Threading.Dispatcher.UIThread.Post(Rebuild);
        }
    }

    private void Rebuild()
    {
        if (_game == null || _localInfo == null)
        {
            Content = null;
            return;
        }

        Content = _localInfo.TStage switch
        {
            TableStage.Sign => Hint(Properties.Resources.HintIntro),
            TableStage.GameThemes => Hint(Properties.Resources.HintGameThemes),
            TableStage.Round => BoundHint(_game, nameof(GameViewModel.ActiveRoundName)),
            TableStage.RoundTable => RoundTable(_localInfo),
            TableStage.Final => FinalTable(_localInfo),
            TableStage.Special => Special(_game),
            TableStage.Question => Question(_game, _localInfo),
            TableStage.QuestionPrice or TableStage.Theme => BoundHint(_localInfo, nameof(TableInfoViewModel.Text)),
            _ => Hint(Properties.Resources.HintBeforeStart),
        };
    }

    private static TextBlock Hint(string text) => new()
    {
        Text = text,
        TextWrapping = TextWrapping.Wrap,
        TextAlignment = TextAlignment.Center,
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(30),
        FontSize = 24,
    };

    private static TextBlock BoundHint(object source, string path)
    {
        var text = Hint("");
        text.Bind(TextBlock.TextProperty, new Binding(path) { Source = source });
        return text;
    }

    private static Control RoundTable(TableInfoViewModel info)
    {
        var grid = new UniformGrid { Columns = 1 };

        foreach (var theme in info.RoundInfo)
        {
            var row = new Grid { ColumnDefinitions = new ColumnDefinitions("2*,5*") };
            var name = new TextBlock
            {
                Text = theme.Name,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                FontSize = MaxThemeFontSize,
                FontWeight = FontWeight.SemiBold,
                Margin = new Thickness(2),
            };

            row.Children.Add(name);
            row.SizeChanged += (_, e) => FitText(name, e.NewSize.Width * 2 / 7 - 8, e.NewSize.Height - 8);

            var questions = new UniformGrid { Rows = 1 };
            Grid.SetColumn(questions, 1);

            foreach (var question in theme.Questions)
            {
                var button = new Button
                {
                    // On press: the pointer of a touchpad may slip off the button before the release
                    ClickMode = ClickMode.Press,
                    Command = info.SelectQuestion,
                    CommandParameter = question,
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Center,
                    VerticalContentAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(2),
                    Padding = new Thickness(1, 2),
                    MinHeight = 0,
                    FontSize = 26,
                    FontWeight = FontWeight.Bold,
                };

                // Long rows make the buttons narrow: shrink the price instead of cutting it
                var price = new TextBlock();
                button.Content = new Viewbox { Child = price, StretchDirection = StretchDirection.DownOnly };

                void update()
                {
                    var available = question.Price != QuestionInfoViewModel.InvalidPrice;
                    price.Text = available ? question.Price.ToString() : "";
                    AutomationProperties.SetName(button, price.Text);
                    button.IsEnabled = available;
                }

                update();
                question.PropertyChanged += (_, _) => Avalonia.Threading.Dispatcher.UIThread.Post(update);
                questions.Children.Add(button);
            }

            row.Children.Add(questions);
            grid.Children.Add(row);
        }

        return grid;
    }

    /// <summary>
    /// Selects the largest font size at which the whole text fits and no word is broken.
    /// The caller leaves a few units free: with a fractional screen scale the block rounds its size and drops the last line.
    /// </summary>
    private static void FitText(TextBlock block, double width, double height)
    {
        if (width <= 0 || height <= 0 || string.IsNullOrEmpty(block.Text))
        {
            return;
        }

        var typeface = new Typeface(block.FontFamily, block.FontStyle, block.FontWeight);
        var size = MaxThemeFontSize;

        for (; size > MinThemeFontSize; size--)
        {
            using var layout = new TextLayout(block.Text, typeface, size, null, textWrapping: TextWrapping.WrapWithOverflow, maxWidth: width);

            if (layout.Height <= height && layout.WidthIncludingTrailingWhitespace <= width)
            {
                break;
            }
        }

        block.FontSize = size;
    }

    private static Control FinalTable(TableInfoViewModel info)
    {
        var panel = new StackPanel { Margin = new Thickness(5) };

        foreach (var theme in info.RoundInfo)
        {
            var button = new Button
            {
                // On press: the pointer of a touchpad may slip off the button before the release
                ClickMode = ClickMode.Press,
                Command = info.SelectTheme,
                CommandParameter = theme,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                FontSize = 20,
                Margin = new Thickness(0, 3),
            };

            void update()
            {
                var available = !string.IsNullOrEmpty(theme.Name);
                button.Content = new TextBlock { Text = available ? theme.Name : "", TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center };
                AutomationProperties.SetName(button, available ? theme.Name : "");
                button.IsEnabled = available;
            }

            update();
            theme.PropertyChanged += (_, _) => Avalonia.Threading.Dispatcher.UIThread.Post(update);
            panel.Children.Add(button);
        }

        return new ScrollViewer { Content = panel };
    }

    private static Control Special(GameViewModel game)
    {
        var panel = new StackPanel();
        var type = new TextBlock { FontSize = 16, FontWeight = FontWeight.Bold, TextWrapping = TextWrapping.Wrap };
        type.Bind(TextBlock.TextProperty, new Binding(nameof(GameViewModel.ActiveQuestionTypeName)) { Source = game });
        panel.Children.Add(type);

        foreach (var parameter in game.ActiveQuestionParameters)
        {
            panel.Children.Add(new TextBlock { Text = $"{parameter.Key}: {parameter.Value}" });
        }

        return panel;
    }

    private static Control Question(GameViewModel game, TableInfoViewModel info)
    {
        var panel = new StackPanel { Margin = new Thickness(5), Spacing = 4 };

        var themeComments = new TextBlock { TextWrapping = TextWrapping.Wrap, FontStyle = FontStyle.Italic };
        themeComments.Bind(TextBlock.TextProperty, new Binding(nameof(GameViewModel.ThemeComments)) { Source = game });
        themeComments.Bind(IsVisibleProperty, new Binding(nameof(GameViewModel.ThemeComments)) { Source = game, Converter = Converters.NotEmpty });
        panel.Children.Add(themeComments);

        panel.Children.Add(new TextBlock { Text = Properties.Resources.Question, Foreground = Brushes.Gray });

        var content = new ItemsControl();
        content.Bind(ItemsControl.ItemsSourceProperty, new Binding(nameof(GameViewModel.ContentItems)) { Source = game });
        content.ItemTemplate = new Avalonia.Controls.Templates.FuncDataTemplate<ContentItem>((item, _) =>
            item == null ? new TextBlock() : HostContent(game, item));
        panel.Children.Add(content);

        // The board is display only, so the host picks the option a player named here: any option, not only the right one
        if (info.LayoutMode == LayoutMode.AnswerOptions && info.AnswerOptions.Options.Length > 0)
        {
            panel.Children.Add(new TextBlock { Text = Properties.Resources.AnswerOptions, Foreground = Brushes.Gray, Margin = new Thickness(0, 8, 0, 0) });
            panel.Children.Add(AnswerOptions(game, info));
        }

        panel.Children.Add(new TextBlock { Text = Properties.Resources.Answer, Foreground = Brushes.Gray, Margin = new Thickness(0, 8, 0, 0) });

        var answers = new TextBlock { TextWrapping = TextWrapping.Wrap, FontWeight = FontWeight.SemiBold, FontSize = 24 };
        answers.Bind(TextBlock.TextProperty, new Binding(nameof(GameViewModel.HostQuestionAnswers)) { Source = game, Converter = Converters.JoinLines });
        panel.Children.Add(answers);

        var notes = new StackPanel { Spacing = 3, Margin = new Thickness(0, 8, 0, 0) };
        notes.Children.Add(new TextBlock { Text = AvaloniaResources.HostPrivateNotes, Foreground = Brushes.Gray });
        var noteText = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 18, Padding = new Thickness(8) };
        noteText.Bind(TextBlock.TextProperty, new Binding(nameof(GameViewModel.HostQuestionComments)) { Source = game });
        notes.Children.Add(new Border
        {
            Background = new SolidColorBrush(Color.FromArgb(32, 255, 190, 65)),
            CornerRadius = new CornerRadius(5),
            Child = noteText,
        });
        notes.Bind(IsVisibleProperty, new Binding(nameof(GameViewModel.HostQuestionComments)) { Source = game, Converter = Converters.NotEmpty });
        panel.Children.Add(notes);

        return new ScrollViewer { Content = panel };
    }

    private static Control HostContent(GameViewModel game, ContentItem item)
    {
        var panel = new StackPanel { Spacing = 4, Margin = new Thickness(0, 2) };
        var description = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            FontSize = item.Type == ContentTypes.Text ? 20 : 16,
            Text = item.Type switch
            {
                ContentTypes.Text => item.Value,
                ContentTypes.Image => AvaloniaResources.HostImage,
                ContentTypes.Audio => AvaloniaResources.HostAudio,
                ContentTypes.Video => AvaloniaResources.HostVideo,
                _ => AvaloniaResources.HostMedia,
            },
        };
        panel.Children.Add(description);

        // The moderator controls playback on the audience screen. This panel never starts
        // a separate audio/video player or opens a remote URL.
        var play = new Button
        {
            Content = $"▶ {Properties.Resources.PlayContent}",
            Command = game.MoveToContent,
            CommandParameter = item,
            FontSize = 14,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        play.Bind(IsVisibleProperty, new Binding(nameof(IsEnabled)) { Source = play });
        panel.Children.Add(play);

        if (item.Type == ContentTypes.Image && item.IsRef)
        {
            panel.Children.Add(Thumbnail(() => game.TryGetHostMedia(item), 340, 210));
        }

        var border = new Border { Child = panel, Padding = new Thickness(4), CornerRadius = new CornerRadius(4) };
        border.Bind(Border.BackgroundProperty, new Binding(nameof(GameViewModel.ActiveContent))
        {
            Source = game,
            Converter = new Avalonia.Data.Converters.FuncValueConverter<IReadOnlyCollection<ContentItem>?, IBrush?>(
                active => active?.Contains(item) == true ? new SolidColorBrush(Color.FromArgb(24, 80, 145, 255)) : null),
        });
        return border;
    }

    // Keep thumbnails local and bounded. Unsupported or missing images should not stop the game.
    private static Image Thumbnail(Func<MediaInfo?> getMedia, int maxWidth, double maxHeight)
    {
        var image = new Image
        {
            MaxWidth = maxWidth,
            MaxHeight = maxHeight,
            Stretch = Stretch.Uniform,
            HorizontalAlignment = HorizontalAlignment.Left,
            IsVisible = false,
        };
        var generation = 0;
        image.AttachedToVisualTree += async (_, _) =>
        {
            var request = ++generation;
            Bitmap? bitmap = null;
            try
            {
                // Decoding even a small preview can take time for large source images.
                bitmap = await Task.Run(() =>
                {
                    var media = getMedia();
                    if (media is not { HasStream: true, StreamLength: > 0 and <= 16 * 1024 * 1024 })
                    {
                        return null;
                    }

                    using var stream = media.Value.Stream;
                    return stream == null ? null : Bitmap.DecodeToWidth(stream, maxWidth);
                });
            }
            catch (Exception)
            {
                // Malformed or unsupported image. The question and other controls remain available.
            }

            Avalonia.Threading.Dispatcher.UIThread.Post(() =>
            {
                if (request != generation)
                {
                    bitmap?.Dispose();
                    return;
                }

                image.Source = bitmap;
                image.IsVisible = bitmap != null;
            });
        };
        image.DetachedFromVisualTree += (_, _) =>
        {
            generation++;
            var bitmap = image.Source as Bitmap;
            image.Source = null;
            image.IsVisible = false;
            bitmap?.Dispose();
        };
        return image;
    }

    private static Control AnswerOptions(GameViewModel game, TableInfoViewModel info)
    {
        var grid = new UniformGrid { Columns = 2 };

        foreach (var option in info.AnswerOptions.Options)
        {
            var text = option.Content.Type == ContentType.Text ? $"{option.Label}. {option.Content.Value}" : option.Label;
            var label = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap };
            var optionPanel = new StackPanel { Spacing = 3 };
            optionPanel.Children.Add(label);
            if (option.Content.Type != ContentType.Text)
            {
                optionPanel.Children.Add(Thumbnail(() => game.TryGetHostOptionMedia(option.Label), 180, 90));
            }

            var button = new Button
            {
                // On press: the pointer of a touchpad may slip off the button before the release
                ClickMode = ClickMode.Press,
                Command = info.SelectAnswer,
                CommandParameter = option,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Margin = new Thickness(2),
                FontSize = 18,
                Content = optionPanel,
            };

            AutomationProperties.SetName(button, option.Label);
            AutomationProperties.SetHelpText(button, text);
            button.Bind(IsEnabledProperty, new Binding(nameof(GameViewModel.HostAnswerOptionsReady)) { Source = game });

            void update()
            {
                IBrush? background = option.State switch
                {
                    ItemState.Active => new SolidColorBrush(Color.FromRgb(0xB8, 0x86, 0x0B)),
                    ItemState.Right => new SolidColorBrush(Color.FromRgb(0x1E, 0x6B, 0x2E)),
                    ItemState.Wrong => new SolidColorBrush(Color.FromRgb(0x8B, 0x1E, 0x1E)),
                    _ => null,
                };

                label.Text = option.State switch
                {
                    ItemState.Right => $"✓ {text}",
                    ItemState.Wrong => $"✕ {text}",
                    _ => text,
                };

                // Keep the result visible even while the pointer is over the clicked option.
                foreach (var key in new[] { "ButtonBackgroundPointerOver", "ButtonBackgroundPressed" })
                {
                    if (background == null) button.Resources.Remove(key);
                    else button.Resources[key] = background;
                }
                foreach (var key in new[] { "ButtonForegroundPointerOver", "ButtonForegroundPressed" })
                {
                    if (background == null) button.Resources.Remove(key);
                    else button.Resources[key] = Brushes.White;
                }

                // A null local value would hide the button (no fill, no text colour); clearing it brings back the theme look
                if (background == null)
                {
                    button.ClearValue(Button.BackgroundProperty);
                    button.ClearValue(Button.ForegroundProperty);
                }
                else
                {
                    button.Background = background;
                    button.Foreground = Brushes.White;
                }
            }

            void onOptionChanged(object? sender, PropertyChangedEventArgs e) => Avalonia.Threading.Dispatcher.UIThread.Post(update);
            update();
            button.AttachedToVisualTree += (_, _) => { option.PropertyChanged += onOptionChanged; update(); };
            button.DetachedFromVisualTree += (_, _) => option.PropertyChanged -= onOptionChanged;
            grid.Children.Add(button);
        }

        return grid;
    }
}
