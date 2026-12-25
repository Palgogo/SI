using NUnit.Framework;
using SIEngine.Rules;
using SIPackages;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Pins engine behaviour that the traces rely on but do not show, so that a port reproduces it on purpose.
/// </summary>
[TestFixture]
internal sealed class EngineContractTests
{
    private static GameEngine CreateEngine(TraceRecorder recorder, SIDocument document) =>
        EngineFactory.CreateEngine(
            WellKnownGameRules.Classic,
            document,
            () => new EngineOptions { ShowRight = true, PlaySpecials = true, IsPressMode = true, IsMultimediaPressMode = true },
            recorder,
            recorder);

    private static SIDocument Load(string pack)
    {
        var stream = File.OpenRead(Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", pack));
        return SIDocument.Load(stream);
    }

    [Test]
    public void MoveToAnswer_OutsideQuestion_Throws()
    {
        using var document = Load("Package5_5.siq");
        using var engine = CreateEngine(new TraceRecorder(), document);
        engine.MoveNext();

        Assert.That(engine.Stage, Is.Not.EqualTo(GameStage.Question));
        Assert.Throws<InvalidOperationException>(engine.MoveToAnswer);
    }

    [Test]
    public void MoveNextRound_BeforeStart_DoesNothing()
    {
        using var document = Load("Package5_5.siq");
        var recorder = new TraceRecorder();
        using var engine = CreateEngine(recorder, document);

        Assert.That(engine.MoveNextRound(), Is.False);
        Assert.That(recorder.Lines, Is.Empty);
    }

    [Test]
    public void MoveNextRound_DuringQuestion_EndsRoundWithoutQuestionEnd()
    {
        using var document = Load("Package5_5.siq");
        var recorder = new TraceRecorder();
        using var engine = CreateEngine(recorder, document);

        for (var i = 0; i < 10_000 && engine.Stage != GameStage.Question; i++)
        {
            engine.MoveNext();

            if (recorder.SelectCallback is { } select && recorder.SelectionOptions is { Count: > 0 } options)
            {
                recorder.SelectCallback = null;
                var (theme, question) = options.OrderBy(o => o.Item1).ThenBy(o => o.Item2).First();
                select(theme, question);
            }
        }

        Assert.That(engine.Stage, Is.EqualTo(GameStage.Question));
        var before = recorder.Lines.Count;

        Assert.That(engine.MoveNextRound(), Is.True);

        var after = recorder.Lines.Skip(before).ToArray();
        Assert.That(after, Has.Some.Contains("\"e\":\"OnRoundEnd\",\"reason\":\"Manual\""));
        Assert.That(after, Has.None.Contains("OnQuestionEnd").And.None.Contains("OnQuestionAborted"));
    }

    [Test]
    public void UnsupportedQuestion_IsReportedOnce_AndSkipped()
    {
        // SIGameTest.siq has a question of the custom type, which has no script
        var lines = TraceDriver.Run(Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", "SIGameTest.siq"), WellKnownGameRules.Classic, "Classic");
        var index = lines.ToList().FindIndex(l => l == "{\"e\":\"OnUnsupportedQuestion\"}");

        Assert.That(index, Is.GreaterThan(0));
        Assert.That(lines.Count(l => l == "{\"e\":\"OnUnsupportedQuestion\"}"), Is.EqualTo(1));
        Assert.That(lines[index + 1], Does.StartWith("{\"e\":\"OnQuestionEnd\""), "The question ends right after the report");
        Assert.That(lines[^1], Does.Contain("\"stage\":\"None\""));
    }

    [Test]
    public void Trace_EndsAtStageNone()
    {
        using var document = Load("Package5_5.siq");
        var lines = TraceDriver.Run(Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", "Package5_5.siq"), WellKnownGameRules.Classic, "Classic");

        Assert.That(lines[^1], Does.Contain("\"stage\":\"None\""));
    }

    [Test]
    public void Policies_GiveDifferentTraces()
    {
        // A policy that silently behaved like another would make its golden files worthless.
        // The synthetic pack has media, so TextPress differs from Pass there (on a text-only pack they are equal)
        var pack = Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", "synthetic-features.siq");

        var traces = TracePolicy.All
            .Select(p => string.Join('\n', TraceDriver.Run(pack, WellKnownGameRules.Classic, "Classic", p).Skip(1)))
            .ToArray();

        Assert.That(traces.Distinct().Count(), Is.EqualTo(traces.Length));
    }

    [Test]
    public void Rules_GiveDifferentTraces()
    {
        var pack = Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", "Package5_5.siq");
        var classic = TraceDriver.Run(pack, WellKnownGameRules.Classic, "x").Skip(1);
        var simple = TraceDriver.Run(pack, WellKnownGameRules.Simple, "x").Skip(1);

        Assert.That(simple, Is.Not.EqualTo(classic));
    }

    [Test]
    public void SplitMix64_MatchesReferenceValues()
    {
        // Reference: SplitMix64 with seed 0 (Vigna, https://prng.di.unimi.it/splitmix64.c)
        var random = new SplitMix64(0);

        Assert.That(random.Next(), Is.EqualTo(0xE220A8397B1DCDAFUL));
        Assert.That(random.Next(), Is.EqualTo(0x6E789E6AA1B965F4UL));
        Assert.That(random.Next(), Is.EqualTo(0x06C45D188009454FUL));
    }

    [Test]
    public void Fnv1a_MatchesReferenceValues()
    {
        // Reference values of 64-bit FNV-1a
        Assert.That(Fnv1a.Hash(""), Is.EqualTo(0xCBF29CE484222325UL));
        Assert.That(Fnv1a.Hash("a"), Is.EqualTo(0xAF63DC4C8601EC8CUL));
    }
}
