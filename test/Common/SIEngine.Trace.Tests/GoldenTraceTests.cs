using NUnit.Framework;
using SIEngine.Rules;
using System.Runtime.CompilerServices;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Compares the engine's trace for every fixture pack with a stored golden file.
/// UPDATE_GOLDEN=1 rewrites the files instead.
/// </summary>
[TestFixture]
internal sealed class GoldenTraceTests
{
    /// <summary>
    /// Not a well-known preset: TurnTaking with the final played theme by theme, as upstream has prepared but not
    /// switched on (WellKnownGameRules, comment in TurnTaking). Covers SelectThemeByPlayerStrategy.
    /// </summary>
    // Before Presets: static fields are initialized in text order
    internal static readonly GameRules ThemeByPlayer = CreateThemeByPlayer();

    private static readonly (string Name, GameRules Rules)[] Presets =
    [
        ("Classic", WellKnownGameRules.Classic),
        ("Simple", WellKnownGameRules.Simple),
        ("Quiz", WellKnownGameRules.Quiz),
        ("TurnTaking", WellKnownGameRules.TurnTaking),
        ("ThemeByPlayer", ThemeByPlayer),
    ];


    private static GameRules CreateThemeByPlayer()
    {
        var rules = new GameRules
        {
            ShowGameThemes = false,
            DefaultRoundRules = new() { DefaultQuestionType = SIPackages.Core.QuestionTypes.NoRisk, QuestionSelectionStrategyType = QuestionSelectionStrategyType.SelectByPlayer },
        };

        rules.RoundRules[SIPackages.Core.RoundTypes.Final] = rules.RoundRules[SIPackages.Core.RoundTypes.ThemeList] = new()
        {
            DefaultQuestionType = SIPackages.Core.QuestionTypes.ForYourself,
            QuestionSelectionStrategyType = QuestionSelectionStrategyType.SelectThemeByPlayer,
        };

        return rules;
    }

    private static string PacksFolder => Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs");

    private static IEnumerable<TestCaseData> Cases()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "Packs");

        foreach (var pack in Directory.GetFiles(folder, "*.siq").Select(Path.GetFileName).Order(StringComparer.Ordinal))
        {
            foreach (var (name, _) in Presets)
            {
                yield return new TestCaseData(pack, name).SetName($"Golden({pack}, {name})");
            }
        }
    }

    /// <summary>
    /// The other policies run with Classic rules only: they test the engine's pauses and moves, not the rules.
    /// </summary>
    private static IEnumerable<TestCaseData> PolicyCases()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "Packs");

        foreach (var pack in Directory.GetFiles(folder, "*.siq").Select(Path.GetFileName).Order(StringComparer.Ordinal))
        {
            foreach (var policy in TracePolicy.All.Where(p => p != TracePolicy.Pass))
            {
                yield return new TestCaseData(pack, policy.Name).SetName($"Policy({pack}, {policy.Name})");
            }
        }
    }

    internal static GameRules RulesFor(string name) => Presets.First(p => p.Name == name).Rules;

    private static string GoldenFolder([CallerFilePath] string source = "") => Path.Combine(Path.GetDirectoryName(source)!, "Golden");

    [Test]
    public void Trace_IsDeterministic()
    {
        var pack = Path.Combine(PacksFolder, "Package5_5.siq");
        var first = TraceDriver.Run(pack, WellKnownGameRules.Classic, "Classic");
        var second = TraceDriver.Run(pack, WellKnownGameRules.Classic, "Classic");

        Assert.That(first, Has.Count.GreaterThan(100));
        Assert.That(second, Is.EqualTo(first));
    }

    [TestCaseSource(nameof(Cases))]
    public void Golden(string pack, string rulesName) =>
        Compare(TraceDriver.Run(Path.Combine(PacksFolder, pack), RulesFor(rulesName), rulesName), $"{Path.GetFileNameWithoutExtension(pack)}.{rulesName}.jsonl");

    [TestCaseSource(nameof(PolicyCases))]
    public void Policy(string pack, string policyName)
    {
        var policy = TracePolicy.All.First(p => p.Name == policyName);
        var lines = TraceDriver.Run(Path.Combine(PacksFolder, pack), WellKnownGameRules.Classic, "Classic", policy);
        Compare(lines, $"{Path.GetFileNameWithoutExtension(pack)}.Classic.{policyName}.jsonl");
    }

    [TestCaseSource(nameof(PackNames))]
    public void PackageModel(string pack) =>
        Compare(PackageModelDump.Run(Path.Combine(PacksFolder, pack)), $"{Path.GetFileNameWithoutExtension(pack)}.model.jsonl", isTrace: false);

    private static IEnumerable<string> PackNames() =>
        Directory.GetFiles(Path.Combine(AppContext.BaseDirectory, "Packs"), "*.siq").Select(p => Path.GetFileName(p)!).Order(StringComparer.Ordinal);

    private static void Compare(IReadOnlyList<string> lines, string fileName, bool isTrace = true)
    {
        var file = Path.Combine(GoldenFolder(), fileName);

        if (Environment.GetEnvironmentVariable("UPDATE_GOLDEN") == "1")
        {
            Directory.CreateDirectory(GoldenFolder());
            File.WriteAllText(file, string.Join('\n', lines) + "\n");
            return;
        }

        Assert.That(File.Exists(file), Is.True, $"No golden file {fileName}; run with UPDATE_GOLDEN=1 and review the diff");
        var expected = File.ReadAllText(file).TrimEnd('\n').Split('\n');

        for (var i = 0; i < Math.Max(expected.Length, lines.Count); i++)
        {
            var want = i < expected.Length ? expected[i] : "<end>";
            var got = i < lines.Count ? lines[i] : "<end>";

            if (want != got)
            {
                // Two lines before the difference show where in the game it happened
                var context = string.Join("\n", lines.Skip(Math.Max(0, i - 2)).Take(Math.Min(i, 2)).Select(l => "  " + l));
                Assert.Fail($"{fileName} line {i + 1}\nbefore:\n{context}\nexpected: {want}\nactual:   {got}\n" +
                    "If the change is intended, run with UPDATE_GOLDEN=1 and commit the diff with the reason.");
            }
        }

        if (!isTrace)
        {
            return;
        }

        // No fixture pack is expected to throw; a driver.error must be investigated, not recorded
        Assert.That(lines[^1], Does.StartWith("{\"e\":\"driver.end\""), "The engine threw");
        Assert.That(lines[^1], Does.Not.Contain($"\"steps\":{TraceDriver.MaxSteps},"), "Pack did not finish within MaxSteps");
    }

    [Test]
    public void ExternalPacks()
    {
        var packs = Environment.GetEnvironmentVariable("TRACE_PACKS_DIR");
        var output = Environment.GetEnvironmentVariable("TRACE_OUT_DIR");

        if (string.IsNullOrEmpty(packs) || string.IsNullOrEmpty(output))
        {
            Assert.Ignore("Set TRACE_PACKS_DIR and TRACE_OUT_DIR to trace packs outside the repository");
        }

        Directory.CreateDirectory(output!);

        foreach (var pack in Directory.GetFiles(packs!, "*.siq").Order(StringComparer.Ordinal))
        {
            var stem = Path.GetFileNameWithoutExtension(pack);
            void save(string file, IReadOnlyList<string> lines) => File.WriteAllText(Path.Combine(output!, file), string.Join('\n', lines) + "\n");

            foreach (var (name, rules) in Presets)
            {
                save($"{stem}.{name}.jsonl", TraceDriver.Run(pack, rules, name));
            }

            foreach (var policy in TracePolicy.All.Where(p => p != TracePolicy.Pass))
            {
                save($"{stem}.Classic.{policy.Name}.jsonl", TraceDriver.Run(pack, WellKnownGameRules.Classic, "Classic", policy));
            }

            save($"{stem}.model.jsonl", PackageModelDump.Run(pack));
        }
    }
}
