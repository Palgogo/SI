using NUnit.Framework;
using SImulator.ViewModel.Model;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;

namespace SImulator.ViewModel.Tests;

public sealed class SettingsTests
{
    [TestCase("{}", 3)]
    [TestCase("{\"SelectionTime\":0}", 0)]
    [TestCase("{\"SelectionTime\":30}", 30)]
    public void JsonSettings_PreserveExistingSelectionTime(string json, int expected)
    {
        // The Linux host reads user.config with System.Text.Json.
        var settings = JsonSerializer.Deserialize<AppSettings>(json)!;
        Assert.That(settings.SelectionTime, Is.EqualTo(expected));
    }

    [TestCase(0)]
    [TestCase(2)]
    [TestCase(3)]
    [TestCase(30)]
    public void JsonSettings_RoundTripSelectionTime(int selectionTime)
    {
        var settings = new AppSettings { SelectionTime = selectionTime };
        var json = JsonSerializer.Serialize(settings);
        Assert.That(JsonSerializer.Deserialize<AppSettings>(json)!.SelectionTime, Is.EqualTo(selectionTime));
    }

    [TestCase("", 0)]
    [TestCase("<SelectionTime>0</SelectionTime>", 0)]
    [TestCase("<SelectionTime>3</SelectionTime>", 3)]
    [TestCase("<SelectionTime>30</SelectionTime>", 30)]
    public void LegacyXmlSettings_PreserveDisabledOrExplicitSelectionTime(string element, int expected)
    {
        using var stream = new MemoryStream(Encoding.UTF8.GetBytes($"<AppSettings>{element}</AppSettings>"));
        Assert.That(AppSettings.Load(stream).SelectionTime, Is.EqualTo(expected));
    }

    [TestCase(0)]
    [TestCase(2)]
    [TestCase(3)]
    [TestCase(30)]
    public void XmlSettings_RoundTripWritesSelectionTimeExplicitly(int selectionTime)
    {
        var settings = new AppSettings { SelectionTime = selectionTime };
        using var stream = new MemoryStream();
        settings.Save(stream);
        stream.Position = 0;
        var document = XDocument.Load(stream);
        Assert.That(document.Root!.Element(nameof(AppSettings.SelectionTime))?.Value, Is.EqualTo(selectionTime.ToString()));
        stream.Position = 0;
        Assert.That(AppSettings.Load(stream).SelectionTime, Is.EqualTo(selectionTime));
    }
}
