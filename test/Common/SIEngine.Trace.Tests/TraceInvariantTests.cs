using NUnit.Framework;
using SIEngine.Rules;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Rules every trace must follow, checked on every fixture pack and policy. Golden files catch any change;
/// these tests say whether a trace makes sense at all, so a wrong golden file cannot be accepted by accident.
/// </summary>
[TestFixture]
internal sealed class TraceInvariantTests
{
    private static IEnumerable<TestCaseData> Cases()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "Packs");

        foreach (var pack in Directory.GetFiles(folder, "*.siq").Select(Path.GetFileName).Order(StringComparer.Ordinal))
        {
            foreach (var policy in TracePolicy.All)
            {
                yield return new TestCaseData(pack, policy.Name, "Classic").SetName($"Invariants({pack}, {policy.Name})");
            }

            foreach (var rules in new[] { "Simple", "Quiz", "TurnTaking", "ThemeByPlayer" })
            {
                yield return new TestCaseData(pack, TracePolicy.Pass.Name, rules).SetName($"Invariants({pack}, Pass, {rules})");
            }
        }
    }

    private static List<JsonObject> Parse(IEnumerable<string> lines) => lines.Select(l => JsonNode.Parse(l)!.AsObject()).ToList();

    private static string E(JsonObject line) => line["e"]!.GetValue<string>();

    private static IReadOnlyList<string> Run(string pack, TracePolicy policy, string rules = "Classic") =>
        TraceDriver.Run(Path.Combine(TestContext.CurrentContext.TestDirectory, "Packs", pack), GoldenTraceTests.RulesFor(rules), rules, policy);

    [TestCaseSource(nameof(Cases))]
    public void Invariants(string pack, string policyName, string rules)
    {
        var policy = TracePolicy.All.First(p => p.Name == policyName);
        var lines = Parse(Run(pack, policy, rules));
        var forwardOnly = !policy.Navigate;

        Assert.That(E(lines[0]), Is.EqualTo("driver.start"));
        // Driver moves before the start (MoveNextRound returns false there) are allowed
        Assert.That(E(lines.Skip(1).First(l => !E(l).StartsWith("driver."))), Is.EqualTo("OnPackage"), "The engine starts with the package");
        Assert.That(E(lines[^1]), Is.EqualTo("driver.end"));
        Assert.That(lines[^1]["stage"]!.GetValue<string>(), Is.EqualTo("None"));
        Assert.That(E(lines[^2]), Is.EqualTo("OnPackageEnd"), "The package ends last");
        Assert.That(lines.Count(l => E(l) == "OnPackage"), Is.EqualTo(1));
        Assert.That(lines.Count(l => E(l) == "OnPackageEnd"), Is.EqualTo(1));

        HashSet<(int, int)>? offered = null;
        var selectedInRound = new HashSet<(int, int)>();
        var inQuestion = false;
        var rounds = 0;

        foreach (var line in lines)
        {
            switch (E(line))
            {
                case "OnRound":
                    rounds++;
                    selectedInRound.Clear();
                    break;

                case "AskForQuestionSelection":
                    offered = line["options"]!.AsArray().Select(o => (o![0]!.GetValue<int>(), o[1]!.GetValue<int>())).ToHashSet();
                    Assert.That(offered, Is.Not.Empty, "Selection is asked only when something can be selected");
                    break;

                case "driver.select":
                    var choice = (line["themeIndex"]!.GetValue<int>(), line["questionIndex"]!.GetValue<int>());
                    Assert.That(offered, Is.Not.Null.And.Contains(choice), "The driver selects only what was offered");

                    if (forwardOnly)
                    {
                        Assert.That(selectedInRound.Add(choice), Is.True, $"Question {choice} offered twice in one round");
                    }

                    offered = null;
                    break;

                case "OnQuestionStart":
                    if (forwardOnly)
                    {
                        Assert.That(inQuestion, Is.False, "A question starts only after the previous one ended");
                    }

                    inQuestion = true;
                    break;

                case "OnQuestionEnd":
                case "OnQuestionAborted":
                    inQuestion = false;
                    break;

                case "OnRoundEnd":
                    // Contract (FORMAT.md): MoveNextRound during a question ends the round without OnQuestionEnd
                    if (inQuestion)
                    {
                        Assert.That(line["reason"]!.GetValue<string>(), Is.EqualTo("Manual"), "Only a manual round end may leave a question open");
                    }

                    inQuestion = false;
                    break;
            }
        }

        Assert.That(inQuestion, Is.False, "The last question ended");

        if (forwardOnly)
        {
            var ends = lines.Count(l => E(l) is "OnRoundEnd");
            Assert.That(ends, Is.EqualTo(rounds), "Every round that started also ended");
        }
    }

    /// <summary>
    /// Pausing must not change what is played: the Wait trace without "ret" and step counts is the Pass trace.
    /// </summary>
    [TestCaseSource(nameof(PackNames))]
    public void Wait_PlaysTheSameAsPass(string pack)
    {
        static string Strip(JsonObject line)
        {
            line.Remove("ret");
            line.Remove("steps");
            line.Remove("policy");
            line.Remove("seed");
            return line.ToJsonString(new JsonSerializerOptions { Encoder = TraceRecorder.Json.Encoder });
        }

        var pass = Parse(Run(pack, TracePolicy.Pass)).Select(Strip).ToArray();
        var wait = Parse(Run(pack, TracePolicy.Wait)).Select(Strip).ToArray();

        Assert.That(wait, Is.EqualTo(pass));
    }

    private static IEnumerable<string> PackNames() =>
        Directory.GetFiles(Path.Combine(AppContext.BaseDirectory, "Packs"), "*.siq").Select(p => Path.GetFileName(p)!).Order(StringComparer.Ordinal);
}
