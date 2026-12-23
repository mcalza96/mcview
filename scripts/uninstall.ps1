# Removes what scripts/install.ps1 installed on Windows (the Windows
# counterpart of scripts/uninstall.sh):
#
#   1. The BinDir entry that install.ps1 added to the user's PATH
#      (only that entry; every other entry, raw %VARIABLE% entries
#      and the value kind are preserved, and MCVIEW_NO_PATH_UPDATE
#      skips the PATH entirely, as install.ps1 does).
#   2. $Prefix\bin\mcview.exe, and mcview-extract.exe when it is
#      provably the installer's (same origin/sha check install.ps1
#      uses before removing an old one; anything else stays).
#   3. The installed-*.txt state files.
#
# It does NOT touch what `mcview setup` put in the agents: before the
# binary is removed it says to run `mcview setup --remove` (which
# needs the binary), and at the end it names what remains.
#
# Usage:
#   .\scripts\uninstall.ps1 [-Prefix DIR]
#
# Variables: MCVIEW_INSTALL_PREFIX (default %USERPROFILE%\.local),
# MCVIEW_NO_PATH_UPDATE=1 (do not touch the user's PATH).
#
# Exit code: 0, or 1 when something could not be removed (the binary
# in use, for example). The test dot-sources this file with
# $McviewUninstallSkipMain to exercise only the functions.
param(
  [string]$Prefix = $env:MCVIEW_INSTALL_PREFIX
)

$ErrorActionPreference = 'Stop'
if (-not $Prefix) { $Prefix = Join-Path $HOME '.local' }
$BinDir = Join-Path $Prefix 'bin'
$StateDir = Join-Path $Prefix 'share\mcview-rust'

function Write-Log($msg) { Write-Host "mcview-uninstall: $msg" }

function Get-File($url, $dest) {
  if ($url -match '^https?://') {
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $dest
  } else {
    $path = $url -replace '^file://', ''
    Copy-Item -LiteralPath $path -Destination $dest -Force
  }
}

# Is this mcview-extract.exe byte for byte the one the installer
# brought? Same check as install.ps1's Test-OwnExtract: re-download
# from the recorded origin and compare sha256 hashes.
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

# Removes every occurrence of $entry from a raw PATH value, and
# nothing else: other entries (including empty segments and
# %VARIABLE% ones) stay exactly as they were.
function Remove-PathEntry([string]$raw, [string]$entry) {
  if ($null -eq $raw) { return $raw }
  $parts = @($raw -split ';' | Where-Object { $_ -ne $entry })
  return ($parts -join ';')
}

# Removes $entry from the PATH value of $key, reading it raw
# (DoNotExpand...) and keeping its kind, like install.ps1's
# Update-UserPath. Returns $true when it changed something.
function Remove-UserPathEntry($key, [string]$entry) {
  $names = @($key.GetValueNames())
  if ($names -notcontains 'Path') { return $false }
  $raw = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  $new = Remove-PathEntry $raw $entry
  if ($new -eq $raw) { return $false }
  $key.SetValue('Path', $new, $key.GetValueKind('Path'))
  return $true
}

function Show-WhatRemains {
  Write-Host ''
  Write-Host 'What remains in your agents (this script does not touch it):'
  Write-Host '  - the mcview MCP server registration in each agent that has one'
  Write-Host "  - the mcview skill copy in each agent's skills folder"
  Write-Host "  - any mcview hook entries in your agents' config"
  Write-Host 'Run `mcview setup --remove` before deleting the mcview binary to remove those; it needs a mcview binary. If the binary is already gone, reinstall mcview first (scripts\install.ps1) and run it, or remove them by hand.'
}

function Uninstall-Main {
  $status = 0
  $mcviewExe = Join-Path $BinDir 'mcview.exe'
  $extractExe = Join-Path $BinDir 'mcview-extract.exe'

  if (Test-Path -LiteralPath $mcviewExe) {
    Write-Host 'Before removing the binary: run `mcview setup --remove` first. It needs a mcview binary to unregister the MCP server, remove the skill copies and the mcview hook entries from your agents.'
  }

  # The user's PATH: only the entry install.ps1 added.
  if ($env:MCVIEW_NO_PATH_UPDATE) {
    Write-Log "MCVIEW_NO_PATH_UPDATE is set: the user PATH is not touched ($BinDir was not added by the installer)."
  } else {
    $writable = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    if ($writable) {
      try {
        if (Remove-UserPathEntry $writable $BinDir) {
          Write-Log "removed $BinDir from the user PATH (open a new terminal to see it)."
        } else {
          Write-Log "$BinDir is not in the user PATH; nothing to remove there."
        }
      } catch {
        $status = 1
        Write-Log "warning: could not remove $BinDir from the user PATH: $_"
      } finally {
        $writable.Close()
      }
    }
  }

  # The binary install.ps1 put there. Windows will not delete an
  # .exe in use (an agent's MCP server, an open terminal): say what
  # to do and keep going with the rest, like uninstall.sh.
  if (Test-Path -LiteralPath $mcviewExe) {
    try {
      Remove-Item -LiteralPath $mcviewExe -Force
      Write-Log "removed $mcviewExe"
    } catch {
      $status = 1
      Write-Log "warning: could not remove $mcviewExe (in use?). Close the processes that have it open (an agent's MCP server or a terminal) and try again, or delete it by hand. Detail: $_"
    }
  } else {
    Write-Log "no mcview.exe at $mcviewExe; nothing to remove there."
  }

  # mcview-extract.exe: only when it is provably the installer's.
  if (Test-Path -LiteralPath $extractExe) {
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("mcview-uninstall-" + [guid]::NewGuid().ToString('N'))
    try {
      if (Test-OwnExtract $extractExe $tmp) {
        try {
          Remove-Item -LiteralPath $extractExe -Force
          Write-Log "removed $extractExe (mcview no longer ships it)"
        } catch {
          $status = 1
          Write-Log "warning: mcview no longer ships mcview-extract and $extractExe could not be removed (in use?). Delete it by hand. Detail: $_"
        }
      } else {
        Write-Log "warning: $extractExe stays as it is: there is no proof the installer put it there. If it is mcview's, delete it by hand."
      }
    } finally {
      Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
  }

  foreach ($name in @('installed-version.txt', 'installed-sha.txt', 'installed-origin.txt', 'installed-files.txt')) {
    Remove-Item -LiteralPath (Join-Path $StateDir $name) -Force -ErrorAction SilentlyContinue
  }

  Write-Host ''
  Write-Host "State in ${BinDir}:"
  if (Test-Path -LiteralPath $mcviewExe) {
    Write-Host "  mcview.exe is still there (see the warning above)."
  } else {
    Write-Host '  mcview.exe removed.'
  }
  if (Test-Path -LiteralPath $extractExe) {
    Write-Host '  mcview-extract.exe stays (see the warning above).'
  }

  Show-WhatRemains

  if ($status -ne 0) {
    # throw, not exit: under `irm | iex` an exit would close the
    # user's PowerShell session (the same reason install.ps1 throws).
    throw "mcview-uninstall: something could not be removed (see the warnings above)."
  }
}

if (-not $McviewUninstallSkipMain) {
  Uninstall-Main
}
