param([switch]$Zip,[switch]$Test)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$base = Join-Path $env:LOCALAPPDATA 'Spin\RustBuild'
if (Test-Path "$base\cargo\bin\rustc.exe") {
    $env:RUSTUP_HOME = "$base\rustup"
    $env:CARGO_HOME = "$base\cargo"
    $env:CARGO_TARGET_DIR = "$base\target"
    $env:Path = "$base\cargo\bin;$base\mingw\bin;$env:Path"
}
if (!(Get-Command rustc -ErrorAction SilentlyContinue)) {throw 'Install Rust for Windows x64 first.'}
if (!$env:CARGO_TARGET_DIR) {$env:CARGO_TARGET_DIR = "$pwd\target"}
$sysroot = rustc --print sysroot
$gnu = (rustc -Vv) -match 'host: x86_64-pc-windows-gnu'
$flags = @()
if ($gnu) {
    $bin = "$sysroot\lib\rustlib\x86_64-pc-windows-gnu\bin"
    if (Test-Path "$bin\self-contained\x86_64-w64-mingw32-gcc.exe") {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$bin\self-contained\x86_64-w64-mingw32-gcc.exe"
    }
    # LLD resolves Windows raw-dylib imports correctly with LLVM's dlltool.
    $flags += @('-C',"linker=$bin\rust-lld.exe",'-C','linker-flavor=ld.lld')
}
New-Item -ItemType Directory -Path build,dist -Force | Out-Null
if ((Get-Command llvm-rc.exe -ErrorAction SilentlyContinue) -and (Get-Command llvm-cvtres.exe -ErrorAction SilentlyContinue)) {
    '1 ICON "spin.ico"' | Set-Content -Encoding ASCII build\spin.rc
    llvm-rc.exe /no-preprocess /FO build\spin.res build\spin.rc
    if ($LASTEXITCODE) {throw 'Icon compilation failed'}
    llvm-cvtres.exe /machine:x64 /out:build\spin.obj build\spin.res
    if ($LASTEXITCODE) {throw 'Resource conversion failed'}
    $flags += @('-C',"link-arg=$pwd\build\spin.obj")
}
if ($Test) {
    cargo test --release --locked
    if ($LASTEXITCODE) {throw 'Unit tests failed'}
}
cargo rustc --release --locked --bin Spin -- @flags
if ($LASTEXITCODE) {throw 'Rust compile failed'}
$sdk = 'build\sdk'
if (!(Test-Path "$sdk\runtimes\win-x64\native\WebView2Loader.dll")) {
    if (!(Test-Path 'build\wv.zip')) {
        Invoke-WebRequest -UseBasicParsing 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg' -OutFile build\wv.zip
    }
    if ((Get-FileHash build\wv.zip).Hash -ne 'EF128016DD1E51C59178C827ED5B8AA3322C57AFA8675D930F8109505542AD74') { throw 'Unexpected SDK checksum' }
    Expand-Archive build\wv.zip -DestinationPath $sdk -Force
}
Copy-Item "$env:CARGO_TARGET_DIR\release\Spin.exe",spin.ico,README.md,"$sdk\runtimes\win-x64\native\WebView2Loader.dll","$sdk\LICENSE.txt","$sdk\NOTICE.txt" dist -Force
Copy-Item room dist -Recurse -Force
if ($Test) {
    $process=Start-Process -FilePath "$pwd\dist\Spin.exe" -ArgumentList '--test' -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(30000) -or $process.ExitCode -ne 0) {throw 'WebView test failed'}
    $log = Get-Content "$env:LOCALAPPDATA\Spin\RustTest\rust-verify.log" | ForEach-Object {$_ | ConvertFrom-Json}
    if (!($log | Where-Object {$_.ready -and $_.controls -and $_.lrc})) {throw 'Scene failed to load'}
    $log | Select-Object -Last 1 | Format-List
}
if ($Zip) {Compress-Archive -Path dist\* -DestinationPath Spin-Windows-x64.zip -Force}
