using NUnit.Framework;
using SImulator.ViewModel.Model;
using SImulator.ViewModel.PlatformSpecific;
using SIUI.ViewModel;
using System.IO.Compression;

namespace SImulator.ViewModel.Tests;

/// <summary>
/// A select question in a game without players: the host checks a named option and reveals the authored answer.
/// </summary>
[TestFixture]
public sealed class AnswerOptionsTests
{
    private const string Content = """
        <?xml version="1.0" encoding="utf-8"?>
        <package name="Options" version="5" id="00000000-0000-0000-0000-000000000042" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd">
          <rounds><round name="Round"><themes><theme name="Theme"><questions>
            <question price="100"><info><comments>Ordinary host note</comments><showmanComments>Private showman note</showmanComments></info><params>
              <param name="question" type="content"><item>Capital of Poland?</item></param>
              <param name="answerType">select</param>
              <param name="answerOptions" type="group">
                <param name="A" type="content"><item>Krakow</item></param>
                <param name="B" type="content"><item>Warsaw</item></param>
                <param name="C" type="content"><item>Gdansk</item></param>
              </param>
            </params><right><answer>B</answer></right></question>
          </questions></theme></themes></round></rounds>
        </package>
        """;

    private sealed class OptionsPackageSource(string path) : IPackageSource
    {
        public string Name => "Options";

        public string Token => "";

        public Task<(string filePath, bool isTemporary)> GetPackageFileAsync(CancellationToken cancellationToken = default) =>
            Task.FromResult((path, false));
    }

    private string _pack = "";

    [SetUp]
    public void Setup()
    {
        PlatformManager.Instance = new TestPlatformManager();
        _pack = Path.Combine(Path.GetTempPath(), $"options-{Guid.NewGuid():N}.siq");

        using var zip = ZipFile.Open(_pack, ZipArchiveMode.Create);
        using (var writer = new StreamWriter(zip.CreateEntry("content.xml").Open()))
        {
            writer.Write(Content.Trim());
        }

        using (var writer = new StreamWriter(zip.CreateEntry("[Content_Types].xml").Open()))
        {
            writer.Write("""<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /><Default Extension="png" ContentType="image/png" /></Types>""");
        }

        // The extracted package media must be available to the host without an external URL.
        using var image = zip.CreateEntry("Images/host-preview.png").Open();
        image.Write(Convert.FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a+LsAAAAASUVORK5CYII="));
    }

    [TearDown]
    public void TearDown() => File.Delete(_pack);

    private async Task<GameViewModel> OpenOptionsAsync(bool explicitAnswer = false, string? contentOverride = null)
    {
        if (explicitAnswer || contentOverride != null)
        {
            using var zip = ZipFile.Open(_pack, ZipArchiveMode.Update);
            zip.GetEntry("content.xml")!.Delete();
            using var writer = new StreamWriter(zip.CreateEntry("content.xml").Open());
            var content = (contentOverride ?? Content).Trim();
            writer.Write(explicitAnswer ? content.Replace("</params>", """<param name="answer" type="content"><item>Explanation of the answer</item><item type="image" isRef="True">host-preview.png</item></param></params>""") : content);
        }

        var settings = new AppSettings { UseSIGameEngine = false };
        var main = new MainViewModel(settings, (TestPlatformManager)PlatformManager.Instance) { PackageSource = new OptionsPackageSource(_pack) };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        var board = (TestWebPresentationController)game.PresentationController;
        for (var i = 0; i < 40 && (!board.Commands.Contains("ShowAnswerOptions") || game.LocalInfo.TStage != TableStage.Question); i++)
        {
            var question = game.LocalInfo.RoundInfo.SelectMany(t => t.Questions).FirstOrDefault(q => q.Price > -1);

            if (game.LocalInfo.TStage == TableStage.RoundTable && question != null)
            {
                game.LocalInfo.SelectQuestion.Execute(question);
            }
            else
            {
                game.Next.Execute(null);
            }

            await Task.Delay(400);
        }

        Assert.That(game.Players, Is.Empty, "The test is about a game without players");
        Assert.That(game.LocalInfo.AnswerOptions.Options, Has.Length.EqualTo(3), "The question should show its options");
        Assert.That(board.Commands, Does.Contain("ShowAnswerOptions"));
        Assert.That(game.LocalInfo.TStage, Is.EqualTo(TableStage.Question));
        Assert.That(game.HostAnswerOptionsReady, Is.True);
        return game;
    }

    [Test]
    public async Task Options_AreShownWithoutTheRightAnswer()
    {
        var game = await OpenOptionsAsync();
        await Task.Delay(1500);

        Assert.That(game.LocalInfo.AnswerOptions.Options.Select(o => o.State), Has.None.EqualTo(ItemState.Right),
            "The right option must wait for the host");
    }

    [Test]
    public async Task HostPanel_DisplaysFullAnswerAndPrivateNotesWithoutGuestLeak()
    {
        var game = await OpenOptionsAsync(explicitAnswer: true);
        var board = (TestWebPresentationController)game.PresentationController;
        Assert.That(game.QuestionAnswers, Is.EqualTo(new[] { "B" }), "The raw engine answer must remain a choice label");
        Assert.That(game.HostQuestionAnswers, Is.EqualTo(new[] { "B. Warsaw" }));
        Assert.That(game.HostQuestionComments, Does.Contain("Ordinary host note").And.Contain("Private showman note"));
        Assert.That(game.ContentItems!.Select(item => item.Value), Does.Not.Contain("host-preview.png"), "Do not expose upcoming answer content during the question");

        game.LocalInfo.SelectAnswer.Execute(game.LocalInfo.AnswerOptions.Options[1]);
        Assert.That(game.HostQuestionComments, Does.Contain("Ordinary host note").And.Contain("Private showman note"));
        var image = game.ContentItems!.First(item => item.Type == SIPackages.Core.ContentTypes.Image);
        var media = game.TryGetHostMedia(image);
        Assert.That(media?.HasStream, Is.True);
        using (var stream = media!.Value.Stream)
        {
            Assert.That(stream, Is.Not.Null);
            Assert.That(stream!.ReadByte(), Is.EqualTo(0x89), "Embedded PNG bytes, not a filename/remote URL");
        }
        Assert.That(game.TryGetHostMedia(new SIPackages.ContentItem { Type = SIPackages.Core.ContentTypes.Image, Value = "https://example.invalid/preview.png", IsRef = false }), Is.Null);

        for (var i = 0; i < 10 && !board.Commands.Contains("OnQuestionEnd"); i++)
        {
            game.Next.Execute(null);
            await Task.Delay(400);
        }

        Assert.That(board.Commands, Does.Contain("OnQuestionEnd"));
        Assert.That(board.Commands.Any(command => command.Contains("Ordinary host note") || command.Contains("Private showman note")), Is.False,
            "Neither form of private moderator commentary is sent to the spectator in offline no-score mode");
        Assert.That(game.HostQuestionComments, Is.Empty, "Clear notes once the moderator has left the question");
    }

    [Test]
    public void AnswerOptions_NotifyWhenTheSetChanges()
    {
        var options = new AnswerOptionsViewModel();
        var notifications = new List<string?>();
        options.PropertyChanged += (_, e) => notifications.Add(e.PropertyName);
        options.Options = new[] { new ItemViewModel { Label = "A" } };
        options.Options = options.Options;
        options.Options = new[] { new ItemViewModel { Label = "B" } };
        Assert.That(notifications, Is.EqualTo(new[] { nameof(AnswerOptionsViewModel.Options), nameof(AnswerOptionsViewModel.Options) }));
    }

    [TestCase(" b ")]
    [TestCase("Warsaw")]
    [TestCase("B")] // exact label B takes precedence over A's text B
    public async Task HostChoice_ResolvesOnlyUniqueLegacyAnswers(string authoredAnswer)
    {
        var content = Content.Replace("<answer>B</answer>", $"<answer>{authoredAnswer}</answer>")
            .Replace("<item>Krakow</item>", "<item>B</item>");
        var game = await OpenOptionsAsync(explicitAnswer: true, contentOverride: content);
        var options = game.LocalInfo.AnswerOptions.Options;
        var board = (TestWebPresentationController)game.PresentationController;
        Assert.That(game.HostQuestionAnswers, Is.EqualTo(new[] { "B. Warsaw" }));
        game.LocalInfo.SelectAnswer.Execute(options[0]);
        Assert.That(options[0].State, Is.EqualTo(ItemState.Wrong));
        Assert.That(options[1].State, Is.EqualTo(ItemState.Normal));
        game.LocalInfo.SelectAnswer.Execute(options[1]);
        Assert.That(options[1].State, Is.EqualTo(ItemState.Right));
        Assert.That(board.Commands, Does.Contain("OnComplexRightAnswer: B"));
    }

    [TestCase("Warsaw", "<item>Warsaw</item>")]
    [TestCase("В", "<item>Krakow</item>")] // visually similar Cyrillic letter is not Latin B
    [TestCase("A</answer><answer>B", "<item>Krakow</item>")] // multiple authored answers
    public async Task HostChoice_DoesNotGuessAmbiguousAnswers(string authoredAnswer, string firstOption)
    {
        var content = Content.Replace("<answer>B</answer>", $"<answer>{authoredAnswer}</answer>")
            .Replace("<item>Krakow</item>", firstOption);
        var game = await OpenOptionsAsync(contentOverride: content);
        var options = game.LocalInfo.AnswerOptions.Options;
        game.LocalInfo.SelectAnswer.Execute(options[0]);
        Assert.That(options.Select(option => option.State), Has.None.EqualTo(ItemState.Right).And.None.EqualTo(ItemState.Wrong));
    }

    [TestCase(false)]
    [TestCase(true)]
    public async Task HostChoice_WrongStaysThenCorrectReveals(bool explicitAnswer)
    {
        var game = await OpenOptionsAsync(explicitAnswer);
        var options = game.LocalInfo.AnswerOptions.Options;
        var board = (TestWebPresentationController)game.PresentationController;

        game.LocalInfo.SelectAnswer.Execute(options[0]);
        Assert.That(options[0].State, Is.EqualTo(ItemState.Wrong), "Wrong choice is marked immediately");
        Assert.That(options[1].State, Is.EqualTo(ItemState.Normal), "A wrong attempt must not reveal the correct choice");
        Assert.That(board.Commands, Does.Contain("SetAnswerState: Answer=0, State=Wrong"));
        Assert.That(board.Commands, Does.Not.Contain("OnComplexRightAnswer: B"));

        game.LocalInfo.SelectAnswer.Execute(options[2]);
        Assert.That(options[2].State, Is.EqualTo(ItemState.Wrong), "Another incorrect attempt is allowed");

        game.LocalInfo.SelectAnswer.Execute(options[1]);
        Assert.That(options[1].State, Is.EqualTo(ItemState.Right));
        Assert.That(options[0].State, Is.EqualTo(ItemState.Wrong));
        Assert.That(options[2].State, Is.EqualTo(ItemState.Wrong));
        Assert.That(board.Commands, Does.Contain("SetAnswerState: Answer=1, State=Right"));

        if (explicitAnswer)
        {
            Assert.That(board.Commands, Does.Contain("OnComplexRightAnswer: B"));
            Assert.That(game.ContentItems!.Select(item => item.Value), Does.Contain("Explanation of the answer"));
        }

        var before = board.Commands.Count;
        game.LocalInfo.SelectAnswer.Execute(options[0]);
        Assert.That(board.Commands.Count, Is.EqualTo(before), "Repeated click must not re-score or advance");
    }

    [TestCase(false)]
    [TestCase(true)]
    public async Task NextWithoutChoice_RevealsAuthoredAnswer(bool explicitAnswer)
    {
        var game = await OpenOptionsAsync(explicitAnswer);
        var options = game.LocalInfo.AnswerOptions.Options;
        var board = (TestWebPresentationController)game.PresentationController;
        for (var i = 0; i < 6 && options[1].State != ItemState.Right; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(400);
        }

        Assert.That(options[1].State, Is.EqualTo(ItemState.Right));
        Assert.That(options[0].State, Is.EqualTo(ItemState.Normal));
        Assert.That(board.Commands, Does.Contain("SetAnswerState: Answer=1, State=Right"));
    }
}
