using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Windows.Media.Control;
using Windows.Storage.Streams;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Manager = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager;
using Status = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus;

// All calls and continuations run on the Forms UI thread.
class Media
{
    Manager manager;
    Session session;
    string key, id, art;
    DateTime retryArt;
    long lastStamp;
    double lastPos, anchor;
    DateTime anchoredAt;
    bool advancing;
    string previousError;
    public bool IsPlaying { get { return advancing; } }
    public object Track, Clock;
    public string Id,Title,Artist,Album;
    public int Duration;
    public Action<object> Send;
    public bool Busy;

    static bool Playing(Session s) {
        return s.GetPlaybackInfo().PlaybackStatus == Status.Playing;
    }
    static string Name(Session s) {
        var app = s.SourceAppUserModelId.ToLowerInvariant();
        if (app.Contains("spotify")) return "Spotify";
        if (app.Contains("applemusic") || app.Contains("apple.music") || app.Contains("itunes")) return "Apple Music";
        return "Windows media";
    }

    public async Task Refresh(bool any)
    {
        if (Busy) return;
        Busy = true;
        try {
            if (manager == null) manager = await Manager.RequestAsync().AsTask().TimeoutAfter(5000);
            var source = manager.GetSessions().Where(s => any || Name(s) != "Windows media")
                .OrderByDescending(Playing).ThenByDescending(s => s.SourceAppUserModelId == manager.GetCurrentSessionId()).FirstOrDefault();
            session = source;
            if (source == null) { Reset(""); return; }
            var info = await source.TryGetMediaPropertiesAsync().AsTask().TimeoutAfter(3500);
            if (info == null || String.IsNullOrWhiteSpace(info.Title)) { Reset(""); return; }
            string next = String.Join("\n", source.SourceAppUserModelId, info.Artist, info.Title, info.AlbumTitle);
            bool changed = key != next;
            if (changed) {
                previousError = null;
                key = next;
                id = Guid.NewGuid().ToString("N");
                Id=id; Title=info.Title; Artist=info.Artist; Album=info.AlbumTitle;
                Duration=0;
                art = null;
                retryArt = DateTime.MinValue;
            }
            // Some clients publish the thumbnail a little later than the track.
            if (changed || (DateTime.UtcNow >= retryArt && info.Thumbnail != null)) {
                string picture = null;
                try {
                    if (info.Thumbnail != null)
                        picture = await ReadCover(info.Thumbnail).TimeoutAfter(3000);
                } catch (Exception) { }
                retryArt = DateTime.UtcNow.AddSeconds(picture == null ? 4 : (changed ? 2 : 45));
                if (picture != null) art = picture;
                Track = new { type="song", id, title=info.Title, artist=info.Artist, album=info.AlbumTitle,
                              source=Name(source), art };
                Send(Track);
            }
            var playback = source.GetPlaybackInfo();
            var line = source.GetTimelineProperties();
            bool playing = playback.PlaybackStatus == Status.Playing;
            double raw = Math.Max(0, line.Position.TotalSeconds);
            double duration = Math.Max(0, line.EndTime.TotalSeconds);
            Duration=(int)Math.Round(duration);
            var now = DateTime.UtcNow;
            // Repeated samples may carry a stale position. Preserve progress over pauses.
            if (changed || lastStamp != line.LastUpdatedTime.Ticks || lastPos != raw) {
                double lag = (now - line.LastUpdatedTime.UtcDateTime).TotalSeconds;
                anchor = raw + (playing && lag > 0 && lag < duration - raw ? lag : 0);
                anchoredAt = now;
                lastStamp = line.LastUpdatedTime.Ticks;
                lastPos = raw;
            } else if (advancing != playing) {
                if (advancing) anchor += (now - anchoredAt).TotalSeconds;
                anchoredAt = now;
            }
            advancing = playing;
            double position = anchor + (playing ? (now - anchoredAt).TotalSeconds : 0);
            Clock = new {type="clock", playing, position, duration, seek=playback.Controls.IsPlaybackPositionEnabled};
            Send(Clock);
        } catch (Exception) {
            manager = null;
            Reset("Windows media unavailable");
        } finally { Busy = false; }
    }

    void Reset(string error)
    {
        if (previousError==error && key==null) return;
        previousError=error;
        advancing=false;
        key = null; Id=null; Clock = null; session = null;
        Track = new { type="song", title="", error };
        Send(Track);
    }

    static async Task<string> ReadCover(IRandomAccessStreamReference thumbnail)
    {
        using (var stream = await thumbnail.OpenReadAsync().AsTask()) {
            if (stream.Size == 0 || stream.Size > 16000000) return null;
            using (var reader = new DataReader(stream)) {
                var size = await reader.LoadAsync((uint)stream.Size).AsTask();
                var bytes = new byte[size];
                reader.ReadBytes(bytes);
                return await Task.Run(() => {
                    using (var input = new MemoryStream(bytes))
                    using (var picture = Image.FromStream(input))
                    using (var output = new MemoryStream()) {
                        if (picture.Width <= 1024 && picture.Height <= 1024)
                            picture.Save(output, System.Drawing.Imaging.ImageFormat.Png);
                        else using (var resized = new Bitmap(picture, 900, 900))
                            resized.Save(output, System.Drawing.Imaging.ImageFormat.Jpeg);
                        return "data:image/" + (picture.Width <= 1024 && picture.Height <= 1024 ? "png" : "jpeg")
                            + ";base64," + Convert.ToBase64String(output.ToArray());
                    }
                });
            }
        }
    }

    public async void Command(string command)
    {
        var s = session;
        if (s == null) return;
        try {
            bool ok = false;
            double seconds;
            if (command == "toggle") ok = await s.TryTogglePlayPauseAsync().AsTask();
            else if (command == "prev") ok = await s.TrySkipPreviousAsync().AsTask();
            else if (command == "next") ok = await s.TrySkipNextAsync().AsTask();
            else if (command.StartsWith("seek:") && Double.TryParse(command.Substring(5),out seconds)
                && seconds >= 0 && seconds <= s.GetTimelineProperties().EndTime.TotalSeconds)
                ok = await s.TryChangePlaybackPositionAsync(TimeSpan.FromSeconds(seconds).Ticks).AsTask();
            if (ok) return;
        } catch (Exception) { }
        Send(new { type="notice", text="The player did not accept that control." });
    }
}

static class Helpers
{
    public static Task<T> AsTask<T>(this Windows.Foundation.IAsyncOperation<T> op) {
        var result = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        op.Completed = (a, status) => {
            try { result.TrySetResult(a.GetResults()); }
            catch (Exception ex) { result.TrySetException(ex); }
        };
        return result.Task;
    }
    public static string GetCurrentSessionId(this Manager m) {
        var s = m.GetCurrentSession();
        return s == null ? "" : s.SourceAppUserModelId;
    }
    public static async Task<T> TimeoutAfter<T>(this Task<T> task, int ms) {
        if (await Task.WhenAny(task, Task.Delay(ms)) != task) throw new TimeoutException();
        return await task;
    }
}
