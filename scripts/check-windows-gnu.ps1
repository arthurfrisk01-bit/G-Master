# Run with PowerShell on Windows after installing the GNU Rust host, Clippy,
# desktop pnpm dependencies and w64devkit. This does not create an installer.
param(
    [Parameter(Mandatory)][string]$ToolBin,
    [string]$TargetDir = "$PSScriptRoot/../target/windows-gnu-check"
)

$ErrorActionPreference = 'Stop'
$saved = @{}
foreach ($name in 'Path','LIBRARY_PATH','CARGO_TARGET_DIR','CARGO_PROFILE_DEV_DEBUG','CARGO_INCREMENTAL') {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
}
function Invoke-CheckedBuildStep {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program $Arguments failed ($LASTEXITCODE)" }
}

Push-Location "$PSScriptRoot/.."
try {
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-gnu') {
        throw 'Select a native x86_64-pc-windows-gnu Rust toolchain first.'
    }
    $tools = (Resolve-Path -LiteralPath $ToolBin).Path
    foreach ($tool in 'gcc','as','ar','dlltool','windres') {
        if (!(Test-Path -LiteralPath "$tools/$tool.exe")) { throw "Missing $tool.exe in $tools" }
    }
    # Use one binutils distribution for import libraries and resource compilation.
    $env:Path = "$tools;$env:Path"
    $env:LIBRARY_PATH = (Resolve-Path "$(rustc --print target-libdir)/self-contained").Path
    $env:CARGO_TARGET_DIR = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
    $env:CARGO_PROFILE_DEV_DEBUG = '0'
    $env:CARGO_INCREMENTAL = '0'

    Invoke-CheckedBuildStep pnpm @('--dir','apps/desktop','build')
    foreach ($manifest in 'services/market/Cargo.toml','apps/desktop/src-tauri/Cargo.toml') {
        Invoke-CheckedBuildStep cargo @('test','--locked','--manifest-path',$manifest)
        Invoke-CheckedBuildStep cargo @('clippy','--locked','--manifest-path',$manifest,'--all-targets','--','-D','warnings')
    }
    Invoke-CheckedBuildStep cargo @('build','--locked','--manifest-path','apps/desktop/src-tauri/Cargo.toml','--features','custom-protocol')
    # Match the release packaging check. A dev shell needs a running Vite server.
    $exe = Join-Path $env:CARGO_TARGET_DIR 'debug/g-master.exe'
    $entry = Get-ChildItem 'apps/desktop/dist/assets/index-*.js' | Select-Object -First 1
    if (!$entry -or ![Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe)).Contains($entry.Name)) {
        throw "No matching frontend entry in $exe"
    }
    Write-Host "Verified $exe with $($entry.Name)"
} finally {
    foreach ($name in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($name, $saved[$name])
    }
    Pop-Location
}
