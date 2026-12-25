using SIEngine.Rules;
using SIPackages;
using System.Text.Json;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Plays a whole pack with a fixed policy and returns the trace (see FORMAT.md).
/// </summary>
internal static class TraceDriver
{
    internal const int MaxSteps = 200_000;

    // Navigate policy: out of 100 steps, these many are moves other than MoveNext
    private const int BackPercent = 3;
    private const int AnswerPercent = 2;
    private const int NextRoundPercent = 1;

    internal static IReadOnlyList<string> Run(string packPath, GameRules rules, string rulesName) =>
        Run(packPath, rules, rulesName, TracePolicy.Pass);

    internal static IReadOnlyList<string> Run(string packPath, GameRules rules, string rulesName, TracePolicy policy)
    {
        var recorder = new TraceRecorder(policy.Ret);
        var packName = Path.GetFileName(packPath);
        var random = policy.Seed is { } seed ? new SplitMix64(seed ^ Fnv1a.Hash(packName)) : null;

        if (policy == TracePolicy.Pass)
        {
            // The first golden files were written before policies existed: keep their first line unchanged
            recorder.Write(new { e = "driver.start", pack = Path.GetFileName(packPath), rules = rulesName });
        }
        else
        {
            recorder.Write(new { e = "driver.start", pack = Path.GetFileName(packPath), rules = rulesName, policy = policy.Name, seed = policy.Seed });
        }

        try
        {
            using var stream = File.OpenRead(packPath);
            using var document = SIDocument.Load(stream);

            var engine = EngineFactory.CreateEngine(
                rules,
                document,
                () => policy.Options ?? TracePolicy.DefaultOptions(),
                recorder,
                recorder);

            var steps = 0;
            var deleted = new HashSet<int>();
            var themes = recorder.FinalThemes;

            while (engine.CanNext() && steps < MaxSteps)
            {
                Move(engine, recorder, policy, random);
                steps++;

                if (recorder.SelectCallback != null && recorder.SelectionOptions is { Count: > 0 } options)
                {
                    // Sorted first, so that the choice does not depend on collection order
                    var sorted = options.OrderBy(o => o.Item1).ThenBy(o => o.Item2).ToArray();
                    var (theme, question) = random == null ? sorted[0] : sorted[random.Below(sorted.Length)];
                    var callback = recorder.SelectCallback;
                    recorder.SelectCallback = null;
                    recorder.SelectionOptions = null;
                    recorder.Write(new { e = "driver.select", themeIndex = theme, questionIndex = question });
                    callback(theme, question);
                }

                if (recorder.ThemeSelectCallback != null && recorder.ThemeOptions is { Count: > 0 } themeOptions)
                {
                    var sortedThemes = themeOptions.Order().ToArray();
                    var themeIndex = random == null ? sortedThemes[0] : sortedThemes[random.Below(sortedThemes.Length)];
                    var callback = recorder.ThemeSelectCallback;
                    recorder.ThemeSelectCallback = null;
                    recorder.ThemeOptions = null;
                    recorder.Write(new { e = "driver.selectTheme", themeIndex });
                    callback(themeIndex);
                }

                if (recorder.DeleteCallback != null)
                {
                    if (!ReferenceEquals(themes, recorder.FinalThemes))
                    {
                        // A new round: its themes are numbered from 0 again
                        themes = recorder.FinalThemes;
                        deleted.Clear();
                    }

                    deleted.UnionWith(recorder.DeletedThemes);

                    var left = Enumerable.Range(0, Math.Max(recorder.FinalThemes.Count, 1)).Where(i => !deleted.Contains(i)).ToArray();
                    var themeIndex = left.Length == 0 ? 0 : random == null ? left[0] : left[random.Below(left.Length)];
                    deleted.Add(themeIndex);
                    var callback = recorder.DeleteCallback;
                    recorder.DeleteCallback = null;
                    recorder.Write(new { e = "driver.deleteTheme", themeIndex });
                    callback(themeIndex);
                }
            }

            recorder.Write(new { e = "driver.end", steps, stage = engine.Stage.ToString() });
            return recorder.Lines;
        }
        catch (Exception exc)
        {
            // Lines up to the failure are kept: they show where the engine stopped
            recorder.Write(new { e = "driver.error", type = exc.GetType().Name });
            return recorder.Lines;
        }
    }

    private static void Move(GameEngine engine, TraceRecorder recorder, TracePolicy policy, SplitMix64? random)
    {
        if (!policy.Navigate || random == null)
        {
            engine.MoveNext();
            return;
        }

        var roll = random.Below(100);

        // Moves follow the callers: SImulator's GameActions.MoveBack is MoveBack then MoveNext,
        // and MoveToAnswer is only used while a question plays (outside it the engine throws, see EngineContractTests)
        if (roll < BackPercent)
        {
            recorder.Write(new { e = "driver.move", move = "MoveBack" });
            engine.MoveBack();
            engine.MoveNext();
        }
        else if (roll < BackPercent + AnswerPercent)
        {
            if (engine.Stage == GameStage.Question)
            {
                recorder.Write(new { e = "driver.move", move = "MoveToAnswer" });
                engine.MoveToAnswer();
            }

            engine.MoveNext();
        }
        else if (roll < BackPercent + AnswerPercent + NextRoundPercent)
        {
            var moved = engine.MoveNextRound();
            recorder.Write(new { e = "driver.move", move = "MoveNextRound", moved });
        }
        else
        {
            engine.MoveNext();
        }
    }
}
