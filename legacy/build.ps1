$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
New-Item -ItemType Directory -Path build,legacy\dist -Force | Out-Null
$sdk = 'build\sdk'
if (!(Test-Path "$sdk\lib\net462\Microsoft.Web.WebView2.Core.dll")) {
    if (!(Test-Path 'build\wv.zip')) {
        Invoke-WebRequest -UseBasicParsing 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg' -OutFile build\wv.zip
    }
    if ((Get-FileHash build\wv.zip).Hash -ne 'EF128016DD1E51C59178C827ED5B8AA3322C57AFA8675D930F8109505542AD74') { throw 'Unexpected SDK checksum' }
    Expand-Archive build\wv.zip -DestinationPath $sdk -Force
}
Copy-Item "$sdk\lib\net462\Microsoft.Web.WebView2.Core.dll","$sdk\lib\net462\Microsoft.Web.WebView2.WinForms.dll","$sdk\runtimes\win-x64\native\WebView2Loader.dll","$sdk\LICENSE.txt","$sdk\NOTICE.txt" legacy\dist
Copy-Item room legacy\dist -Recurse -Force
if (Test-Path README.md) { Copy-Item README.md legacy\dist }
$framework = "$env:windir\Microsoft.NET\Framework64\v4.0.30319"
$meta = "$env:windir\System32\WinMetadata"
$refs = @('System.Web.Extensions.dll','System.Net.Http.dll',"$framework\System.Runtime.dll","$meta\Windows.Foundation.winmd","$meta\Windows.Media.winmd","$meta\Windows.Storage.winmd","legacy\dist\Microsoft.Web.WebView2.Core.dll","legacy\dist\Microsoft.Web.WebView2.WinForms.dll")
$argsRef = $refs | ForEach-Object { "/reference:$_" }
& "$framework\csc.exe" /nologo /target:winexe /platform:x64 /optimize+ /win32icon:spin.ico /out:legacy\dist\Spin.exe @argsRef legacy\*.cs
if ($LASTEXITCODE) {throw 'Compile failed'}
if ($args -contains '-zip') {Compress-Archive -Path legacy\dist\* -DestinationPath Spin-Legacy-x64.zip -Force}
