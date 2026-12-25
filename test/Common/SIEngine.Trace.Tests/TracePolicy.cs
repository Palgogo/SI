namespace SIEngine.Trace.Tests;

/// <summary>
/// How the driver plays a pack (see FORMAT.md, "Policies").
/// </summary>
/// <param name="Name">Name used in golden file names.</param>
/// <param name="Ret">Value returned by every question-level bool method: false goes on, true pauses.</param>
/// <param name="Seed">Seed for choices and moves; null chooses the lowest index and only moves forward.</param>
/// <param name="Navigate">When true, some steps are MoveBack, MoveNextRound or MoveToAnswer instead of MoveNext.</param>
/// <param name="Options">Engine options; null is the default set (FORMAT.md).</param>
internal sealed record TracePolicy(string Name, bool Ret, ulong? Seed, bool Navigate, EngineOptions? Options = null)
{
    public static EngineOptions DefaultOptions() =>
        new() { ShowRight = true, PlaySpecials = true, IsPressMode = true, IsMultimediaPressMode = true };

    public static readonly TracePolicy Pass = new("Pass", false, null, false);

    public static readonly TracePolicy Wait = new("Wait", true, null, false);

    public static readonly TracePolicy Seeded = new("Seeded", false, 20261225, false);

    public static readonly TracePolicy Navigation = new("Navigate", false, 7, true);

    /// <summary>
    /// False starts off, right answers and specials off, every final theme played.
    /// </summary>
    public static readonly TracePolicy Plain = new("Plain", false, null, false,
        new EngineOptions { ShowRight = false, PlaySpecials = false, IsPressMode = false, IsMultimediaPressMode = false, PlayAllQuestionsInFinalRound = true });

    /// <summary>
    /// False starts only for text: buttons open after media.
    /// </summary>
    public static readonly TracePolicy TextPress = new("TextPress", false, null, false,
        new EngineOptions { ShowRight = true, PlaySpecials = true, IsPressMode = true, IsMultimediaPressMode = false });

    public static readonly TracePolicy[] All = [Pass, Wait, Seeded, Navigation, Plain, TextPress];
}

/// <summary>
/// SplitMix64: a tiny generator that any language can reproduce bit for bit (FORMAT.md). System.Random is not used,
/// because its sequence is an implementation detail of .NET.
/// </summary>
internal sealed class SplitMix64(ulong seed)
{
    private ulong _state = seed;

    public ulong Next()
    {
        var z = _state += 0x9E3779B97F4A7C15UL;
        z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9UL;
        z = (z ^ (z >> 27)) * 0x94D049BB133111EBUL;
        return z ^ (z >> 31);
    }

    /// <summary>
    /// A number from 0 to <paramref name="count" /> - 1 (modulo; the bias does not matter for tests).
    /// </summary>
    public int Below(int count) => (int)(Next() % (ulong)count);
}

/// <summary>
/// FNV-1a, 64 bit, over UTF-8 bytes: mixes the pack file name into the seed, so packs do not share one sequence.
/// </summary>
internal static class Fnv1a
{
    public static ulong Hash(string text)
    {
        var hash = 0xCBF29CE484222325UL;

        foreach (var b in System.Text.Encoding.UTF8.GetBytes(text))
        {
            hash = (hash ^ b) * 0x100000001B3UL;
        }

        return hash;
    }
}
