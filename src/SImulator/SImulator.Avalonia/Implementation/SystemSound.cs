using System.Diagnostics;
using System.Text.Json;

namespace SImulator.Implementation;

/// <summary>
/// Reads the current sound output of the system. Works on Linux with PulseAudio or PipeWire.
/// </summary>
internal static class SystemSound
{
    /// <summary>
    /// Sound output device.
    /// </summary>
    /// <param name="Name">Device name.</param>
    /// <param name="Volume">Volume in percent.</param>
    /// <param name="IsMuted">Is the device muted.</param>
    internal sealed record Output(string Name, int Volume, bool IsMuted);

    /// <summary>
    /// Gets the default output, or null if it is unknown.
    /// </summary>
    internal static async Task<Output?> GetOutputAsync()
    {
        if (!OperatingSystem.IsLinux())
        {
            return null;
        }

        try
        {
            var name = (await RunAsync("get-default-sink")).Trim();
            using var sinks = JsonDocument.Parse(await RunAsync("-f", "json", "list", "sinks"));

            foreach (var sink in sinks.RootElement.EnumerateArray())
            {
                if (sink.GetProperty("name").GetString() == name)
                {
                    var volume = sink.GetProperty("volume").EnumerateObject()
                        .Max(channel => int.Parse(channel.Value.GetProperty("value_percent").GetString()!.TrimEnd('%')));

                    return new Output(sink.GetProperty("description").GetString() ?? name, volume, sink.GetProperty("mute").GetBoolean());
                }
            }
        }
        catch (Exception exc)
        {
            // pactl may be missing
            Trace.TraceWarning(exc.Message);
        }

        return null;
    }

    private static async Task<string> RunAsync(params string[] arguments)
    {
        using var process = Process.Start(new ProcessStartInfo("pactl", arguments) { RedirectStandardOutput = true, UseShellExecute = false })
            ?? throw new InvalidOperationException("pactl was not started");

        var output = await process.StandardOutput.ReadToEndAsync();
        await process.WaitForExitAsync();
        return output;
    }
}
