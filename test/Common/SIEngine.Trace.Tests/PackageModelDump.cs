using SIPackages;
using SIPackages.Core;
using System.Text.Json;

namespace SIEngine.Trace.Tests;

/// <summary>
/// Writes what SIPackages reads from a pack, one JSON line per package, round, theme and question
/// (FORMAT.md, "Package model"). A port of the reader must produce the same lines.
/// </summary>
internal static class PackageModelDump
{
    internal static IReadOnlyList<string> Run(string packPath)
    {
        var lines = new List<string>();
        void write(object line) => lines.Add(JsonSerializer.Serialize(line, TraceRecorder.Json));

        try
        {
            using var stream = File.OpenRead(packPath);
            using var document = SIDocument.Load(stream);
            var package = document.Package;

            write(new
            {
                e = "package",
                name = package.Name,
                version = package.Version,
                restriction = package.Restriction,
                publisher = package.Publisher,
                difficulty = package.Difficulty,
                date = package.Date,
                language = package.Language,
                logo = package.Logo,
                authors = document.Authors.Select(a => a.Name).ToArray(),
                tags = package.Tags.ToArray(),
                info = Info(package.Info),
                rounds = package.Rounds.Count,
            });

            write(new
            {
                e = "files",
                images = document.Images.Order(StringComparer.Ordinal).ToArray(),
                audio = document.Audio.Order(StringComparer.Ordinal).ToArray(),
                video = document.Video.Order(StringComparer.Ordinal).ToArray(),
                html = document.Html.Order(StringComparer.Ordinal).ToArray(),
            });

            for (var r = 0; r < package.Rounds.Count; r++)
            {
                var round = package.Rounds[r];
                write(new { e = "round", r, name = round.Name, type = round.Type, info = Info(round.Info), themes = round.Themes.Count });

                for (var t = 0; t < round.Themes.Count; t++)
                {
                    var theme = round.Themes[t];
                    write(new { e = "theme", r, t, name = theme.Name, info = Info(theme.Info), questions = theme.Questions.Count });

                    for (var q = 0; q < theme.Questions.Count; q++)
                    {
                        var question = theme.Questions[q];

                        write(new
                        {
                            e = "question",
                            r,
                            t,
                            q,
                            price = question.Price,
                            typeName = question.TypeName,
                            parameters = Parameters(question.Parameters),
                            right = question.Right.ToArray(),
                            wrong = question.Wrong.ToArray(),
                            script = question.Script?.Steps.Select(s => s.Type).ToArray(),
                            info = Info(question.Info),
                        });
                    }
                }
            }
        }
        catch (Exception exc)
        {
            write(new { e = "error", type = exc.GetType().Name });
        }

        return lines;
    }

    private static object Info(Info info) => new
    {
        authors = info.Authors.ToArray(),
        sources = info.Sources.ToArray(),
        comments = info.Comments.Text,
    };

    // Insertion order is the order in content.xml: a reader must keep it
    private static object[] Parameters(StepParameters parameters) => parameters.Select(p => (object)new
    {
        name = p.Key,
        type = p.Value.Type,
        isRef = p.Value.IsRef,
        simple = p.Value.SimpleValue,
        content = p.Value.ContentValue?.Select(TraceRecorder.Item).ToArray(),
        group = p.Value.GroupValue == null ? null : Parameters(p.Value.GroupValue),
        numbers = p.Value.NumberSetValue == null ? null : new { min = p.Value.NumberSetValue.Minimum, max = p.Value.NumberSetValue.Maximum, step = p.Value.NumberSetValue.Step },
    }).ToArray();
}
