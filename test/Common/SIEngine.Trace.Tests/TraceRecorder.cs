using SIEngine.Core;
using SIEngine.Models;
using SIEngine.Rules;
using SIPackages;
using SIPackages.Core;
using System.Text.Json;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Records every call of both engine handler interfaces as one JSON line (see FORMAT.md).
/// Every question-level <see cref="bool" /> method returns the policy value: <c>false</c> goes on, <c>true</c> pauses.
/// </summary>
internal sealed class TraceRecorder(bool ret = false) : ISIEnginePlayHandler, IQuestionEnginePlayHandler
{
    private readonly bool _ret = ret;

    public List<string> Lines { get; } = [];

    public IReadOnlyCollection<(int, int)>? SelectionOptions { get; set; }

    public Action<int, int>? SelectCallback { get; set; }

    public Action<int>? DeleteCallback { get; set; }

    public IReadOnlyList<string> FinalThemes { get; private set; } = [];

    /// <summary>
    /// Themes the engine reported as deleted, so the driver does not choose them again.
    /// </summary>
    public HashSet<int> DeletedThemes { get; } = [];

    /// <summary>
    /// Plain UTF-8 text: only quote, backslash and control characters are escaped (FORMAT.md).
    /// </summary>
    internal static readonly JsonSerializerOptions Json = new() { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    public void Write(object line) => Lines.Add(JsonSerializer.Serialize(line, Json));

    private bool WriteRet(object line, bool ret)
    {
        Write(line);
        return ret;
    }

    internal static object Item(ContentItem item) => new
    {
        type = item.Type,
        value = item.Value,
        isRef = item.IsRef,
        placement = item.Placement,
        duration = (long)item.Duration.TotalMilliseconds,
        waitForFinish = item.WaitForFinish,
    };

    private static object? Range(NumberSet? set) => set == null ? null : new { min = set.Minimum, max = set.Maximum, step = set.Step };

    // Package level

    public void OnPackage(Package package) => Write(new { e = "OnPackage", name = package.Name, rounds = package.Rounds.Count });

    public void OnPackageEnd() => Write(new { e = "OnPackageEnd" });

    public void OnGameThemes(IEnumerable<string> themes) => Write(new { e = "OnGameThemes", themes = themes.ToArray() });

    public void OnRound(Round round, QuestionSelectionStrategyType strategyType) =>
        Write(new { e = "OnRound", name = round.Name, strategy = strategyType.ToString() });

    public void OnRoundEnd(RoundEndReason reason) => Write(new { e = "OnRoundEnd", reason = reason.ToString() });

    public void OnRoundSkip(QuestionSelectionStrategyType strategyType) => Write(new { e = "OnRoundSkip", strategy = strategyType.ToString() });

    public bool ShouldPlayRoundWithRemovableThemes() => WriteRet(new { e = "ShouldPlayRoundWithRemovableThemes", ret = true }, true);

    public void OnRoundThemes(IReadOnlyList<Theme> themes, IRoundTableController tableController)
    {
        // A final round may announce its themes here instead of OnThemeList (PlayAllQuestionsInFinalRound)
        FinalThemes = themes.Select(t => t.Name).ToArray();
        DeletedThemes.Clear();
        Write(new { e = "OnRoundThemes", themes = FinalThemes });
    }

    public void OnThemeList(IReadOnlyList<Theme> themes, bool willPlayAllThemes, bool isFirstPlay)
    {
        FinalThemes = themes.Select(t => t.Name).ToArray();
        DeletedThemes.Clear();
        Write(new { e = "OnThemeList", themes = FinalThemes, willPlayAllThemes, isFirstPlay });
    }

    public void AskForQuestionSelection(IReadOnlyCollection<(int, int)> options, Action<int, int> selectCallback)
    {
        SelectionOptions = options;
        SelectCallback = selectCallback;

        Write(new
        {
            e = "AskForQuestionSelection",
            options = options.OrderBy(o => o.Item1).ThenBy(o => o.Item2).Select(o => new[] { o.Item1, o.Item2 }).ToArray(),
        });
    }

    public void OnQuestionSelected(int themeIndex, int questionIndex)
    {
        // The engine may select by itself (MoveNext after MoveBack replays the restored question):
        // a selection request still pending is then out of date and must not be answered
        SelectCallback = null;
        SelectionOptions = null;
        Write(new { e = "OnQuestionSelected", themeIndex, questionIndex });
    }

    public void AskForThemeDelete(Action<int> deleteCallback)
    {
        DeleteCallback = deleteCallback;
        Write(new { e = "AskForThemeDelete" });
    }

    public void OnThemeDeleted(int themeIndex)
    {
        DeletedThemes.Add(themeIndex);
        Write(new { e = "OnThemeDeleted", themeIndex });
    }

    public void OnThemeSelected(int themeIndex, int questionIndex) => Write(new { e = "OnThemeSelected", themeIndex, questionIndex });

    public void OnTheme(Theme theme) => Write(new { e = "OnTheme", name = theme.Name });

    public void OnQuestion(Question question) => Write(new { e = "OnQuestion", price = question.Price, rightCount = question.Right.Count });

    public void OnQuestionType(string typeName, bool isDefault) => Write(new { e = "OnQuestionType", typeName, isDefault });

    public void OnQuestionRestored(int themeIndex, int questionIndex, int price) =>
        Write(new { e = "OnQuestionRestored", themeIndex, questionIndex, price });

    // Same value as SIEnginePlayHandlerMock.OnQuestionEnd
    public bool OnQuestionEnd(string comments) => WriteRet(new { e = "OnQuestionEnd", comments, ret = false }, false);

    public void OnQuestionAborted() => Write(new { e = "OnQuestionAborted" });

    public void OnUnsupportedQuestion() => Write(new { e = "OnUnsupportedQuestion" });

    public IReadOnlyCollection<int>? ThemeOptions { get; set; }

    public Action<int>? ThemeSelectCallback { get; set; }

    public void AskForThemeSelection(IReadOnlyCollection<int> options, Action<int> selectCallback)
    {
        ThemeOptions = options;
        ThemeSelectCallback = selectCallback;
        Write(new { e = "AskForThemeSelection", options = options.Order().ToArray() });
    }

    // Question level

    public void OnQuestionStart(bool buttonsRequired, ICollection<string> rightAnswers, Action skipQuestionCallback) =>
        Write(new { e = "OnQuestionStart", buttonsRequired, rightAnswers = rightAnswers.ToArray() });

    public bool OnAnswerOptions(AnswerOption[] answerOptions, IReadOnlyList<ContentItem[]> screenContentSequence) =>
        WriteRet(new
        {
            e = "OnAnswerOptions",
            options = answerOptions.Select(o => new { label = o.Label, content = Item(o.Content) }).ToArray(),
            screens = screenContentSequence.Select(s => s.Select(Item).ToArray()).ToArray(),
            ret = _ret,
        }, _ret);

    public bool OnNumericAnswerType(int deviation) => WriteRet(new { e = "OnNumericAnswerType", deviation, ret = _ret }, _ret);

    public bool OnPointAnswerType(double deviation) => WriteRet(new { e = "OnPointAnswerType", deviation, ret = _ret }, _ret);

    public bool OnClientAnswerType() => WriteRet(new { e = "OnClientAnswerType", ret = _ret }, _ret);

    public void OnQuestionContent(IReadOnlyCollection<ContentItem> content, bool isLast) =>
        Write(new { e = "OnQuestionContent", content = content.Select(Item).ToArray(), isLast });

    public void OnAskAnswer(string mode, int duration) => OnAskAnswer(mode, duration, null);

    public void OnAskAnswer(string mode, int duration, string? completionMode) =>
        Write(new { e = "OnAskAnswer", mode, duration, completionMode });

    public bool OnButtonPressStart() => WriteRet(new { e = "OnButtonPressStart", ret = _ret }, _ret);

    public bool OnSetAnswerer(string mode, string? select, string? stakeVisibility) =>
        WriteRet(new { e = "OnSetAnswerer", mode, select, stakeVisibility, ret = _ret }, _ret);

    public bool OnAnnouncePrice(NumberSet availableRange) => WriteRet(new { e = "OnAnnouncePrice", range = Range(availableRange), ret = _ret }, _ret);

    public bool OnSetPrice(string mode, NumberSet? availableRange) =>
        WriteRet(new { e = "OnSetPrice", mode, range = Range(availableRange), ret = _ret }, _ret);

    public bool OnSetTheme(string themeName) => WriteRet(new { e = "OnSetTheme", themeName, ret = _ret }, _ret);

    public bool OnAccept() => WriteRet(new { e = "OnAccept", ret = _ret }, _ret);

    public bool OnRightAnswer() => WriteRet(new { e = "OnRightAnswer", ret = _ret }, _ret);

    public void OnContentStart(IReadOnlyList<ContentItem> contentItems, Action<int> moveToContentCallback) =>
        Write(new { e = "OnContentStart", content = contentItems.Select(Item).ToArray() });

    public void OnSimpleRightAnswerStart() => Write(new { e = "OnSimpleRightAnswerStart" });

    public bool OnRightAnswerOption(string rightOptionLabel) => WriteRet(new { e = "OnRightAnswerOption", rightOptionLabel, ret = _ret }, _ret);

    public bool OnRightAnswerPoint(string rightAnswer) => WriteRet(new { e = "OnRightAnswerPoint", rightAnswer, ret = _ret }, _ret);

    public void OnAnswerStart() => Write(new { e = "OnAnswerStart" });
}
