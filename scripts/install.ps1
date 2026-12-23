# Instala mcview en Windows sin compilar: descarga la ultima release
# publicada para este sistema, verifica su sha256 y la deja en $Prefix\bin
# (T-RUST-19DO).
#
# Uso:
#   irm https://raw.githubusercontent.com/mcalza96/mcview/main/scripts/install.ps1 | iex
#   .\scripts\install.ps1 [-Version X.Y.Z] [-Prefix DIR] [-Target TRIPLE] [-Base URL] [-FromSource]
#
# Opciones:
#   -Version X.Y.Z   release a instalar (default: la ultima publicada)
#   -Prefix DIR      prefijo; el binario va a DIR\bin (default %USERPROFILE%\.local)
#   -Target TRIPLE   objetivo a descargar (default: x86_64-pc-windows-msvc)
#   -Base URL        base de las descargas (default: releases de GitHub)
#   -FromSource      compila este checkout con cargo e instala (como antes)
#
# Variables equivalentes: MCVIEW_VERSION, MCVIEW_INSTALL_PREFIX,
# MCVIEW_TARGET, MCVIEW_RELEASE_BASE, MCVIEW_FROM_SOURCE=1,
# MCVIEW_NO_PATH_UPDATE=1 (no toca el PATH).
#
# No pide privilegios de administrador, no envia datos y no toca la
# configuracion de ningun agente.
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
  # throw y no exit: con la linea de una sola vez (irm | iex) un exit
  # cerraria la sesion de PowerShell del usuario.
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
  # Un espejo puede publicar LATEST; GitHub no, y ahi se consulta la API.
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

# Instala un .exe de forma atomica: copia a un temporal del mismo
# directorio, lo prueba y recien entonces lo renombra sobre el anterior.
function Install-Exe($src, $name, $checkArgs) {
  $dest = Join-Path $BinDir "${name}.exe"
  $tmp = Join-Path $BinDir ".${name}.tmp.$PID.exe"
  Copy-Item -LiteralPath $src -Destination $tmp -Force
  try {
    if ($checkArgs) {
      & $tmp @checkArgs | Out-Null
      if ($LASTEXITCODE -ne 0) { throw "salio $LASTEXITCODE" }
    }
  } catch {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Die "el binario descargado ($name) no se ejecuta en este sistema: $_"
  }
  try {
    Move-Item -LiteralPath $tmp -Destination $dest -Force
  } catch {
    # Windows no deja reemplazar un .exe en uso. No se deja el temporal ni se
    # toca el binario anterior: se dice que hacer y se corta.
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Die "no se pudo reemplazar $dest porque esta en uso (por ejemplo, el servidor MCP de un agente o una terminal abierta tiene ${name}.exe abierto). Cierra esos procesos y vuelve a intentar: el mcview anterior sigue intacto y no quedo ningun temporal. Detalle: $_"
  }
  Write-Log "instalado $dest"
}

# mcview-extract se retiro despues de la 0.3.2: ya no se instala. El que
# esta en $BinDir es, byte a byte, el que copio este instalador? Consta de
# donde se bajo y su sha256: se baja de nuevo y se compara con el que traia.
# (Desde el codigo no quedaba rastro en Windows.)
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

# Quita el mcview-extract de una version anterior. Si no consta que lo puso
# el instalador, lo deja y avisa. Va antes de reescribir $StateDir.
function Remove-OldExtract($dir) {
  $exe = Join-Path $BinDir 'mcview-extract.exe'
  if (-not (Test-Path -LiteralPath $exe)) { return }
  if (Test-OwnExtract $exe $dir) {
    try {
      Remove-Item -LiteralPath $exe -Force
      Write-Log "retirado ${exe}: mcview ya no lo trae"
    } catch {
      Write-Log "aviso: mcview ya no trae mcview-extract y no se pudo borrar $exe (esta en uso?). Borralo a mano. Detalle: $_"
    }
  } else {
    Write-Log "aviso: mcview ya no trae mcview-extract y $exe queda como esta: no consta que lo pusiera este instalador. Si es de mcview, borralo a mano."
  }
}

function Install-FromSource {
  if (-not $PSScriptRoot) {
    Die "-FromSource necesita el repo: clonalo y corre scripts\install.ps1 -FromSource"
  }
  $root = Split-Path -Parent $PSScriptRoot
  if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Die "falta cargo en el PATH. Instala la release sin compilar: irm https://raw.githubusercontent.com/$Repo/main/scripts/install.ps1 | iex"
  }
  & cargo build --release --locked --manifest-path (Join-Path $root 'Cargo.toml') -p mcview-cli
  if ($LASTEXITCODE -ne 0) { Die "cargo build fallo" }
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
    Die "no hay binario publicado para este sistema ($env:PROCESSOR_ARCHITECTURE). Objetivos publicados: ${Supported}. Revisa $ReleasesPage"
  }
  $Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("mcview-install-" + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Path $Tmp -Force | Out-Null
  try {
    $resolved = Get-LatestVersion $Tmp
    if (-not $resolved) {
      Die "no se pudo averiguar la ultima version (sin red?). Fija una con -Version X.Y.Z o revisa $ReleasesPage"
    }
    $asset = "mcview-$resolved-${target}.zip"
    $url = "$Base/v$resolved/$asset"
    Write-Log "descargando mcview $resolved para $target..."
    $zip = Join-Path $Tmp $asset
    $shaFile = "${zip}.sha256"
    try {
      Get-File $url $zip
      Get-File "${url}.sha256" $shaFile
    } catch {
      Die "no se pudo descargar $url`n  Existe la version $resolved para $target? Revisa $ReleasesPage`n  o fija otra version con -Version X.Y.Z"
    }

    $expected = ((Get-Content -LiteralPath $shaFile -Raw).Trim() -split '\s+')[0].ToLower()
    if ($expected -notmatch '^[0-9a-f]{64}$') { Die "el sha256 publicado no se entiende: '$expected'" }
    $actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    if ($expected -ne $actual) {
      Die "sha256 no coincide para $asset`n  esperado: $expected`n  obtenido: $actual`n  La descarga llego cortada o corrupta. No se instalo nada: el mcview anterior sigue intacto. Reintenta: $url"
    }

    $expand = Join-Path $Tmp 'x'
    try {
      Expand-Archive -LiteralPath $zip -DestinationPath $expand -Force
    } catch {
      Die "no se pudo descomprimir $asset (descarga cortada?). No se instalo nada."
    }
    $exe = Get-ChildItem -LiteralPath $expand -Recurse -Filter 'mcview.exe' -File | Select-Object -First 1
    if (-not $exe) { Die "$asset no trae el binario mcview.exe. No se instalo nada." }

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

# Agrega una entrada al final del valor crudo del PATH, sin tocar el resto.
function Add-PathEntry([string]$raw, [string]$entry) {
  if (-not $raw) { return $entry }
  if (@($raw -split ';') -contains $entry) { return $raw }
  if ($raw.EndsWith(';')) { return $raw + $entry }
  return $raw + ';' + $entry
}

# Escribe el PATH del usuario leyendo el valor crudo (DoNotExpand...): las
# entradas guardadas como %VARIABLE% quedan tal cual y el valor conserva su
# tipo (ExpandString si lo era). Devuelve $true si lo cambio.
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
      Write-Host "PATH: $BinDir no esta en el PATH del usuario. Ponlo primero en esta sesion:"
      Write-Host "  $prepend"
      $lineaDada = $true
    } else {
      $writable = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
      if ($writable) {
        Update-UserPath $writable $BinDir | Out-Null
        $writable.Close()
      }
      Write-Host "PATH: agregado $BinDir al PATH del usuario (abre una terminal nueva para verlo)."
    }
  }
  if (($env:Path -split ';') -notcontains $BinDir) { $env:Path = "$BinDir;$env:Path" }

  Write-Host ''
  Write-Log "mcview $installed instalado en $mcviewExe"
  if ($found -and $found.Source -and ($found.Source -ieq $mcviewExe)) {
    Write-Host "PATH: OK ($BinDir)"
  } elseif ($found -and $found.Source) {
    Write-Host "OJO: otro mcview en $($found.Source) tapa al recien instalado ($mcviewExe)."
    Write-Host '  Quita esa carpeta del PATH o desinstala esa version.'
    if (-not $lineaDada -and -not $inPath) {
      Write-Host '  O ponlo primero en esta sesion:'
      Write-Host "  $prepend"
    }
  } else {
    Write-Host "PATH: $BinDir (abre una terminal nueva para tener mcview en el PATH)"
  }
  Write-Host 'Siguiente paso: mcview --init (dentro de tu proyecto)'
}

# Al ejecutarse corre la instalacion. El test hace `. install.ps1` con
# $McviewInstallSkipMain para probar solo las funciones.
if (-not $McviewInstallSkipMain) {
  if ($env:MCVIEW_FROM_SOURCE -eq '1') { $FromSource = $true }

  if ($FromSource) {
    Install-FromSource
  } else {
    Install-FromRelease
  }
}
