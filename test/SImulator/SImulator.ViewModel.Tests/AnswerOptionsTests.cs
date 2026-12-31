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
            <question price="100"><params>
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
            writer.Write("""<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /></Types>""");
        }
    }

    [TearDown]
    public void TearDown() => File.Delete(_pack);

    private async Task<GameViewModel> OpenOptionsAsync(bool explicitAnswer = false)
    {
        if (explicitAnswer)
        {
            using var zip = ZipFile.Open(_pack, ZipArchiveMode.Update);
            zip.GetEntry("content.xml")!.Delete();
            using var writer = new StreamWriter(zip.CreateEntry("content.xml").Open());
            writer.Write(Content.Trim().Replace("</params>", """<param name="answer" type="content"><item>Explanation of the answer</item></param></params>"""));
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
