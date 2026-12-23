# Installs mcview on Windows without building: downloads the latest
# published release for this system, verifies its sha256 and puts it in
# $Prefix\bin.
#
# Usage:
#   irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex
#   .\scripts\install.ps1 [-Version X.Y.Z] [-Prefix DIR] [-Target TRIPLE] [-Base URL] [-FromSource]
#
# Options:
#   -Version X.Y.Z   release to install (default: the latest published)
#   -Prefix DIR      prefix; the binary goes to DIR\bin (default %USERPROFILE%\.local)
#   -Target TRIPLE   target to download (default: x86_64-pc-windows-msvc)
#   -Base URL        download base (default: GitHub releases)
#   -FromSource      builds this checkout with cargo and installs it (as before)
#
# Equivalent variables: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
# MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1,
# MCVIEW_NO_PATH_UPDATE=1 (does not touch PATH).
#
# It asks for no administrator privileges, sends no data and does not
# touch any agent's configuration.
param(
  [string]$Version = $env:MCVIEW_VERSION,
  [string]$Prefix = $env:MCVIEW_INSTALL_PREFIX,
  [string]$Target = $env:MCVIEW_TARGET,
  [string]$Base = $env:MCVIEW_RELEASE_BASE,
  [switch]$FromSource
)

$ErrorActionPreference = 'Stop'
try {
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch { }
$Repo = 'mcalza96/mcview'
$ReleasesPage = "https://github.com/$Repo/releases"
if (-not $Base) { $Base = "https://github.com/$Repo/releases/download" }
if (-not $Prefix) { $Prefix = Join-Path $HOME '.local' }
$BinDir = Join-Path $Prefix 'bin'
$StateDir = Join-Path $Prefix 'share\mcview-rust'
$Supported = 'x86_64-pc-windows-msvc'

function Write-Log($msg) { Write-Host "mcview-install: $msg" }
function Die($msg) {
  # throw, not exit: with the one-liner (irm | iex) an exit would close
  # the user's PowerShell session.
  throw "mcview-install: $msg"
}

function Get-File($url, $dest) {
  if ($url -match '^https?://') {
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $dest
  } else {
    $path = $url -replace '^file://', ''
    Copy-Item -LiteralPath $path -Destination $dest -Force
  }
}

function Get-Target {
  if ($Target) { return $Target }
  if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -and $env:PROCESSOR_ARCHITEW6432 -ne 'AMD64') { return $null }
  return 'x86_64-pc-windows-msvc'
}

function Get-LatestVersion($tmpDir) {
  if ($Version) { return $Version.TrimStart('v') }
  # A mirror may publish LATEST; GitHub does not, and there the API is used.
  try {
    $latest = Join-Path $tmpDir 'latest'
    Get-File "$Base/LATEST" $latest
    $v = (Get-Content -LiteralPath $latest -TotalCount 1).Trim().TrimStart('v')
    if ($v) { return $v }
  } catch { }
  if ($Base -match '^https?://') {
    try {
      $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" `
        -Headers @{ 'User-Agent' = 'mcview-install' }
      $tag = "$($rel.tag_name)".TrimStart('v')
      if ($tag) { return $tag }
    } catch { }
  }
  return $null
}

# Installs an .exe atomically: copies it to a temporary file in the same
# directory, tries it, and only then renames it over the previous one.
function Install-Exe($src, $name, $checkArgs) {
  $dest = Join-Path $BinDir "${name}.exe"
  $tmp = Join-Path $BinDir ".${name}.tmp.$PID.exe"
  Copy-Item -LiteralPath $src -Destination $tmp -Force
  try {
    if ($checkArgs) {
      & $tmp @checkArgs | Out-Null
      if ($LASTEXITCODE -ne 0) { throw "exited $LASTEXITCODE" }
    }
  } catch {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Die "the downloaded binary ($name) does not run on this system: $_"
  }
  try {
    Move-Item -LiteralPath $tmp -Destination $dest -Force
  } catch {
    # Windows will not replace an .exe in use. No temporary file is left
    # and the previous binary is untouched: say what to do and stop.
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Die "could not replace $dest because it is in use (for example, an agent's MCP server or an open terminal has ${name}.exe open). Close those processes and try again: the previous mcview is untouched and no temporary file was left behind. Detail: $_"
  }
  Write-Log "installed $dest"
}

# mcview-extract was retired after 0.3.2: it is no longer installed. Is
# the one in $BinDir, byte for byte, the one this installer copied? There
# is a record of where it was downloaded from and its sha256: it is
# downloaded again and compared with the one it brought.
# (From source there was no trace left on Windows.)
function Test-OwnExtract($exe, $dir) {
  $originFile = Join-Path $StateDir 'installed-origin.txt'
  $shaFile = Join-Path $StateDir 'installed-sha.txt'
  if (-not (Test-Path -LiteralPath $originFile) -or -not (Test-Path -LiteralPath $shaFile)) { return $false }
  try {
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $zip = Join-Path $dir 'previo.zip'
    Get-File ((Get-Content -LiteralPath $originFile -TotalCount 1).Trim()) $zip
    $sha = (Get-Content -LiteralPath $shaFile -TotalCount 1).Trim()
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $sha) { return $false }
    $expand = Join-Path $dir 'x'
    Expand-Archive -LiteralPath $zip -DestinationPath $expand -Force
    $previo = Get-ChildItem -LiteralPath $expand -Recurse -Filter 'mcview-extract.exe' -File | Select-Object -First 1
    if (-not $previo) { return $false }
    return (Get-FileHash -LiteralPath $previo.FullName -Algorithm SHA256).Hash -eq (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
  } catch {
    return $false
  }
}

# Removes the mcview-extract of a previous version. If there is no record
# that the installer put it there, it is left and a warning is printed.
# Runs before $StateDir is rewritten.
function Remove-OldExtract($dir) {
  $exe = Join-Path $BinDir 'mcview-extract.exe'
  if (-not (Test-Path -LiteralPath $exe)) { return }
  if (Test-OwnExtract $exe $dir) {
    try {
      Remove-Item -LiteralPath $exe -Force
      Write-Log "removed ${exe}: mcview no longer ships it"
    } catch {
      Write-Log "warning: mcview no longer ships mcview-extract but $exe could not be deleted (in use?). Delete it by hand. Detail: $_"
    }
  } else {
    Write-Log "warning: mcview no longer ships mcview-extract and $exe is left as it is: there is no record that this installer put it there. Delete it by hand if it is mcview's."
  }
}

function Install-FromSource {
  if (-not $PSScriptRoot) {
    Die "-FromSource needs the repo: clone it and run scripts\install.ps1 -FromSource"
  }
  $root = Split-Path -Parent $PSScriptRoot
  if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Die "cargo is missing from PATH. Install the release binary instead: irm https://raw.githubusercontent.com/$Repo/main/scripts/install.ps1 | iex"
  }
  & cargo build --release --locked --manifest-path (Join-Path $root 'Cargo.toml') -p mcview-cli
  if ($LASTEXITCODE -ne 0) { Die "cargo build failed" }
  New-Item -ItemType Directory -Force -Path $BinDir, $StateDir | Out-Null
  Install-Exe (Join-Path $root 'target\release\mcview.exe') 'mcview' @('--version')
  $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("mcview-install-" + [guid]::NewGuid().ToString('N'))
  try {
    Remove-OldExtract $tmp
  } finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
}

function Install-FromRelease {
  $target = Get-Target
  if (-not $target) {
    Die "no published binary for this system ($env:PROCESSOR_ARCHITECTURE). Published target: ${Supported}. See $ReleasesPage"
  }
  $Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("mcview-install-" + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Path $Tmp -Force | Out-Null
  try {
    $resolved = Get-LatestVersion $Tmp
    if (-not $resolved) {
      Die "could not find the latest version (no network?). Pin one with -Version X.Y.Z, or see $ReleasesPage"
    }
    $asset = "mcview-$resolved-${target}.zip"
    $url = "$Base/v$resolved/$asset"
    Write-Log "downloading mcview $resolved for $target..."
    $zip = Join-Path $Tmp $asset
    $shaFile = "${zip}.sha256"
    try {
      Get-File $url $zip
      Get-File "${url}.sha256" $shaFile
    } catch {
      Die "could not download $url`n  Does version $resolved exist for $target? See $ReleasesPage`n  or pin another version with -Version X.Y.Z"
    }

    $expected = ((Get-Content -LiteralPath $shaFile -Raw).Trim() -split '\s+')[0].ToLower()
    if ($expected -notmatch '^[0-9a-f]{64}$') { Die "the published sha256 could not be read: '$expected'" }
    $actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    if ($expected -ne $actual) {
      Die "sha256 mismatch for $asset`n  expected: $expected`n  got: $actual`n  The download arrived truncated or corrupt. Nothing was installed: the previous mcview is untouched. Try again: $url"
    }

    $expand = Join-Path $Tmp 'x'
    try {
      Expand-Archive -LiteralPath $zip -DestinationPath $expand -Force
    } catch {
      Die "could not unpack $asset (truncated download?). Nothing was installed."
    }
    $exe = Get-ChildItem -LiteralPath $expand -Recurse -Filter 'mcview.exe' -File | Select-Object -First 1
    if (-not $exe) { Die "$asset does not contain the mcview.exe binary. Nothing was installed." }

    New-Item -ItemType Directory -Force -Path $BinDir, $StateDir | Out-Null
    Install-Exe ($exe.FullName) 'mcview' @('--version')
    Remove-OldExtract (Join-Path $Tmp 'previo')

    $installed = (& (Join-Path $BinDir 'mcview.exe') --version | Out-String).Trim()
    Set-Content -LiteralPath (Join-Path $StateDir 'installed-version.txt') -Value "mcview $installed" -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $StateDir 'installed-sha.txt') -Value $actual -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $StateDir 'installed-origin.txt') -Value $url -Encoding ASCII
    Show-Summary $installed
  } finally {
    Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
}

# Appends an entry at the end of the raw PATH value, without touching the rest.
function Add-PathEntry([string]$raw, [string]$entry) {
  if (-not $raw) { return $entry }
  if (@($raw -split ';') -contains $entry) { return $raw }
  if ($raw.EndsWith(';')) { return $raw + $entry }
  return $raw + ';' + $entry
}

# Writes the user PATH reading the raw value (DoNotExpand...): entries
# stored as %VARIABLE% stay as they are and the value keeps its type
# (ExpandString if it was one). Returns $true if it changed it.
function Update-UserPath($key, [string]$entry) {
  $names = @($key.GetValueNames())
  if ($names -notcontains 'Path') {
    $key.SetValue('Path', $entry, [Microsoft.Win32.RegistryValueKind]::String)
    return $true
  }
  $raw = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  $new = Add-PathEntry $raw $entry
  if ($new -eq $raw) { return $false }
  $key.SetValue('Path', $new, $key.GetValueKind('Path'))
  return $true
}

# The next command to run: the full path to the installed binary, quoted
# when it holds anything but plain path characters. Single quotes: PowerShell
# expands nothing inside them. It is only printed, never run.
function Format-SetupCommand($exe) {
  if ($exe -notmatch '^[A-Za-z0-9_.:~\\/-]+$') {
    return "'" + $exe.Replace("'", "''") + "' setup"
  }
  return "$exe setup"
}

function Show-Summary($installed) {
  $mcviewExe = Join-Path $BinDir 'mcview.exe'
  $found = Get-Command mcview -ErrorAction SilentlyContinue
  $userKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
  $userPath = ''
  if ($userKey) {
    if (@($userKey.GetValueNames()) -contains 'Path') {
      $userPath = [string]$userKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    }
    $userKey.Close()
  }
  $parts = @()
  if ($userPath) { $parts = @($userPath -split ';' | Where-Object { $_ }) }
  $inUserPath = $parts -contains $BinDir
  $inPath = ($env:Path -split ';') -contains $BinDir
  $prepend = "`$env:Path = `"$BinDir;`$env:Path`""
  $lineaDada = $false

  if (-not $inUserPath) {
    if ($env:MCVIEW_NO_PATH_UPDATE) {
      Write-Host "PATH: $BinDir is not in your user PATH. Put it first in this session:"
      Write-Host "  $prepend"
      $lineaDada = $true
    } else {
      $writable = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
      if ($writable) {
        Update-UserPath $writable $BinDir | Out-Null
        $writable.Close()
      }
      Write-Host "PATH: added $BinDir to your user PATH (open a new terminal to see it)."
    }
  }
  if (($env:Path -split ';') -notcontains $BinDir) { $env:Path = "$BinDir;$env:Path" }

  Write-Host ''
  Write-Log "mcview $installed installed at $mcviewExe"
  if ($found -and $found.Source -and ($found.Source -ieq $mcviewExe)) {
    Write-Host "PATH: OK ($BinDir)"
  } elseif ($found -and $found.Source) {
    Write-Host "WARNING: another mcview at $($found.Source) shadows the newly installed one ($mcviewExe)."
    Write-Host '  Remove that folder from PATH, or uninstall that version.'
    if (-not $lineaDada -and -not $inPath) {
      Write-Host '  Or put it first in this session:'
      Write-Host "  $prepend"
    }
  } else {
    Write-Host "PATH: $BinDir (open a new terminal to have mcview on PATH)"
  }
  Write-Host "Next step: & $(Format-SetupCommand $mcviewExe) (in your project)"
}

# When run, it performs the installation. The test dot-sources
# `install.ps1` with $McviewInstallSkipMain to test only the functions.
if (-not $McviewInstallSkipMain) {
  if ($env:MCVIEW_FROM_SOURCE -eq '1') { $FromSource = $true }

  if ($FromSource) {
    Install-FromSource
  } else {
    Install-FromRelease
  }
}
