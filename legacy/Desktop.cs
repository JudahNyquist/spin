using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

static class Desktop
{
    const string U="user32.dll";
    delegate bool EnumProc(IntPtr hwnd,IntPtr p);
    [DllImport(U)] static extern bool EnumWindows(EnumProc fn,IntPtr p);
    [DllImport(U)] static extern IntPtr FindWindow(string cls,string title);
    [DllImport(U)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
    [DllImport(U)] static extern IntPtr SetParent(IntPtr child,IntPtr parent);
    [DllImport(U)] static extern IntPtr GetParent(IntPtr child);
    [DllImport(U)] static extern int GetWindowLong(IntPtr h,int index);
    [DllImport(U)] static extern int SetWindowLong(IntPtr h,int index,int value);
    [DllImport(U)] static extern bool SetLayeredWindowAttributes(IntPtr h,int key,byte alpha,int flags);
    [DllImport(U)] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,uint flags);
    [DllImport(U)] static extern bool ScreenToClient(IntPtr h,ref Point p);
    [DllImport(U)] static extern IntPtr SendMessageTimeout(IntPtr hwnd,int msg,IntPtr w,IntPtr l,int flags,int timeout,out IntPtr result);
    [DllImport(U)] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport(U)] static extern bool IsIconic(IntPtr hwnd);
    [DllImport(U)] static extern IntPtr GetForegroundWindow();
    [DllImport(U)] static extern bool GetWindowRect(IntPtr h,out RECT rect);
    [DllImport(U)] static extern int GetClassName(IntPtr h,StringBuilder name,int max);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int attr,out int value,int size);
    [DllImport(U)] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [StructLayout(LayoutKind.Sequential)] struct RECT {public int left,top,right,bottom;}
    static readonly IntPtr Zero = IntPtr.Zero;

    // Explorer exposes two desktop layouts. Never hide or reparent Explorer's own windows.
    public static bool Attach(Form window,Screen screen)
    {
        IntPtr prog = FindWindow("Progman",null), unused;
        if (prog == Zero) return false;
        SendMessageTimeout(prog,0x052C,new IntPtr(13),new IntPtr(1),2,1000,out unused);
        IntPtr icons = FindWindowEx(prog,Zero,"SHELLDLL_DefView",null);
        bool raised = icons != Zero && (GetWindowLong(prog,-20) & 0x00200000) != 0;
        IntPtr parent = raised ? prog : Zero;
        if (!raised) EnumWindows((w,p) => {
            if (FindWindowEx(w,Zero,"SHELLDLL_DefView",null) != Zero)
                parent = FindWindowEx(Zero,w,"WorkerW",null);
            return parent == Zero;
        },Zero);
        if (parent == Zero) return false;
        var h=window.Handle;
        int style=GetWindowLong(h,-16);
        SetWindowLong(h,-16,(style & 0x7fffffff) | 0x40000000);
        if (raised) {
            SetWindowLong(h,-20,GetWindowLong(h,-20) | 0x80000);
            SetLayeredWindowAttributes(h,0,255,2);
        }
        SetParent(h,parent);
        if (GetParent(h) != parent) return false;
        var bounds=screen.Bounds;
        var origin=bounds.Location;
        ScreenToClient(parent,ref origin);
        return SetWindowPos(h,raised ? icons : Zero,origin.X,origin.Y,bounds.Width,bounds.Height,0x0030);
    }

    // Only trust a foreground application that fills this display. Behind Explorer,
    // an invisible overlay or stale window rectangle can falsely cover the screen.
    public static bool Covered(Screen screen)
    {
        IntPtr h=GetForegroundWindow();
        RECT r; int cloaked;
        if (h==Zero || !IsWindowVisible(h) || IsIconic(h) || !GetWindowRect(h,out r)
            || (GetWindowLong(h,-20) & 0x800a0) != 0) return false;
        var name=new StringBuilder(256);
        GetClassName(h,name,name.Capacity);
        if (name.ToString()=="Progman" || name.ToString()=="WorkerW"
            || name.ToString().StartsWith("Shell_")) return false;
        if (DwmGetWindowAttribute(h,14,out cloaked,4)==0 && cloaked!=0) return false;
        return Rectangle.FromLTRB(r.left,r.top,r.right,r.bottom).Contains(screen.WorkingArea);
    }

    [ComImport,Guid("B92B56A9-8B55-4E14-9A89-0199BBB6F93B"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDesktopWallpaper {
        void SetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string monitor,[MarshalAs(UnmanagedType.LPWStr)] string path);
        [return:MarshalAs(UnmanagedType.LPWStr)] string GetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string monitor);
        [return:MarshalAs(UnmanagedType.LPWStr)] string GetMonitorDevicePathAt(uint index);
        uint GetMonitorDevicePathCount();
        RECT GetMonitorRECT([MarshalAs(UnmanagedType.LPWStr)] string monitor);
    }
    public static string Wallpaper(Screen screen)
    {
        string path=null;
        try {
            var service=(IDesktopWallpaper)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("C2CF3110-460E-4FC1-B9D0-8A1C0C9CC4BD")));
            try {
                for(uint i=0;i<service.GetMonitorDevicePathCount();i++) {
                    string monitor=service.GetMonitorDevicePathAt(i);
                    var r=service.GetMonitorRECT(monitor);
                    if (r.left==screen.Bounds.Left && r.top==screen.Bounds.Top) {
                        path=service.GetWallpaper(monitor);
                        break;
                    }
                }
            } finally { Marshal.ReleaseComObject(service); }
        } catch (Exception) {}
        if (String.IsNullOrEmpty(path) || path.StartsWith(@"\\") || !File.Exists(path))
            path=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),@"Microsoft\Windows\Themes\TranscodedWallpaper");
        try {
            using (var img=Image.FromFile(path))
            using (var buf=new MemoryStream()) {
                img.Save(buf,System.Drawing.Imaging.ImageFormat.Jpeg);
                return "data:image/jpeg;base64,"+Convert.ToBase64String(buf.ToArray());
            }
        } catch (Exception) { return ""; }
    }
}
