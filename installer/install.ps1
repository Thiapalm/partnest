param(
    [string]$Prefix = "$env:LOCALAPPDATA\PartNest",
    [string]$DataDir = "$env:LOCALAPPDATA\PartNest\data"
)

$ErrorActionPreference = "Stop"

$sourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$binarySource = Join-Path $sourceDir "partnest.exe"
$binaryDir = Join-Path $Prefix "bin"
$binaryPath = Join-Path $binaryDir "partnest.exe"

if (-not (Test-Path -LiteralPath $binarySource)) {
    throw "PartNest binary not found at $binarySource"
}

New-Item -ItemType Directory -Force -Path $binaryDir, $DataDir | Out-Null
Copy-Item -Force -LiteralPath $binarySource -Destination $binaryPath
& $binaryPath --data-dir $DataDir init | Out-Null

Write-Output "PartNest installed at $binaryPath"
Write-Output "Data directory: $DataDir"
Write-Output "Start with: $binaryPath --data-dir `"$DataDir`" tui"
