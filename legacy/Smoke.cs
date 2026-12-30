using System;
using System.IO;
using System.Threading.Tasks;
using Microsoft.Web.WebView2.Core;

static class Smoke {
    public static async void Run(Spin.View v,Media media,Action quit) {
        var dir=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"..","build");
        string report=Path.Combine(dir,"report.txt");
        try {
            var w=v.web.CoreWebView2;
            await w.ExecuteScriptAsync("store('plays',s=>s.clear()).then(updateStack)");
            await Task.Delay(750);
            File.WriteAllText(report,"Idle "+await w.ExecuteScriptAsync("document.body.className+' scene '+config.scene+' active '+$('nav .active')?.textContent")+"\n");
            using(var output=File.Create(Path.Combine(dir,"idle.png")))
                await w.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,output);
            string status="No session";
            media.Send=o=>{
                var type=o.GetType();
                if(type.GetProperty("error")!=null) {
                    string error=(string)type.GetProperty("error").GetValue(o);
                    if(error!="") status=error;
                }
                if(type.GetProperty("source")!=null) {
                    string art=(string)type.GetProperty("art").GetValue(o);
                    status=type.GetProperty("source").GetValue(o)+" session, cover supplied = "+!String.IsNullOrEmpty(art);
                    if(!String.IsNullOrEmpty(art)) v.Send(o);
                }
            };
            await media.Refresh(false);
            await Task.Delay(650);
            File.AppendAllText(report,status+"\n"+await w.ExecuteScriptAsync("$('#art').src.startsWith('data:image/') && $('#art').naturalWidth>0 && $('#art').src===$('.label img').src")+" live sleeve and label\n");
            File.AppendAllText(report,"Windows wallpaper readable = "+(Desktop.Wallpaper(System.Windows.Forms.Screen.PrimaryScreen).Length>0)+"\n");
            using (var hidden=new Spin.View(System.Windows.Forms.Screen.PrimaryScreen)) {
                File.AppendAllText(report,"Hidden desktop attachment = "+Desktop.Attach(hidden,hidden.screen)+"\n");
            }
            var img="data:image/png;base64,"+Convert.ToBase64String(File.ReadAllBytes(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"room","night.png")));
            var tick=new {type="clock",playing=true,duration=215,position=32,seek=true};
            v.Send(new {type="song",id="one",title="Track one",album="Evening",artist="Test",art=img});
            v.Send(tick);
            await Task.Delay(650);
            v.Send(new {type="song",id="two",title="Amber Skies",album="Side A",artist="Studio Spin",source="Spotify"});
            v.Send(tick);
            await Task.Delay(650);
            string[] checks={
                "config.scene===0 && config.background && config.lyrics==='wall' && $('#monitors').childElementCount>1",
                "body.classList.contains('playing') && getComputedStyle($('.spin')).animationPlayState==='running'",
                "$('#stack .top img')?.src.startsWith('data:image/')",
                "$('#song').textContent==='Amber Skies' && $('#artist').textContent.includes('Studio Spin')",
                "parseLrc('[00:10.50][00:18.25]cue')[1].at===18.25",
                "lines=parseLrc('[00:31.00]Test cue');render();$('#line').textContent==='Test cue'",
                "settings({config:{...defaults,lyrics:'subtitles'}});$('#line').offsetWidth>0",
                "receive({type:'rest',value:true});getComputedStyle($('.spin')).animationPlayState==='paused'",
                "receive({type:'rest',value:false});settings({config:{...defaults,scene:1,lyrics:'sleeve'}});$('#vellum').offsetWidth>0"
            };
            foreach(var check in checks) File.AppendAllText(report,await w.ExecuteScriptAsync(check)+" "+check+"\n");
            await Task.Delay(480);
            using(var output=File.Create(Path.Combine(dir,"night.png")))
                await w.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,output);
            v.Send(new {type="clock",playing=false,duration=215,position=37,seek=true});
            await Task.Delay(100);
            File.AppendAllText(report,await w.ExecuteScriptAsync("getComputedStyle($('.spin')).animationPlayState==='paused'")+" paused\n");
            await w.ExecuteScriptAsync("$('#stack').click()");
            await Task.Delay(350);
            File.AppendAllText(report,await w.ExecuteScriptAsync("all('.row').length===2")+" history\n");
            await w.ExecuteScriptAsync("$('#albums').click()");
            await Task.Delay(250);
            File.AppendAllText(report,await w.ExecuteScriptAsync("$('.row strong').textContent==='Side A'")+" latest album\n");
            await w.ExecuteScriptAsync("openPanel();settings({config:{...defaults,scene:2}})");
            await Task.Delay(600);
            using(var output=File.Create(Path.Combine(dir,"overhead.png")))
                await w.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,output);
        } catch(Exception ex) {File.AppendAllText(report,ex.ToString());}
        quit();
    }
}
