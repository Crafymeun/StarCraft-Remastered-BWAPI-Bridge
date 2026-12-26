[CmdletBinding()]
param([string]$OutputPath = '')

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$runtimeCandidates = @(
    (Join-Path $projectRoot 'dist\SCR_AI_BATTLE_Package\runtime'),
    (Join-Path $projectRoot 'runtime'),
    (Join-Path (Split-Path -Parent $projectRoot) 'runtime')
)
$runtimeSource = $runtimeCandidates | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'python\python.exe') } | Select-Object -First 1
$runtimeZip = Join-Path $PSScriptRoot 'runtime.zip'
$output = if ($OutputPath) { [IO.Path]::GetFullPath($OutputPath) } else { Join-Path $projectRoot 'dist\SCR_AI_BATTLE.exe' }
$csc = 'C:\Windows\Microsoft.NET\Framework\v4.0.30319\csc.exe'

if (-not $runtimeSource) {
    throw "Packaged BWRAPI runtime was not found in: $($runtimeCandidates -join ', ')"
}
if (-not (Test-Path -LiteralPath (Join-Path $runtimeSource 'jre\bin\java.exe'))) {
    throw "Bundled Java runtime was not found: $runtimeSource\jre"
}
if (-not (Test-Path -LiteralPath $csc)) {
    throw "C# compiler was not found: $csc"
}

Remove-Item -LiteralPath $runtimeZip -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $runtimeSource '*') -DestinationPath $runtimeZip -CompressionLevel Optimal

& $csc /nologo /target:winexe /platform:anycpu /optimize+ /debug- `
    "/win32manifest:$PSScriptRoot\app.manifest" `
    "/resource:$runtimeZip,SCR_AI_BATTLE.runtime.zip" `
    /r:System.Windows.Forms.dll `
    /r:System.Drawing.dll `
    /r:System.Core.dll `
    /r:System.Management.dll `
    /r:System.IO.Compression.dll `
    /r:System.IO.Compression.FileSystem.dll `
    "/out:$output" `
    (Join-Path $PSScriptRoot 'Launcher.cs')
if ($LASTEXITCODE -ne 0) { throw "C# compilation failed with exit code $LASTEXITCODE" }

Write-Host "Built: $output"
Get-Item -LiteralPath $output | Select-Object FullName, Length, LastWriteTime
