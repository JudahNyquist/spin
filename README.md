# Spin for Windows

A desktop record player built for fun. Spin follows Spotify and Apple Music, with live album covers, timed lyrics and three animated scenes.

Extract the ZIP and run **Spin.exe**. Keep WebView2Loader.dll, spin.ico and the room folder beside it. The unsigned Rust x64 build uses the Microsoft Edge WebView2 Runtime on Windows 10 (1809 or newer) or Windows 11. The native Windows app runs without .NET. The shared scene still uses HTML, CSS and JavaScript for Wallpaper Engine compatibility.

## Listen

Play music in the Spotify or Apple Music desktop app. Spin reads the local Windows media session without a separate sign-in. The sleeve and the center label use the cover reported by the player. Spin's own artwork stands in when a player has no cover. If you use a web player, turn on **Settings → Include other media apps**. This also lets videos and other sessions appear in history.

- Click the record or press Space to toggle playback. Previous, next and seeking depend on what the player supports. The idle play button opens Spotify.
- Choose Listening Room, After Hours or Turntable at the top. Press F for full screen, H to hide controls, and Escape to back out.
- Click the stack on the right to browse songs or albums. Spin records track changes it sees while running, including while hidden in the tray. It cannot import earlier plays or reliably distinguish consecutive repeats of the same track.
- Open Lyrics and select **Automatic lyrics · LRCLIB** to look up timed text. This sends track name, artist, album and duration to [LRCLIB](https://lrclib.net/docs). A note symbol appears during timed gaps. Some recordings have no synced version. A UTF-8 .lrc file with lines like `[00:12.50]Example line` takes priority over online lookup. Choose wall, vellum sleeve, subtitles or off. Timing depends on Windows receiving accurate position updates from the player. Without a reported timeline, Spin can only estimate from first detection.

## Desktop and startup

In Settings, choose your displays and enable **Show on desktop**. The desktop view sits behind the icons. Use the player window for controls. **Use Windows wallpaper** reads a still copy of the selected monitor's wallpaper and scales it to fill. Toggle it off and on to refresh after a wallpaper change. Live wallpaper applications cannot be composited this way.

Closing the window leaves Spin in the notification area. Double-click the record there to reopen, or right-click for scenes, lyrics, displays, startup and **Quit Spin**. **Pause when covered** rests animation when a foreground app covers the display. Turn it off if Windows wrongly marks the wallpaper as covered. Media detection continues. Desktop attachment uses Windows Explorer's undocumented desktop layer and can vary between Windows versions. Disable desktop mode before using a separate wallpaper manager.

**Launch at login** is optional. Turn it off before moving or removing the app. Settings and WebView2 data including history, thumbnails and lyrics live under `%LOCALAPPDATA%\Spin`. Clear plays in History or remove an individual track's lyrics from Lyrics. Spin does not upload your history or fetch music.

## Optional Wallpaper Engine project

Keep Spin desktop mode off. The **room** folder is also a web wallpaper. Open its project.json in the Wallpaper Engine editor or drag room/index.html into the editor to create a web wallpaper. Keep all adjacent files together. Enable Media integration in Wallpaper Engine's General settings. If importing HTML creates fresh project settings, use the supplied project.json for the three-scene selector.

This version uses Wallpaper Engine's own media callbacks for art, metadata, playback and a separate stack. The Windows app's controls, history browser and imported lyric library are available only in Spin.exe. See [web projects](https://docs.wallpaperengine.io/en/web/first/gettingstarted.html) and [media integration](https://docs.wallpaperengine.io/en/web/audio/media.html).

## Build the Rust app

Run `powershell -File .\build.ps1 -Test -Zip` in the project root. This uses Cargo.lock, runs the Rust unit tests and opens the WebView offscreen with a separate profile. It writes dist and Spin-Windows-x64.zip. The test reads the active music session without sending playback commands. For a live check, start Spin.exe with `--verify` after quitting the app. It logs animation and media status for 45 seconds to %LOCALAPPDATA%\Spin\rust-verify.log without recording the song or lyric text.

On a fresh Windows x64 PC, use Rust 1.88+ with the MSVC toolchain and Visual Studio C++ Build Tools with Windows SDK, or use stable Windows GNU Rust plus LLVM-MinGW DLLTool on PATH. The build script detects the private toolchain in %LOCALAPPDATA%\Spin\RustBuild if present. LLVM resource tools are optional for the EXE icon. The first build downloads Cargo dependencies and a pinned Microsoft WebView2 SDK. The app uses the same user profile and settings as the previous C# version in legacy.

Microsoft WebView2 SDK notices are in LICENSE.txt and NOTICE.txt.
