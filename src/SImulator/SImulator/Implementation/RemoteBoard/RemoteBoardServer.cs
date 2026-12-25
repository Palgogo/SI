using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.AspNetCore.StaticFiles;
using Microsoft.Extensions.FileProviders;
using Microsoft.Extensions.Hosting;
using SImulator.Properties;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.IO;
using System.Net.WebSockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Utils;
using Utils.Web;

namespace SImulator.Implementation.RemoteBoard;

/// <summary>
/// Serves the game board (webtable) to an external browser and bridges board messages over WebSocket.
/// </summary>
/// <remarks>
/// Replaces the embedded WebView2 where it cannot be rendered (e.g. under Wine/CrossOver on macOS).
/// The page gets a <c>window.chrome.webview</c> shim backed by WebSocket, so the board scripts stay unchanged.
/// Security:
/// <list type="bullet">
/// <item>the server listens on the loopback interface only;</item>
/// <item>the WebSocket requires the random session token from the board URL and the board origin,
/// so other pages opened in the browser cannot control the game;</item>
/// <item>only one board client is allowed at a time;</item>
/// <item>only the board files, the sounds folder and the media files sent to the board by the game are served.</item>
/// </list>
/// </remarks>
internal sealed class RemoteBoardServer : IAsyncDisposable
{
    /// <summary>
    /// WebSocket close status sent to a second board client.
    /// </summary>
    private const int BoardAlreadyOpenedCloseStatus = 4001;

    private const string ShimTemplate = """
        <style>html, html * { cursor: none !important; }</style>
        <script>
        (function () {
            // The board only shows the game: everything is selected in the host window
            ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'dblclick', 'auxclick', 'contextmenu', 'touchstart', 'touchend'].forEach(function (name) {
                window.addEventListener(name, function (e) { e.stopImmediatePropagation(); e.preventDefault(); }, { capture: true, passive: false });
            });
            var texts = __TEXTS__;
            var token = new URLSearchParams(location.hash.substring(1)).get('token') || '';
            var listeners = [];
            var queue = [];
            var ws = new WebSocket('ws://' + location.host + '/ws?token=' + encodeURIComponent(token));
            function showMessage(text) {
                var overlay = document.createElement('div');
                overlay.textContent = text;
                overlay.style.cssText = 'position:fixed;inset:0;z-index:100000;display:flex;align-items:center;justify-content:center;' +
                    'padding:2em;text-align:center;font:2em sans-serif;color:#fff;background:rgba(0,0,40,.92)';
                document.body.appendChild(overlay);
            }
            ws.onopen = function () { while (queue.length) { ws.send(queue.shift()); } };
            // Space and the right arrow work as Next even when the board window has the keyboard focus
            window.addEventListener('keydown', function (e) {
                if ((e.key !== ' ' && e.key !== 'ArrowRight') || e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) { return; }
                e.stopImmediatePropagation();
                e.preventDefault();
                if (!e.repeat && ws.readyState === 1) { ws.send('{"type":"move"}'); }
            }, true);
            // Board volume. Media elements can only be made quieter, so above 100% they go through Web Audio.
            // There a limiter keeps loud media from distortion
            var volume = __VOLUME__;
            var masters = [];
            var mediaElements = new Set();
            var mediaContext = null;
            var originalConnect = AudioNode.prototype.connect;
            function applyMaster(m) {
                m.gain.disconnect();
                originalConnect.call(m.gain, volume > 1 ? m.limiter : m.context.destination);
                m.gain.gain.value = volume;
            }
            function getMaster(context) {
                var m = masters.find(function (x) { return x.context === context; });
                if (!m) {
                    m = { context: context, gain: context.createGain(), limiter: context.createDynamicsCompressor() };
                    m.limiter.threshold.value = -3; m.limiter.knee.value = 0; m.limiter.ratio.value = 20;
                    m.limiter.attack.value = 0.002; m.limiter.release.value = 0.2;
                    originalConnect.call(m.limiter, context.destination);
                    masters = masters.filter(function (x) { return x.context.state !== 'closed'; });
                    masters.push(m);
                    applyMaster(m);
                }
                return m;
            }
            AudioNode.prototype.connect = function (output) {
                if (!(output instanceof AudioDestinationNode)) { return originalConnect.apply(this, arguments); }
                originalConnect.call(this, getMaster(this.context).gain);
                return output;
            };
            var volumeProperty = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
            function applyElement(m) {
                var url = m.currentSrc || m.src || '';
                // Media of other sites would become silent in Web Audio
                if (volume > 1 && !m.__siRouted && url.indexOf(location.origin + '/') === 0) {
                    mediaContext = mediaContext || new AudioContext();
                    mediaContext.resume();
                    mediaContext.createMediaElementSource(m).connect(mediaContext.destination);
                    m.__siRouted = true;
                }
                var own = m.__siVolume === undefined ? 1 : m.__siVolume;
                volumeProperty.set.call(m, m.__siRouted ? own : own * Math.min(1, volume));
            }
            Object.defineProperty(HTMLMediaElement.prototype, 'volume', {
                configurable: true,
                get: function () { return this.__siVolume === undefined ? 1 : this.__siVolume; },
                set: function (value) { this.__siVolume = value; applyElement(this); }
            });
            // The board starts videos with the autoplay attribute, without calling play()
            ['loadedmetadata', 'play'].forEach(function (name) {
                window.addEventListener(name, function (e) {
                    if (e.target instanceof HTMLMediaElement) { mediaElements.add(e.target); applyElement(e.target); }
                }, true);
            });
            function setVolume(value) {
                volume = value;
                masters.forEach(applyMaster);
                mediaElements.forEach(function (m) { if (!m.isConnected && m.paused) { mediaElements.delete(m); } else { applyElement(m); } });
            }
            // Sound test: left speaker, right speaker, music
            var soundTest = null;
            function startSoundTest() {
                var context = new AudioContext(), timers = [], music = new Audio('/sounds/round_themes.mp3');
                var overlay = document.createElement('div'), title = document.createElement('div'), stage = document.createElement('div');
                overlay.style.cssText = 'position:fixed;inset:0;z-index:99999;display:flex;flex-direction:column;gap:.6em;align-items:center;justify-content:center;' +
                    'padding:1em;text-align:center;font:bold 7vmin sans-serif;color:#fff;background:#0a0e30';
                title.textContent = texts.soundTest; title.style.cssText = 'font-size:4vmin;opacity:.7';
                overlay.append(title, stage);
                document.body.appendChild(overlay);
                function beeps(pan) {
                    [523, 659, 784].forEach(function (frequency, i) {
                        var o = context.createOscillator(), g = context.createGain(), p = context.createStereoPanner(), t = context.currentTime + 0.1 + i * 0.4;
                        o.frequency.value = frequency; p.pan.value = pan;
                        g.gain.setValueAtTime(0, t); g.gain.linearRampToValueAtTime(0.35, t + 0.02); g.gain.linearRampToValueAtTime(0, t + 0.35);
                        o.connect(g); g.connect(p); p.connect(context.destination);
                        o.start(t); o.stop(t + 0.4);
                    });
                }
                function run() {
                    stage.textContent = '◀ ' + texts.soundLeft; beeps(-1);
                    timers = [
                        setTimeout(function () { stage.textContent = texts.soundRight + ' ▶'; beeps(1); }, 1800),
                        setTimeout(function () { stage.textContent = '◀ ' + texts.soundBoth + ' ▶'; music.currentTime = 0; music.play(); }, 3600)
                    ];
                }
                music.onended = run;
                run();
                return function () { timers.forEach(clearTimeout); music.onended = null; music.pause(); context.close(); overlay.remove(); };
            }
            function setSoundTest(on) {
                if (on === (soundTest !== null)) { return; }
                if (on) { controlMedia('pause'); soundTest = startSoundTest(); } else { soundTest(); soundTest = null; }
            }
            if (__SOUNDTEST__) { window.addEventListener('DOMContentLoaded', function () { setSoundTest(true); }); }
            // Package media (served from /media/) created by the board, for media control from SImulator
            var packageMedia = new Set();
            var originalPlay = HTMLMediaElement.prototype.play;
            HTMLMediaElement.prototype.play = function () {
                if ((this.currentSrc || this.src || '').indexOf('/media/') >= 0) { packageMedia.add(this); }
                mediaElements.add(this);
                applyElement(this);
                return originalPlay.apply(this, arguments);
            };
            // The board plays package audio through Web Audio, which cannot be paused or rewound.
            // Such audio is recognized by its size and played by a controllable track instead
            var packageAudioSizes = new Set();
            var packageBuffers = new WeakSet();
            var savedPositions = new WeakMap();
            var track = null;
            var originalFetch = window.fetch;
            window.fetch = function (resource) {
                var url = String((resource && resource.url) || resource);
                return originalFetch.apply(this, arguments).then(function (response) {
                    if (url.indexOf('/media/') >= 0) {
                        var readBuffer = response.arrayBuffer.bind(response);
                        response.arrayBuffer = function () {
                            return readBuffer().then(function (data) { packageAudioSizes.add(data.byteLength); return data; });
                        };
                    }
                    return response;
                });
            };
            var originalDecode = BaseAudioContext.prototype.decodeAudioData;
            BaseAudioContext.prototype.decodeAudioData = function (data) {
                var isPackageAudio = packageAudioSizes.has(data.byteLength);
                return originalDecode.apply(this, arguments).then(function (buffer) {
                    if (isPackageAudio) { packageBuffers.add(buffer); }
                    return buffer;
                });
            };
            var sourcePrototype = AudioBufferSourceNode.prototype;
            var originalStart = sourcePrototype.start;
            var originalStop = sourcePrototype.stop;
            sourcePrototype.connect = function (output) {
                this.__siOutput = output;
                return AudioNode.prototype.connect.apply(this, arguments);
            };
            function createTrack(node, position) {
                var source = null, startedAt = 0, notified = false;
                var t = {
                    duration: node.buffer.duration,
                    ended: false,
                    isPlaying: function () { return source !== null; },
                    now: function () { return source ? Math.min(t.duration, position + node.context.currentTime - startedAt) : position; },
                    play: function () {
                        if (source) { return; }
                        if (t.ended) { position = 0; t.ended = false; }
                        var s = source = node.context.createBufferSource();
                        s.buffer = node.buffer;
                        s.connect(node.__siOutput || node.context.destination);
                        s.onended = function () {
                            if (source !== s) { return; }
                            source = null; position = t.duration; t.ended = true;
                            if (!notified && node.onended) { notified = true; node.onended(); }
                        };
                        startedAt = node.context.currentTime;
                        originalStart.call(s, 0, position);
                    },
                    pause: function () {
                        if (!source) { return; }
                        var s = source;
                        position = t.now(); source = null;
                        originalStop.call(s);
                    },
                    seek: function (value) {
                        var play = source !== null || t.ended;
                        t.pause();
                        t.ended = false;
                        position = Math.max(0, Math.min(t.duration - 0.05, value));
                        if (play) { t.play(); }
                    }
                };
                return t;
            }
            sourcePrototype.start = function (when, offset) {
                if (!this.buffer || !packageBuffers.has(this.buffer)) { return originalStart.apply(this, arguments); }
                if (track) { track.pause(); }
                track = this.__siTrack = createTrack(this, offset > 0 && savedPositions.has(this.buffer) ? savedPositions.get(this.buffer) : offset || 0);
                track.play();
            };
            sourcePrototype.stop = function () {
                if (!this.__siTrack) { return originalStop.apply(this, arguments); }
                this.__siTrack.pause();
                savedPositions.set(this.buffer, this.__siTrack.now());
                if (track === this.__siTrack) { track = null; }
            };
            function forEachMedia(action) {
                document.querySelectorAll('video, audio').forEach(function (m) {
                    if ((m.currentSrc || m.src || '').indexOf('/media/') >= 0) { packageMedia.add(m); }
                });
                packageMedia.forEach(function (m) { try { action(m); } catch (e) { } });
            }
            function seekElement(m, value) {
                if (!m.isConnected || !isFinite(m.duration)) { return; }
                var play = m.ended;
                m.currentTime = Math.max(0, Math.min(m.duration - 0.05, value));
                if (play) { m.play(); }
            }
            function controlMedia(action, value) {
                if (action === 'pause') { forEachMedia(function (m) { m.pause(); }); if (track) { track.pause(); } }
                else if (action === 'resume') { forEachMedia(function (m) { if (m.isConnected || !m.ended) { m.play(); } }); if (track) { track.play(); } }
                else if (action === 'restart') {
                    forEachMedia(function (m) { if (m.isConnected) { m.currentTime = 0; m.play(); } });
                    if (track) { track.seek(0); track.play(); }
                }
                else if (action === 'seek') { forEachMedia(function (m) { seekElement(m, value); }); if (track) { track.seek(value); } }
                else if (action === 'skip') { forEachMedia(function (m) { seekElement(m, m.currentTime + value); }); if (track) { track.seek(track.now() + value); } }
                reportMedia();
            }
            // Tells SImulator what is being played
            var lastState = '';
            function reportMedia() {
                var current = null;
                forEachMedia(function (m) { if (m.isConnected && isFinite(m.duration) && (!current || current.ended)) { current = m; } });
                var state = { type: '__siMediaState', position: 0, duration: 0, playing: false };
                if (current && !(current.ended && track && track.isPlaying())) {
                    state.position = current.currentTime; state.duration = current.duration; state.playing = !current.paused && !current.ended;
                } else if (track) {
                    state.position = track.now(); state.duration = track.duration; state.playing = track.isPlaying();
                }
                var text = JSON.stringify(state);
                if (text !== lastState && ws.readyState === 1) { lastState = text; ws.send(text); }
            }
            setInterval(reportMedia, 250);
            ws.onmessage = function (e) {
                var data = JSON.parse(e.data);
                if (data && data.type === '__siSound') { setVolume(data.volume); setSoundTest(data.test); return; }
                if (data && data.type === '__siClose') { window.close(); return; }
                if (data && data.type === '__siMediaControl') { controlMedia(data.action, data.value); return; }
                listeners.slice().forEach(function (l) { l({ data: data }); });
            };
            ws.onclose = function (e) { showMessage(e.code === __BUSY__ ? texts.alreadyOpened : texts.disconnected); };
            window.chrome = window.chrome || {};
            window.chrome.webview = {
                postMessage: function (msg) {
                    var text = JSON.stringify(msg, function (k, v) { return v instanceof Error ? String(v) : v; });
                    if (ws.readyState === 1) { ws.send(text); } else if (ws.readyState === 0) { queue.push(text); }
                },
                addEventListener: function (type, l) { if (type === 'message') { listeners.push(l); } },
                removeEventListener: function (type, l) { listeners = listeners.filter(function (x) { return x !== l; }); }
            };
        })();
        </script>
        """;

    private const string MediaStatePrefix = "{\"type\":\"__siMediaState\"";

    private static readonly JsonSerializerOptions MediaStateOptions = new(JsonSerializerDefaults.Web);

    /// <summary>
    /// Package media being played on the board. Zero duration means that there is no media.
    /// </summary>
    internal sealed record MediaState(double Position = 0, double Duration = 0, bool Playing = false);

    /// <summary>
    /// Raised (on a background thread) when the played media or its position changes.
    /// </summary>
    internal static event Action<MediaState>? MediaStateChanged;

    private static double _volume = 1;
    private static bool _isSoundTest;
    private static int _runningCount;

    private static event Action? SoundChanged;

    /// <summary>
    /// Is any board server running.
    /// </summary>
    internal static bool IsAnyRunning => _runningCount > 0;

    /// <summary>
    /// Board volume: 1 is the original volume of the media.
    /// </summary>
    internal static double Volume
    {
        get => _volume;
        set { if (_volume != value) { _volume = value; SoundChanged?.Invoke(); } }
    }

    /// <summary>
    /// Does the board play the sound test.
    /// </summary>
    internal static bool IsSoundTest
    {
        get => _isSoundTest;
        set { if (_isSoundTest != value) { _isSoundTest = value; SoundChanged?.Invoke(); } }
    }

    private readonly WebApplication _app;
    private readonly IWebInterop _interop;
    private readonly byte[] _token;
    private readonly string _origin;
    private readonly object _clientLock = new();
    private readonly SemaphoreSlim _sendLock = new(1, 1);
    private readonly ConcurrentDictionary<string, string> _mediaIdsByPath = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, string> _mediaPathsById = new();
    private WebSocket? _client;

    /// <summary>
    /// Board URL. Contains the session token in the fragment, so it is not sent in HTTP requests.
    /// </summary>
    public string Url { get; }

    private RemoteBoardServer(WebApplication app, IWebInterop interop, int port, string token)
    {
        _app = app;
        _interop = interop;
        _token = Encoding.ASCII.GetBytes(token);
        _origin = $"http://127.0.0.1:{port}";
        Url = $"{_origin}/webtable/index.html#token={token}";

        _interop.SendJsonMessage += OnSendJsonMessage;
        SoundChanged += OnSoundChanged;
        Interlocked.Increment(ref _runningCount);
    }

    public static async Task<RemoteBoardServer> StartAsync(IWebInterop interop, int port)
    {
        var baseDir = AppDomain.CurrentDomain.BaseDirectory;
        var builder = WebApplication.CreateBuilder(new WebApplicationOptions { ContentRootPath = baseDir });
        builder.WebHost.UseUrls($"http://127.0.0.1:{port}/");

        var app = builder.Build();
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(16));
        var server = new RemoteBoardServer(app, interop, port, token);

        var shim = ShimTemplate
            .Replace("__TEXTS__", JsonSerializer.Serialize(new
            {
                alreadyOpened = Resources.BrowserBoardAlreadyOpened,
                disconnected = Resources.BrowserBoardDisconnected,
                soundTest = Resources.BrowserBoardSoundTest,
                soundLeft = Resources.BrowserBoardSoundLeft,
                soundRight = Resources.BrowserBoardSoundRight,
                soundBoth = Resources.BrowserBoardSoundBoth,
            }))
            .Replace("__BUSY__", BoardAlreadyOpenedCloseStatus.ToString());

        app.UseWebSockets();

        app.MapGet("/webtable/index.html", async () =>
        {
            var html = await File.ReadAllTextAsync(Path.Combine(baseDir, "webtable", "index.html"));
            var page = shim.Replace("__VOLUME__", JsonSerializer.Serialize(Volume)).Replace("__SOUNDTEST__", IsSoundTest ? "true" : "false");
            return Results.Content(html.Replace("<head>", "<head>" + page), "text/html; charset=utf-8");
        });

        var contentTypes = new FileExtensionContentTypeProvider();

        app.MapGet("/media/{id}", (string id) =>
        {
            if (!server._mediaPathsById.TryGetValue(id, out var path) || !File.Exists(path))
            {
                return Results.NotFound();
            }

            if (!contentTypes.TryGetContentType(path, out var contentType))
            {
                contentType = "application/octet-stream";
            }

            return Results.File(path, contentType, enableRangeProcessing: true);
        });

        app.Map("/ws", server.HandleWebSocketAsync);

        foreach (var folder in new[] { "webtable", "sounds" })
        {
            var folderPath = Path.Combine(baseDir, folder);

            if (Directory.Exists(folderPath))
            {
                app.UseStaticFiles(new StaticFileOptions
                {
                    FileProvider = new PhysicalFileProvider(folderPath),
                    RequestPath = "/" + folder,
                    ServeUnknownFileTypes = true,
                });
            }
        }

        await app.StartAsync();

        return server;
    }

    private async Task HandleWebSocketAsync(HttpContext context)
    {
        if (!context.WebSockets.IsWebSocketRequest)
        {
            context.Response.StatusCode = StatusCodes.Status400BadRequest;
            return;
        }

        var token = Encoding.ASCII.GetBytes(context.Request.Query["token"].ToString());

        if (context.Request.Headers.Origin != _origin || !CryptographicOperations.FixedTimeEquals(token, _token))
        {
            context.Response.StatusCode = StatusCodes.Status403Forbidden;
            return;
        }

        using var socket = await context.WebSockets.AcceptWebSocketAsync();

        lock (_clientLock)
        {
            if (_client == null)
            {
                _client = socket;
            }
        }

        if (_client != socket)
        {
            await socket.CloseAsync((WebSocketCloseStatus)BoardAlreadyOpenedCloseStatus, "Board is already opened", context.RequestAborted);
            return;
        }

        try
        {
            await ReceiveMessagesAsync(socket, context.RequestAborted);
        }
        finally
        {
            lock (_clientLock)
            {
                _client = null;
            }

            MediaStateChanged?.Invoke(new MediaState());
        }
    }

    private async Task ReceiveMessagesAsync(WebSocket socket, CancellationToken cancellationToken)
    {
        try
        {
            var buffer = new byte[64 * 1024];
            using var message = new MemoryStream();

            while (socket.State == WebSocketState.Open)
            {
                var result = await socket.ReceiveAsync(buffer, cancellationToken);

                if (result.MessageType == WebSocketMessageType.Close)
                {
                    break;
                }

                message.Write(buffer, 0, result.Count);

                if (!result.EndOfMessage)
                {
                    continue;
                }

                var text = Encoding.UTF8.GetString(message.GetBuffer(), 0, (int)message.Length);
                message.SetLength(0);

                if (text.StartsWith(MediaStatePrefix, StringComparison.Ordinal))
                {
                    MediaStateChanged?.Invoke(JsonSerializer.Deserialize<MediaState>(text, MediaStateOptions) ?? new MediaState());
                    continue;
                }

                // WebView2 raises WebMessageReceived on the UI thread; keep the same contract
                await UI.ExecuteAsync(
                    () =>
                    {
                        _interop.OnMessage(text);
                        return true;
                    },
                    exc => Trace.TraceError(exc.ToString()));
            }
        }
        catch (Exception exc) when (exc is WebSocketException or OperationCanceledException)
        {
        }
    }

    /// <summary>
    /// Controls package media (video and audio) on the board.
    /// </summary>
    /// <param name="action">pause, resume, restart, seek (to a position) or skip (relative to the current position).</param>
    /// <param name="value">Seconds for seek and skip.</param>
    public void ControlMedia(string action, double value = 0) => SendShimMessage(new { type = "__siMediaControl", action, value });

    /// <summary>
    /// Asks the board window to close itself.
    /// </summary>
    public void CloseBoard() => SendShimMessage(new { type = "__siClose" });

    /// <summary>
    /// Asks the board window to close itself and waits until the request is sent.
    /// </summary>
    public Task CloseBoardAsync()
    {
        var client = _client;

        return client == null
            ? Task.CompletedTask
            : SendAsync(client, Encoding.UTF8.GetBytes(JsonSerializer.Serialize(new { type = "__siClose" })));
    }

    private void OnSoundChanged() => SendShimMessage(new { type = "__siSound", volume = Volume, test = IsSoundTest });

    private void SendShimMessage(object message)
    {
        var client = _client;

        if (client != null)
        {
            _ = SendAsync(client, Encoding.UTF8.GetBytes(JsonSerializer.Serialize(message)));
        }
    }

    private void OnSendJsonMessage(string json)
    {
        var client = _client;

        if (client == null)
        {
            return;
        }

        _ = SendAsync(client, Encoding.UTF8.GetBytes(RewriteLocalPaths(json)));
    }

    private async Task SendAsync(WebSocket socket, byte[] payload)
    {
        await _sendLock.WaitAsync();

        try
        {
            if (socket.State == WebSocketState.Open)
            {
                await socket.SendAsync(payload, WebSocketMessageType.Text, true, CancellationToken.None);
            }
        }
        catch (WebSocketException)
        {
        }
        finally
        {
            _sendLock.Release();
        }
    }

    /// <summary>
    /// Replaces local file paths and file:// URIs with media URLs served by this server, so the external browser can load package media.
    /// </summary>
    /// <remarks>
    /// Only the files referenced in the board messages become available to the browser.
    /// </remarks>
    private string RewriteLocalPaths(string json)
    {
        var node = JsonNode.Parse(json);

        if (node == null)
        {
            return json;
        }

        Rewrite(node);
        return node.ToJsonString();
    }

    private void Rewrite(JsonNode node)
    {
        switch (node)
        {
            case JsonObject obj:
                foreach (var key in obj.Select(p => p.Key).ToArray())
                {
                    if (obj[key] is { } child && TryRewriteValue(child) is { } replacement)
                    {
                        obj[key] = replacement;
                    }
                    else if (obj[key] is { } nested)
                    {
                        Rewrite(nested);
                    }
                }

                break;

            case JsonArray array:
                for (var i = 0; i < array.Count; i++)
                {
                    if (array[i] is { } child && TryRewriteValue(child) is { } replacement)
                    {
                        array[i] = replacement;
                    }
                    else if (array[i] is { } nested)
                    {
                        Rewrite(nested);
                    }
                }

                break;
        }
    }

    private JsonNode? TryRewriteValue(JsonNode node)
    {
        if (node is not JsonValue value || !value.TryGetValue<string>(out var text) || !TryGetLocalPath(text, out var path))
        {
            return null;
        }

        var id = _mediaIdsByPath.GetOrAdd(path, _ => Convert.ToHexString(RandomNumberGenerator.GetBytes(16)));
        _mediaPathsById[id] = path;

        return JsonValue.Create($"/media/{id}");
    }

    private static bool TryGetLocalPath(string text, out string path)
    {
        path = "";

        if (text.StartsWith("file:", StringComparison.OrdinalIgnoreCase))
        {
            if (!Uri.TryCreate(text, UriKind.Absolute, out var uri) || !uri.IsFile || uri.IsUnc)
            {
                return false;
            }

            text = uri.LocalPath;
        }

        // Local paths only: drive paths on Windows (C:\... or C:/...), absolute paths of existing files on Unix;
        // network (UNC) paths are not allowed
        var isWindowsPath = text.Length > 3 && char.IsAsciiLetter(text[0]) && text[1] == ':' && (text[2] == '\\' || text[2] == '/');
        var isUnixPath = !OperatingSystem.IsWindows() && text.Length > 1 && text[0] == '/' && text[1] != '/' && File.Exists(text);

        if (!isWindowsPath && !isUnixPath)
        {
            return false;
        }

        try
        {
            path = Path.GetFullPath(text);
            return true;
        }
        catch (Exception exc) when (exc is ArgumentException or NotSupportedException or PathTooLongException)
        {
            return false;
        }
    }

    public async ValueTask DisposeAsync()
    {
        _interop.SendJsonMessage -= OnSendJsonMessage;
        SoundChanged -= OnSoundChanged;
        Interlocked.Decrement(ref _runningCount);
        _client?.Abort();

        // Do not wait for a video that is still being sent to the board (the default timeout is 30 s)
        await _app.StopAsync(TimeSpan.FromSeconds(1));
        await _app.DisposeAsync();
    }
}
