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
    private static readonly (string Name, GameRules Rules)[] Presets =
    [
        ("Classic", WellKnownGameRules.Classic),
        ("Simple", WellKnownGameRules.Simple),
    ];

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

    private static GameRules RulesFor(string name) => Presets.First(p => p.Name == name).Rules;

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
    public void Golden(string pack, string rulesName)
    {
        var lines = TraceDriver.Run(Path.Combine(PacksFolder, pack), RulesFor(rulesName), rulesName);
        var file = Path.Combine(GoldenFolder(), $"{Path.GetFileNameWithoutExtension(pack)}.{rulesName}.jsonl");

        if (Environment.GetEnvironmentVariable("UPDATE_GOLDEN") == "1")
        {
            Directory.CreateDirectory(GoldenFolder());
            File.WriteAllText(file, string.Join('\n', lines) + "\n");
            return;
        }

        Assert.That(File.Exists(file), Is.True, $"No golden file {file}; run with UPDATE_GOLDEN=1");
        var expected = File.ReadAllText(file).TrimEnd('\n').Split('\n');

        for (var i = 0; i < Math.Max(expected.Length, lines.Count); i++)
        {
            var want = i < expected.Length ? expected[i] : "<end>";
            var got = i < lines.Count ? lines[i] : "<end>";

            if (want != got)
            {
                Assert.Fail($"{Path.GetFileName(file)} line {i + 1}\nexpected: {want}\nactual:   {got}");
            }
        }

        Assert.That(lines[^1], Does.StartWith("{\"e\":\"driver.end\"").Or.StartWith("{\"e\":\"driver.error\""));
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
            foreach (var (name, rules) in Presets)
            {
                var lines = TraceDriver.Run(pack, rules, name);
                File.WriteAllText(Path.Combine(output!, $"{Path.GetFileNameWithoutExtension(pack)}.{name}.jsonl"), string.Join('\n', lines) + "\n");
            }
        }
    }
}
