using Avalonia.Data.Converters;
using SImulator.ViewModel.Core;
using System.Globalization;

namespace SImulator.Views;

/// <summary>
/// Value converters used in SImulator views.
/// </summary>
internal static class Converters
{
    public static readonly IValueConverter IsStartMode = new FuncValueConverter<GameMode, bool>(mode => mode == GameMode.Start);

    public static readonly IValueConverter IsModeratorMode = new FuncValueConverter<GameMode, bool>(mode => mode == GameMode.Moderator);

    /// <summary>
    /// Compares the value with the converter parameter (by string representation, for enums).
    /// ConvertBack returns the parameter when the value is true (for radio buttons).
    /// </summary>
    public static readonly IValueConverter Equality = new EqualityConverter();

    public static readonly IValueConverter FileName = new FuncValueConverter<string?, string?>(path => string.IsNullOrEmpty(path) ? null : Path.GetFileName(path));

    public static readonly IValueConverter NotEmpty = new FuncValueConverter<object?, bool>(value => value switch
    {
        null => false,
        string text => text.Length > 0,
        _ => true,
    });

    /// <summary>
    /// Timer command glyph: pause for a stop command, play for a run command.
    /// </summary>
    public static readonly IValueConverter TimerCommandGlyph = new FuncValueConverter<object?, string>(command =>
        command is ViewModel.SimpleUICommand { Name: var name } && name == ViewModel.Properties.Resources.Pause ? "⏸" : "▶");

    /// <summary>
    /// Timer command tooltip.
    /// </summary>
    public static readonly IValueConverter TimerCommandName = new FuncValueConverter<object?, string>(command =>
        command is ViewModel.SimpleUICommand { Name: var name } ? name : "");

    /// <summary>
    /// Timer value and limit in seconds as "3:12 / 10:00". Empty until the limit is set.
    /// </summary>
    public static readonly IMultiValueConverter TimerText = new FuncMultiValueConverter<int, string>(values =>
        values.Contains(int.MaxValue) ? "" : string.Join(" / ", values.Select(seconds => $"{seconds / 60}:{seconds % 60:00}")));

    /// <summary>
    /// Hint on the Next button at the question table, with the seconds left if the time is limited.
    /// </summary>
    public static readonly IValueConverter RandomQuestionHint = new FuncValueConverter<int, string>(seconds =>
        seconds > 0
            ? string.Format(SImulator.Properties.AvaloniaResources.RandomQuestionIn, seconds)
            : SImulator.Properties.AvaloniaResources.RandomQuestion);

    /// <summary>
    /// The same hint for the final, where Next removes a theme.
    /// </summary>
    public static readonly IValueConverter RandomThemeHint = new FuncValueConverter<int, string>(seconds =>
        seconds > 0
            ? string.Format(SImulator.Properties.AvaloniaResources.RemoveThemeIn, seconds)
            : SImulator.Properties.AvaloniaResources.RemoveRandomTheme);

    public static readonly IValueConverter IsPositive = new FuncValueConverter<int, bool>(value => value > 0);

    public static readonly IValueConverter IsZero = new FuncValueConverter<int, bool>(value => value == 0);

    /// <summary>
    /// Without players the game stage takes the place of the players table.
    /// </summary>
    public static readonly IValueConverter StageColumnSpan = new FuncValueConverter<int, int>(playerCount => playerCount > 0 ? 1 : 3);

    public static readonly IValueConverter JoinLines = new FuncValueConverter<IEnumerable<string>?, string>(values => values != null ? string.Join(Environment.NewLine, values) : "");

    private sealed class EqualityConverter : IValueConverter
    {
        public object? Convert(object? value, Type targetType, object? parameter, CultureInfo culture) =>
            value?.ToString() == parameter?.ToString();

        public object? ConvertBack(object? value, Type targetType, object? parameter, CultureInfo culture) =>
            value is true && parameter != null ? Enum.Parse(targetType, parameter.ToString()!) : Avalonia.Data.BindingOperations.DoNothing;
    }
}
