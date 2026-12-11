# install.ps1: install nowplay for the current user.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -FromSource
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -Repo someone/nowplay
#   irm https://raw.githubusercontent.com/gulis-dev/nowplay/main/install.ps1 | iex
#
# With -FromSource, or when this script sits next to nowplay's Cargo.toml and
# cargo is on PATH: cargo install from that folder (from the GitHub repo when
# there is no local checkout). Otherwise: download nowplay.exe from the latest
# GitHub release into %LOCALAPPDATA%\Programs\nowplay and add that folder to
# the user PATH. Ends with `nowplay check`. Exit code 1 on failure.
#
# Runs on Windows PowerShell 5.1 and PowerShell 7. Asks nothing.

param(
    [string]$Repo = 'gulis-dev/nowplay',
    [switch]$FromSource
)

# Run as a file: exit with a code. Run through `irm | iex`: return, so the
# user's shell stays open.
$AsFile = [bool]$PSCommandPath

function Write-Step {
    param([string]$Message)
    Write-Host "nowplay: $Message"
}

function Write-Warn {
    param([string]$Message)
    Write-Host "nowplay: $Message" -ForegroundColor Yellow
}

function Assert-Repo {
    if ($Repo -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$') {
        throw "-Repo must look like owner/name, got '$Repo'."
    }
    if ($Repo -like 'OWNER/*') {
        throw "-Repo is still the placeholder '$Repo'. Run again with -Repo <owner>/nowplay."
    }
}

# True when $Dir is one of the entries of a PATH string.
function Test-PathEntry {
    param([string]$PathList, [string]$Dir)
    $want = $Dir.TrimEnd('\')
    foreach ($entry in ($PathList -split ';')) {
        if (-not $entry.Trim()) { continue }
        $expanded = [Environment]::ExpandEnvironmentVariables($entry.Trim()).TrimEnd('\')
        if ($expanded -ieq $want) { return $true }
    }
    return $false
}

# Tells Explorer and other running programs that the environment changed,
# so terminals started from the Start menu see the new PATH.
function Send-EnvironmentChange {
    try {
        $type = 'NowplayInstall.NativeMethods' -as [type]
        if (-not $type) {
            $type = Add-Type -Namespace 'NowplayInstall' -Name 'NativeMethods' -PassThru -ErrorAction Stop -MemberDefinition @'
[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
'@
            $type = $type | Select-Object -First 1
        }
        $result = [UIntPtr]::Zero
        # HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG, 5 s
        [void]$type::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$result)
    } catch {
        Write-Warn 'could not notify Windows about the PATH change. If new terminals do not find nowplay, sign out and back in.'
    }
}

# Adds $Dir to the user PATH (registry, keeps %VARS% unexpanded) and to this session.
function Add-UserPath {
    param([string]$Dir)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    if ($null -eq $key) { throw 'cannot open HKCU\Environment to update the user PATH.' }
    try {
        $current = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if (Test-PathEntry -PathList $current -Dir $Dir) {
            Write-Step "$Dir is already on the user PATH."
        } else {
            $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
            if ($current) { $kind = $key.GetValueKind('Path') }
            $new = $current.TrimEnd(';')
            if ($new) { $new = "$new;$Dir" } else { $new = $Dir }
            $key.SetValue('Path', $new, $kind)
            Write-Step "added $Dir to the user PATH. Terminals opened from now on will find nowplay."
            Send-EnvironmentChange
        }
    } finally {
        $key.Close()
    }
    if (-not (Test-PathEntry -PathList $env:Path -Dir $Dir)) {
        $env:Path = $env:Path.TrimEnd(';') + ";$Dir"
    }
}

function Install-FromSource {
    param([string]$LocalDir)
    $cargo = Get-Command cargo -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $cargo) {
        throw 'cargo is not on PATH. Install Rust from https://rustup.rs, or run without -FromSource to download the release exe.'
    }
    if ($LocalDir) {
        Write-Step "building from $LocalDir with cargo, this takes a minute or two"
        $cargoArgs = @('install', '--path', $LocalDir, '--locked', '--force')
    } else {
        Assert-Repo
        Write-Step "building https://github.com/$Repo with cargo, this takes a minute or two"
        $cargoArgs = @('install', '--git', "https://github.com/$Repo", '--locked', '--force')
    }
    & $cargo.Source @cargoArgs | Out-Host
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        throw "cargo install failed with exit code $code. If nowplay is running, close it and run this again."
    }
    $cargoHome = $env:CARGO_HOME
    if (-not $cargoHome) { $cargoHome = Join-Path $HOME '.cargo' }
    $bin = Join-Path $cargoHome 'bin'
    $exe = Join-Path $bin 'nowplay.exe'
    if (-not (Test-Path -LiteralPath $exe)) {
        throw "cargo finished, but $exe does not exist."
    }
    Add-UserPath -Dir $bin
    return $exe
}

function Install-FromRelease {
    Assert-Repo
    if (-not [Environment]::Is64BitOperatingSystem) {
        throw 'the release exe is 64-bit. On 32-bit Windows, install Rust and run this with -FromSource.'
    }
    $ProgressPreference = 'SilentlyContinue'
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    } catch {
        # PowerShell 7 does not need this
    }
    $headers = @{ 'User-Agent' = 'nowplay-install'; 'Accept' = 'application/vnd.github+json' }
    $api = "https://api.github.com/repos/$Repo/releases/latest"
    Write-Step "looking up the latest release of $Repo"
    try {
        $release = Invoke-RestMethod -Uri $api -Headers $headers -UseBasicParsing -ErrorAction Stop
    } catch {
        throw "cannot read $api ($($_.Exception.Message)). Check -Repo and the network, or use -FromSource."
    }
    $asset = $release.assets | Where-Object { $_.name -eq 'nowplay.exe' } | Select-Object -First 1
    if (-not $asset) {
        $names = ($release.assets | ForEach-Object { $_.name }) -join ', '
        if (-not $names) { $names = 'none' }
        throw "release $($release.tag_name) has no nowplay.exe asset (assets: $names)."
    }

    $dir = Join-Path $env:LOCALAPPDATA 'Programs\nowplay'
    New-Item -ItemType Directory -Force -Path $dir -ErrorAction Stop | Out-Null
    # old copies left by earlier updates; skipped while a running nowplay still uses one
    Get-ChildItem -LiteralPath $dir -Filter 'nowplay.exe.old-*' -ErrorAction SilentlyContinue |
        Remove-Item -Force -ErrorAction SilentlyContinue
    $exe = Join-Path $dir 'nowplay.exe'
    $tmp = Join-Path $dir 'nowplay.exe.download'

    Write-Step "downloading $($release.tag_name) to $dir"
    try {
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $tmp -Headers @{ 'User-Agent' = 'nowplay-install' } -UseBasicParsing -ErrorAction Stop
    } catch {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        throw "download of $($asset.browser_download_url) failed: $($_.Exception.Message)"
    }

    $head = New-Object byte[] 2
    $stream = [IO.File]::OpenRead($tmp)
    try { [void]$stream.Read($head, 0, 2) } finally { $stream.Close() }
    if ($head[0] -ne 0x4D -or $head[1] -ne 0x5A) {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        throw 'the downloaded file is not a Windows executable.'
    }
    $digest = [string]$asset.digest
    if ($digest -like 'sha256:*') {
        $hash = (Get-FileHash -LiteralPath $tmp -Algorithm SHA256 -ErrorAction Stop).Hash
        if ($hash -ne $digest.Substring(7)) {
            Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
            throw "SHA-256 of the download does not match the release ($digest)."
        }
    }

    if (Test-Path -LiteralPath $exe) {
        # a running nowplay locks its exe, but the file can still be renamed
        $old = Join-Path $dir ('nowplay.exe.old-' + [DateTime]::Now.Ticks)
        Move-Item -LiteralPath $exe -Destination $old -Force -ErrorAction Stop
    }
    Move-Item -LiteralPath $tmp -Destination $exe -Force -ErrorAction Stop
    Add-UserPath -Dir $dir
    return $exe
}

try {
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        throw 'nowplay runs on Windows only.'
    }
    $build = [Environment]::OSVersion.Version.Build
    if ($build -lt 17763) {
        throw "nowplay needs Windows 10 1809 (build 17763) or newer. This is build $build."
    }

    $localDir = $null
    if ($PSScriptRoot) {
        $toml = Join-Path $PSScriptRoot 'Cargo.toml'
        if ((Test-Path -LiteralPath $toml) -and ((Get-Content -LiteralPath $toml -Raw -ErrorAction Stop) -match 'name\s*=\s*"nowplay"')) {
            $localDir = $PSScriptRoot
        }
    }
    $hasCargo = [bool](Get-Command cargo -CommandType Application -ErrorAction SilentlyContinue)

    if ($FromSource -or ($localDir -and $hasCargo)) {
        $exe = Install-FromSource -LocalDir $localDir
    } else {
        $exe = Install-FromRelease
    }
} catch {
    Write-Host "nowplay: $($_.Exception.Message)" -ForegroundColor Red
    $global:LASTEXITCODE = 1
    if ($AsFile) { exit 1 }
    return
}

Write-Step "installed $exe"
$onPath = Get-Command nowplay -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if ($onPath -and ($onPath.Source -ne $exe)) {
    Write-Warn "'nowplay' on PATH is $($onPath.Source), not $exe. Remove the other copy or move its folder after $(Split-Path -Parent $exe) in PATH."
}

Write-Step 'running nowplay check'
# nowplay prints UTF-8; make sure track titles survive when output is captured
$prevEncoding = $null
try {
    $prevEncoding = [Console]::OutputEncoding
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
} catch {
    $prevEncoding = $null
}
& $exe check
$code = $LASTEXITCODE
if ($prevEncoding) {
    try { [Console]::OutputEncoding = $prevEncoding } catch { }
}

if ($code -ne 0) {
    Write-Warn 'nowplay is installed, but `nowplay check` reported a problem. See the JSON above and the "Verify" section of AGENTS.md.'
    $global:LASTEXITCODE = 1
    if ($AsFile) { exit 1 }
    return
}
Write-Step 'done. Run `nowplay` in a terminal. Terminals opened before this install need a restart to find it.'
if ($AsFile) { exit 0 }
