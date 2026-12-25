using SIEngine.Rules;
using SIPackages;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Plays a whole pack with a fixed policy and returns the trace (see FORMAT.md).
/// </summary>
internal static class TraceDriver
{
    internal const int MaxSteps = 200_000;

    internal static IReadOnlyList<string> Run(string packPath, GameRules rules, string rulesName)
    {
        var recorder = new TraceRecorder();
        recorder.Write(new { e = "driver.start", pack = Path.GetFileName(packPath), rules = rulesName });

        try
        {
            using var stream = File.OpenRead(packPath);
            using var document = SIDocument.Load(stream);

            var engine = EngineFactory.CreateEngine(
                rules,
                document,
                () => new EngineOptions { ShowRight = true, PlaySpecials = true, IsPressMode = true, IsMultimediaPressMode = true },
                recorder,
                recorder);

            var steps = 0;
            var deleted = new HashSet<int>();

            while (engine.CanNext() && steps < MaxSteps)
            {
                engine.MoveNext();
                steps++;

                if (recorder.SelectCallback != null && recorder.SelectionOptions is { Count: > 0 } options)
                {
                    // Lowest theme, then lowest question: no dependence on collection order
                    var (theme, question) = options.OrderBy(o => o.Item1).ThenBy(o => o.Item2).First();
                    var callback = recorder.SelectCallback;
                    recorder.SelectCallback = null;
                    recorder.SelectionOptions = null;
                    recorder.Write(new { e = "driver.select", themeIndex = theme, questionIndex = question });
                    callback(theme, question);
                }

                if (recorder.DeleteCallback != null)
                {
                    var themeIndex = Enumerable.Range(0, Math.Max(recorder.FinalThemes.Count, 1)).First(i => !deleted.Contains(i));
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
            return [recorder.Lines[0], System.Text.Json.JsonSerializer.Serialize(new { e = "driver.error", type = exc.GetType().Name }, TraceRecorder.Json)];
        }
    }
}
