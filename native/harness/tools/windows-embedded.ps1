# GNU WebView2 SDK has a dynamic loader. The MSVC SDK links its loader statically.
param(
    [ValidateSet("debug","release")][string]$Profile="release",
    [ValidateSet("x64","x86","arm64")][string]$Arch="x64",
    [string]$Destination
)
$ErrorActionPreference="Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
    $metadata = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-gnullvm | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
    $package = $metadata.packages | Where-Object { $_.name -eq 'webview2-com-sys' }
    if (!$package) { throw "WebView2 SDK missing" }
    $source = Join-Path (Split-Path $package.manifest_path) "$Arch/WebView2Loader.dll"
    if (!$Destination) { $Destination = Join-Path $metadata.target_directory $Profile }
    if (!(Test-Path -LiteralPath $Destination -PathType Container)) { throw "Missing application directory $Destination" }
    $output = Join-Path $Destination "WebView2Loader.dll"
    Copy-Item -LiteralPath $source -Destination $output
    if ((Get-FileHash -LiteralPath $output).Hash -ne (Get-FileHash -LiteralPath $source).Hash) { throw "Loader copy failed" }
    Write-Output $output
} finally { Pop-Location }
