using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;
using System.Linq;
using System.IO;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Microsoft.Win32;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

public class Options {
    public int scene=0;
    public bool restCovered=true;
    public string lyrics="wall";
    public bool background=true, any=false, desktop=false, all=false, automatic=false;
    public List<string> screens=new List<string>();
}

class Spin : ApplicationContext
{
    static readonly string root=AppDomain.CurrentDomain.BaseDirectory;
    static readonly string folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Spin");
    static readonly string path=Path.Combine(folder,"options.json");
    const string run=@"Software\Microsoft\Windows\CurrentVersion\Run";
    static readonly string[] scenes={"Listening Room","After Hours","Turntable"};
    static readonly string[] modes={"off","wall","sleeve","subtitles"};
    static readonly JavaScriptSerializer json=new JavaScriptSerializer {MaxJsonLength=64000000};
    readonly List<View> views=new List<View>();
    readonly Timer timer=new Timer {Interval=850};
    readonly Media media=new Media();
    readonly Lyrics lyrics=new Lyrics();
    Options config=new Options();
    View player;
    NotifyIcon tray;
    Task<CoreWebView2Environment> env;
    bool quitting;
    int ticks;
    string displays;
    readonly bool test;
    public static Icon Logo;
    static System.Threading.EventWaitHandle wake;
    static System.Threading.RegisteredWaitHandle listen;

    [STAThread] static void Main(string[] args)
    {
        bool check=args.Contains("--test");
        Desktop.SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Logo=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        Directory.CreateDirectory(folder);
        bool first;
        using (wake=new System.Threading.EventWaitHandle(false,System.Threading.EventResetMode.AutoReset,
                check ? null : @"Local\Spin.ShowRoom.v1",out first)) {
            if (!first) { wake.Set(); return; }
            var app=new Spin(check);
            Application.Run(app);
            if (listen!=null) listen.Unregister(null);
        }
    }

    Spin(bool check)
    {
        test=check;
        if (!test) {
            try { config=json.Deserialize<Options>(File.ReadAllText(path)) ?? new Options(); } catch (Exception) {}
            if (!modes.Contains(config.lyrics)) config.lyrics="wall";
            if (config.scene<0 || config.scene>2) config.scene=0;
            if (config.screens==null) config.screens=new List<string>();
            tray=new NotifyIcon {Text="Spin",Icon=Logo,Visible=true};
            tray.DoubleClick+=(s,e)=>Open();
            Menu();
        }
        media.Send=Broadcast;
        var context=System.Threading.SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        if (!test) listen=System.Threading.ThreadPool.RegisterWaitForSingleObject(wake,(s,t)=>context.Post(_=>Open(),null),null,-1,false);
        var webOptions=new CoreWebView2EnvironmentOptions();
        webOptions.AdditionalBrowserArguments="--disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling";
        env=CoreWebView2Environment.CreateAsync(null, test ? Path.Combine(root,"..","build","checkprofile") : Path.Combine(folder,"Web"),webOptions);
        if (!config.desktop || test) Open();
        else Rebuild();
        timer.Tick+=Tick;
        if (!test) timer.Start();
    }

    static bool Startup {
        get {
            using(var k=Registry.CurrentUser.OpenSubKey(run))
                return k!=null && k.GetValue("Spin") as string == "\""+Application.ExecutablePath+"\"";
        }
        set {
            using(var k=Registry.CurrentUser.CreateSubKey(run)) {
                if (value) k.SetValue("Spin","\""+Application.ExecutablePath+"\"");
                else k.DeleteValue("Spin",false);
            }
        }
    }
    IEnumerable<Screen> Targets() {
        var selected=Screen.AllScreens.Where(x=>config.all || config.screens.Contains(x.DeviceName)).ToArray();
        return selected.Length==0 ? new[]{Screen.PrimaryScreen} : selected;
    }
    string DisplayKey() { return String.Join(";",Screen.AllScreens.Select(s=>s.DeviceName+s.Bounds)); }
    void Menu() {
        var menu=new ContextMenuStrip();
        menu.Items.Add("Open Spin",null,(s,e)=>Open());
        menu.Items.Add(new ToolStripSeparator());
        for(int i=0;i<3;i++) {
            int ix=i;
            menu.Items.Add(new ToolStripMenuItem(scenes[i],null,(s,e)=>Change("scene:"+ix)){Checked=config.scene==i});
        }
        var lyrics=new ToolStripMenuItem("Lyrics");
        foreach(var mode in modes)
            lyrics.DropDownItems.Add(new ToolStripMenuItem(System.Globalization.CultureInfo.CurrentCulture.TextInfo.ToTitleCase(mode),null,
                (s,e)=>Change("lyrics:"+mode)){Checked=config.lyrics==mode});
        menu.Items.Add(lyrics);
        menu.Items.Add(new ToolStripMenuItem("Use Windows wallpaper",null,(s,e)=>Change("background")){Checked=!config.background});
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add(new ToolStripMenuItem("Show on desktop",null,(s,e)=>Change("desktop")){Checked=config.desktop});
        menu.Items.Add(new ToolStripMenuItem("Pause when covered",null,(s,e)=>Change("restCovered")){Checked=config.restCovered});
        var screens=new ToolStripMenuItem("Displays");
        screens.DropDownItems.Add(new ToolStripMenuItem("All displays",null,(s,e)=>Change("all")){Checked=config.all});
        int n=0;
        foreach(var screen in Screen.AllScreens) {
            int ix=n++;
            screens.DropDownItems.Add(new ToolStripMenuItem("Display "+n+"   "+screen.Bounds.Width+" × "+screen.Bounds.Height,null,
                (s,e)=>Change("screen:"+ix)){Checked=Targets().Contains(screen)});
        }
        menu.Items.Add(screens);
        menu.Items.Add(new ToolStripMenuItem("Launch at login",null,(s,e)=>Change("startup")){Checked=Startup});
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Quit Spin",null,(s,e)=>Quit());
        var old=tray.ContextMenuStrip;
        tray.ContextMenuStrip=menu;
        if (old!=null) old.Dispose();
    }
    void Change(string cmd) {
        int n;
        bool rebuild=false;
        if (cmd.StartsWith("scene:") && Int32.TryParse(cmd.Substring(6),out n) && n>=0 && n<3) config.scene=n;
        else if (cmd.StartsWith("lyrics:") && modes.Contains(cmd.Substring(7))) config.lyrics=cmd.Substring(7);
        else if (cmd=="background") config.background=!config.background;
        else if (cmd=="startup") {
            try { Startup=!Startup; } catch(Exception) { Broadcast(new {type="notice",text="Windows blocked the startup change."}); }
        }
        else if (cmd=="any") config.any=!config.any;
        else if (cmd=="restCovered") config.restCovered=!config.restCovered;
        else if (cmd=="automatic") {
            config.automatic=!config.automatic;
            if (config.automatic && config.lyrics=="off") config.lyrics="wall";
        }
        else if (cmd=="desktop") {config.desktop=!config.desktop;rebuild=true;}
        else if (cmd=="all") { config.all=true;rebuild=true; }
        else if (cmd.StartsWith("screen:") && Int32.TryParse(cmd.Substring(7),out n) && n>=0 && n<Screen.AllScreens.Length) {
            var name=Screen.AllScreens[n].DeviceName;
            var items=Targets().Select(s=>s.DeviceName).ToList();
            if (config.all) items=new List<string>{name};
            else if (!items.Remove(name) || items.Count==0) items.Add(name);
            config.all=false;config.screens=items;rebuild=true;
        } else return;
        if (rebuild) Rebuild();
        if (!config.desktop && (player==null || !player.Visible) && cmd=="desktop") Open();
        Save();
    }
    void Save() {
        try {File.WriteAllText(path,json.Serialize(config));} catch (IOException) {}
        Menu();
        foreach(var v in views.ToArray()) Settings(v);
    }
    void Settings(View v) {
        if (!v.ready) return;
        v.Send(new { type="options", config, startup=!test && Startup, wall=v.screen!=null,
            monitors=Screen.AllScreens.Select((s,i)=>new { label="Display "+(i+1)+" · "+s.Bounds.Width+" × "+s.Bounds.Height, active=Targets().Contains(s) }).ToArray() });
        if (!config.background) v.LoadPaper();
        else v.ResetPaper();
    }
    void Open() {
        if (quitting) return;
        if (player==null || player.IsDisposed) {
            player=new View(null);
            views.Add(player);
            player.FormClosing+=(s,e)=>{
                if (quitting || e.CloseReason!=CloseReason.UserClosing) return;
                e.Cancel=true;
                player.Hide();
                if (!config.desktop) tray.ShowBalloonTip(2500,"Spin","Spin is still following music. Right-click the tray record to quit.",ToolTipIcon.Info);
            };
            if(test) {player.Location=new Point(-8000,-8000);player.ClientSize=new Size(1440,810);}
            player.Show();
            Load(player);
        } else {
            if (!player.Visible) player.Show();
            if (player.WindowState==FormWindowState.Minimized) player.WindowState=FormWindowState.Normal;
            player.Activate();
        }
    }
    void Rebuild() {
        displays=DisplayKey();
        foreach(var v in views.Where(x=>x.screen!=null).ToArray()) {
            views.Remove(v);
            v.Dispose();
        }
        if (!config.desktop) return;
        foreach(var screen in Targets()) {
            var v=new View(screen);
            if (!Desktop.Attach(v,screen)) {
                v.Dispose();
                config.desktop=false;
                Rebuild();
                Open();
                tray.ShowBalloonTip(5000,"Spin","Windows could not attach the scene behind the icons. Try desktop mode again after Explorer starts.",ToolTipIcon.Warning);
                Save();
                return;
            }
            views.Add(v);
            v.Show();
            Load(v);
        }
    }
    async void Load(View v) {
        try {
            var environment=await env;
            if (v.IsDisposed) return;
            await v.web.EnsureCoreWebView2Async(environment);
            if (v.IsDisposed) return;
            var core=v.web.CoreWebView2;
            core.Settings.AreDefaultContextMenusEnabled=false;
            core.Settings.IsZoomControlEnabled=false;
            core.Settings.AreDevToolsEnabled=false;
            core.Settings.AreBrowserAcceleratorKeysEnabled=false;
            core.SetVirtualHostNameToFolderMapping("spin.local",Path.Combine(root,"room"),CoreWebView2HostResourceAccessKind.Deny);
            const string address="https://spin.local/index.html";
            core.NavigationStarting+=(s,e)=>{e.Cancel=e.Uri!=address;};
            core.NewWindowRequested+=(s,e)=>{e.Handled=true;};
            core.WebMessageReceived+=(s,e)=>{
                if (e.Source!=address || v.IsDisposed) return;
                var cmd=e.TryGetWebMessageAsString();
                if (cmd=="ready") {
                    v.ready=true;
                    Settings(v);
                    v.Send(media.Track); v.Send(media.Clock);
                    if(test) Smoke.Run(v,media,Quit);
                    else if(Environment.GetCommandLineArgs().Contains("--verify")) VerifyView(v);
                    return;
                }
                if (test) return;
                if (cmd.StartsWith("lookup:") && config.automatic && config.lyrics!="off") {
                    lyrics.Request(media,cmd.Substring(7),v);
                    return;
                }
                if (v.screen!=null) return;
                if (cmd=="toggle" || cmd=="prev" || cmd=="next" || cmd.StartsWith("seek:")) media.Command(cmd);
                else if (cmd=="fullscreen") v.Fullscreen();
                else if (cmd=="hide") v.Close();
                else if (cmd=="openSpotify") {
                    try { System.Diagnostics.Process.Start("spotify:"); }
                    catch(Exception) {v.Send(new { type="notice",text="Open Spotify or Apple Music and start a song."});}
                } else Change(cmd);
            };
            core.Navigate(address);
        } catch (Exception ex) {
            if(v.IsDisposed) return;
            if (test) File.WriteAllText(Path.Combine(root,"..","build","report.txt"),ex.ToString());
            else MessageBox.Show("Spin needs Microsoft Edge WebView2 Runtime and its room folder.\n\n"+ex.Message,"Spin");
            Quit();
        }
    }
    // Optional local installation check. Never write titles, artwork or lyric text.
    async void VerifyView(View v) {
        try {
            for(int i=0;i<24;i++) {
                await Task.Delay(2500);
                if(v.IsDisposed) return;
                string state=await v.web.CoreWebView2.ExecuteScriptAsync(
                    "({wall,resting,hidden:document.hidden,playing:clock.playing,position:Math.round(position()),"+
                    "rotation:Math.round($('.label img').getAnimations()[0]?.currentTime),"+
                    "automatic:config.automatic,lines:lines.length,hasText:$('#line').textContent.length>1,visible:!!($('#line').offsetWidth||$('#vellum').offsetWidth),status:lyricStatus})");
                File.AppendAllText(Path.Combine(folder,"verify.log"),state+Environment.NewLine);
            }
        } catch(Exception) {}
    }
    async void Tick(object sender,EventArgs args) {
        if (++ticks%3==1) {
            if(config.desktop && (displays!=DisplayKey() || views.Any(v=>v.IsDisposed))) { Rebuild();Save(); }
            foreach(var v in views.ToArray()) {
                if (!v.ready || v.IsDisposed) continue;
                bool rest=v.screen!=null ? config.restCovered && Desktop.Covered(v.screen) : !v.Visible || v.WindowState==FormWindowState.Minimized;
                if (rest!=v.rest) {
                    v.rest=rest;
                    v.Send(new {type="rest",value=rest});
                    if (!rest) { v.Send(media.Track); v.Send(media.Clock); }
                }
            }
        }
        await media.Refresh(config.any);
    }
    void Broadcast(object msg) {
        if (views.Count==0) return;
        string data=json.Serialize(msg);
        foreach(var v in views.ToArray()) {
            // Even a hidden view must log the first playing sample for each track.
            if (!v.rest || msg!=media.Clock || v.needSample || v.playing!=media.IsPlaying) v.Post(data);
            if (msg==media.Track) v.needSample=true;
            if (msg==media.Clock) { v.needSample=false; v.playing=media.IsPlaying; }
        }
    }
    void Quit() {
        quitting=true;
        timer.Stop();
        if (tray!=null) { tray.Visible=false;tray.Dispose(); }
        foreach(var v in views.ToArray()) v.Dispose();
        ExitThread();
    }
    public class View:Form {
        public readonly Screen screen;
        public readonly WebView2 web=new WebView2();
        public bool ready,rest,needSample,playing;
        string paperFor;
        Rectangle original;
        FormWindowState prior;
        public View(Screen target) {
            screen=target;
            Text="Spin";
            Icon=Logo;
            BackColor=Color.FromArgb(29,17,11);
            AutoScaleMode=AutoScaleMode.None;
            StartPosition=FormStartPosition.Manual;
            if (target!=null) {
                ShowInTaskbar=false;
                FormBorderStyle=FormBorderStyle.None;
                Bounds=target.Bounds;
            } else {
                var r=Screen.PrimaryScreen.WorkingArea;
                int w=Math.Min(1600,Math.Min((int)(r.Width*.88),(int)(r.Height*1.48)));
                MinimumSize=new Size(680,440);
                ClientSize=new Size(w,w*9/16);
                Location=new Point(r.Left+(r.Width-Width)/2,r.Top+(r.Height-Height)/2);
            }
            web.DefaultBackgroundColor=BackColor;
            web.Dock=DockStyle.Fill;
            Controls.Add(web);
            ResizeEnd+=(s,e)=>{if(paperFor!=null && screen==null) LoadPaper();};
        }
        protected override bool ShowWithoutActivation {get{return screen!=null;}}
        public void Fullscreen() {
            if (FormBorderStyle==FormBorderStyle.None) {
                FormBorderStyle=FormBorderStyle.Sizable;
                Bounds=original; WindowState=prior;
            } else {
                prior=WindowState;
                var r=Screen.FromControl(this).Bounds;
                WindowState=FormWindowState.Normal;
                original=Bounds;
                FormBorderStyle=FormBorderStyle.None;
                Bounds=r;
            }
        }
        public void ResetPaper() { paperFor=null; }
        public void LoadPaper() {
            var target=screen ?? Screen.FromControl(this);
            if (paperFor==target.DeviceName) return;
            paperFor=target.DeviceName;
            Send(new {type="paper",art=Desktop.Wallpaper(target)});
        }
        public void Send(object data) { if(data!=null) Post(json.Serialize(data)); }
        public void Post(string data) {
            if(ready && !IsDisposed && web.CoreWebView2!=null)
                web.CoreWebView2.PostWebMessageAsJson(data);
        }
    }
}
