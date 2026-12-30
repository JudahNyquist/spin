using System;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

// Share a single in-flight text lookup across the player and all desktop views.
class Lyrics {
    public class Record {
        public string trackName {get;set;}
        public string artistName {get;set;}
        public string syncedLyrics {get;set;}
        public bool instrumental {get;set;}
        public double duration {get;set;}
    }
    readonly HttpClient client = new HttpClient(new HttpClientHandler { AllowAutoRedirect=false }) {
        Timeout=TimeSpan.FromSeconds(9),MaxResponseContentBufferSize=4000000
    };
    readonly JavaScriptSerializer json = new JavaScriptSerializer { MaxJsonLength=4000000 };
    DateTime retryAfter;
    string current;
    Task<object> pending;
    public Lyrics() {
        client.DefaultRequestHeaders.UserAgent.ParseAdd("Spin/1.1 (Windows desktop; https://spin.local/index.html)");
    }
    public async void Request(Media m,string token,Spin.View view) {
        string id=m.Id;
        if(String.IsNullOrEmpty(id) || (token!=id && token!=id+":retry")) return;
        if(current!=id || (token!=id && pending.IsCompleted)) {
            current=id;
            pending=Lookup(m,id);
        }
        object result=await pending;
        if(id==m.Id && !view.IsDisposed) view.Send(result);
    }
    static string Escape(string s) {return Uri.EscapeDataString(s??"");}
    static string Clean(string s) {
        return Regex.Replace(s??"", @"\s*[\(\[]\s*(feat\.?|ft\.?|with)\s+.*?[\)\]]","",RegexOptions.IgnoreCase).Trim();
    }
    static string Key(string s) {
        return Regex.Replace(Clean(s).ToLowerInvariant(),@"[^\p{L}\p{N}]","");
    }
    async Task<string> Get(string path) {
        if(DateTime.UtcNow<retryAfter) throw new InvalidOperationException();
        using(var response=await client.GetAsync("https://lrclib.net/api/"+path)) {
            if((int)response.StatusCode==429) {
                var delay=response.Headers.RetryAfter;
                retryAfter=(delay==null ? DateTime.UtcNow.AddMinutes(1) :
                    (delay.Date.HasValue ? delay.Date.Value.UtcDateTime : DateTime.UtcNow.Add(delay.Delta??TimeSpan.FromMinutes(1)))).AddSeconds(3);
            }
            if((int)response.StatusCode==404) return null;
            response.EnsureSuccessStatusCode();
            return await response.Content.ReadAsStringAsync();
        }
    }
    async Task<object> Lookup(Media m,string id) {
        try {
            await Task.Delay(450);
            if(id!=m.Id) return null;
            string title=m.Title, artist=m.Artist, album=m.Album;
            int duration=m.Duration;
            Record match=null;
            if(duration>0 && !String.IsNullOrEmpty(album)) {
                string body=await Get("get-cached?track_name="+Escape(title)+"&artist_name="+Escape(artist)
                    +"&album_name="+Escape(album)+"&duration="+duration);
                if(body!=null) match=json.Deserialize<Record>(body);
            }
            if(match==null || String.IsNullOrWhiteSpace(match.syncedLyrics)) {
                await Task.Delay(350);
                if(id!=m.Id) return null;
                string primary=Regex.Split(artist??"",@", |; | & | feat\. | ft\. ",RegexOptions.IgnoreCase)[0];
                string body=await Get("search?track_name="+Escape(Clean(title))+"&artist_name="+Escape(primary));
                var results=json.Deserialize<Record[]>(body??"[]");
                var best=results.Where(x=> Key(x.trackName)==Key(title) &&
                        Key(x.artistName).Contains(Key(primary)) && (duration==0 || Math.Abs(x.duration-duration)<=5))
                    .OrderByDescending(x=>!String.IsNullOrWhiteSpace(x.syncedLyrics))
                    .ThenBy(x=>Math.Abs(x.duration-duration)).FirstOrDefault();
                if(best!=null) match=best;
            }
            return new {type="words",id,text=match==null?null:match.syncedLyrics,
                status=match!=null && match.instrumental?"Instrumental track":"No timed lyrics found for this recording."};
        } catch(Exception) {
            return new {type="words",id,status=DateTime.UtcNow<retryAfter?
                "LRCLIB is busy. Try again later.":"Could not reach LRCLIB. Check your connection and retry."};
        }
    }
}
