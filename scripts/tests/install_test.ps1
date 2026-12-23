# Tests de scripts/install.ps1 contra una release falsa local, sin red
# (T-RUST-19DO).
#
# Uso: pwsh -NoProfile -File scripts/tests/install_test.ps1
#
# Nunca toca el PATH del usuario: corre el instalador con
# MCVIEW_NO_PATH_UPDATE=1 y prefijos temporales.
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$Install = Join-Path $Root 'scripts\install.ps1'
$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("mcview-install-test-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Tmp -Force | Out-Null

$Fallos = 0
function Ok($m) { Write-Host "ok - $m" }
function Falla($m) { Write-Host "FALLA - $m"; $script:Fallos++ }

try {
  $Triple = 'x86_64-pc-windows-msvc'
  $Exe = @('target\debug\mcview.exe', 'target\release\mcview.exe') |
    ForEach-Object { Join-Path $Root $_ } |
    Where-Object { Test-Path -LiteralPath $_ } |
    Select-Object -First 1
  if (-not $Exe) {
    Write-Host 'install_test: falta mcview.exe; compila con: cargo build -p mcview-cli'
    exit 1
  }
  # Hace de binario anterior: solo se compara su contenido, no se ejecuta.
  $Viejo = Join-Path $Tmp 'viejo.exe'
  Set-Content -LiteralPath $Viejo -Value 'binario anterior' -Encoding ASCII

  $esperada = (Select-String -Path (Join-Path $Root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

  $Rel = Join-Path $Tmp 'releases'
  New-Item -ItemType Directory -Path $Rel -Force | Out-Null
  Set-Content -LiteralPath (Join-Path $Rel 'LATEST') -Value '0.3.0' -Encoding ASCII

  # Hasta la 0.3.2 los paquetes traian tambien mcview-extract.exe.
  function New-Release($v) {
    $stage = Join-Path $Tmp "stage\mcview-$v-$Triple"
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'mcview.exe') -Force
    if ($v -eq '0.2.0') {
      Copy-Item -LiteralPath $Viejo -Destination (Join-Path $stage 'mcview-extract.exe') -Force
    }
    $dir = Join-Path $Rel "v$v"
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $zip = Join-Path $dir "mcview-$v-${Triple}.zip"
    Compress-Archive -Path $stage -DestinationPath $zip -Force
    $h = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    Set-Content -LiteralPath "${zip}.sha256" -Value "$h  mcview-$v-${Triple}.zip" -Encoding ASCII
    return $zip
  }
  $Zip = New-Release 0.3.0
  New-Release 0.2.0 | Out-Null

  $Pwsh = (Get-Process -Id $PID).Path
  $env:MCVIEW_NO_PATH_UPDATE = '1'
  $env:MCVIEW_RELEASE_BASE = $Rel

  function Run-Install {
    param([string[]]$InstallArgs = @(), [hashtable]$Env = @{})
    $viejas = @{}
    foreach ($k in $Env.Keys) {
      $viejas[$k] = [Environment]::GetEnvironmentVariable($k)
      [Environment]::SetEnvironmentVariable($k, $Env[$k])
    }
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
      $out = & $Pwsh -NoProfile -File $Install @InstallArgs 2>&1 | Out-String
      $code = $LASTEXITCODE
    } finally {
      $ErrorActionPreference = $eap
      # Una variable que no existia vuelve a no existir: SetEnvironmentVariable
      # con $null la dejaria definida como cadena vacia y el siguiente caso
      # veria una arquitectura vacia en vez de la real.
      foreach ($k in $viejas.Keys) {
        if ($null -eq $viejas[$k]) {
          Remove-Item -LiteralPath "env:$k" -ErrorAction SilentlyContinue
        } else {
          [Environment]::SetEnvironmentVariable($k, $viejas[$k])
        }
      }
    }
    return @{ Code = $code; Out = $out }
  }

  # --- 1. Instalacion correcta de la ultima release, sin compilar.
  $P1 = Join-Path $Tmp 'p1'
  $r = Run-Install @('-Prefix', $P1)
  Write-Host "## instala la ultima release (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0) { Ok 'sale 0' } else { Falla "salio $($r.Code)" }
  $exe1 = Join-Path $P1 'bin\mcview.exe'
  if (Test-Path -LiteralPath $exe1) { Ok "deja $exe1" } else { Falla 'no quedo mcview.exe' }
  if ((Test-Path -LiteralPath $exe1) -and ((& $exe1 --version | Out-String).Trim() -eq $esperada)) {
    Ok "mcview --version = $esperada"
  } else { Falla 'mcview --version no coincide' }
  $exeQuoted = $exe1 + ' setup'
  if ($r.Out.Contains($exeQuoted)) { Ok 'ends with the full-path setup command' } else { Falla 'does not end with the full-path setup command' }
  if ($r.Out -match 'PATH') { Ok 'habla del PATH' } else { Falla 'no habla del PATH' }

  # --- 2. sha256 que no coincide: falla y el binario anterior queda intacto.
  $P2 = Join-Path $Tmp 'p2'
  $r = Run-Install @('-Prefix', $P2)
  $antes = (Get-FileHash -LiteralPath (Join-Path $P2 'bin\mcview.exe') -Algorithm SHA256).Hash
  Set-Content -LiteralPath "${Zip}.sha256" -Value (('0' * 64) + "  mcview-0.3.0-${Triple}.zip") -Encoding ASCII
  $r = Run-Install @('-Prefix', $P2)
  Write-Host "## sha256 malo (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -ne 0) { Ok 'falla con exit != 0' } else { Falla 'no fallo con sha256 malo' }
  if ($r.Out -match 'sha256 mismatch') { Ok 'says the sha256 does not match' } else { Falla 'did not say the sha256 does not match' }
  $despues = (Get-FileHash -LiteralPath (Join-Path $P2 'bin\mcview.exe') -Algorithm SHA256).Hash
  if ($antes -eq $despues) { Ok 'el binario anterior queda intacto' } else { Falla 'el binario anterior cambio' }
  New-Release 0.3.0 | Out-Null

  # --- 3. Descarga cortada: falla sin instalar nada.
  $P3 = Join-Path $Tmp 'p3'
  New-Item -ItemType Directory -Path (Join-Path $P3 'bin') -Force | Out-Null
  Copy-Item -LiteralPath $Viejo -Destination (Join-Path $P3 'bin\mcview.exe') -Force
  $antes = (Get-FileHash -LiteralPath (Join-Path $P3 'bin\mcview.exe') -Algorithm SHA256).Hash
  $bytes = [System.IO.File]::ReadAllBytes($Zip)
  [System.IO.File]::WriteAllBytes($Zip, $bytes[0..199])
  $h = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLower()
  Set-Content -LiteralPath "${Zip}.sha256" -Value "$h  mcview-0.3.0-${Triple}.zip" -Encoding ASCII
  $r = Run-Install @('-Prefix', $P3)
  Write-Host "## descarga cortada (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -ne 0) { Ok 'falla con exit != 0' } else { Falla 'no fallo con la descarga cortada' }
  if ($r.Out -match 'unpack|truncated') { Ok 'says it arrived truncated' } else { Falla 'did not say it arrived truncated' }
  $despues = (Get-FileHash -LiteralPath (Join-Path $P3 'bin\mcview.exe') -Algorithm SHA256).Hash
  if ($antes -eq $despues) { Ok 'el binario anterior queda intacto' } else { Falla 'el binario anterior cambio' }
  New-Release 0.3.0 | Out-Null

  # --- 4. Sistema sin binario publicado.
  # Se guarda el entorno real para comprobar que Run-Install lo deja igual.
  $AntesEntorno = @{}
  foreach ($k in @('PROCESSOR_ARCHITECTURE', 'PROCESSOR_ARCHITEW6432')) {
    $AntesEntorno[$k] = [Environment]::GetEnvironmentVariable($k)
  }
  $r = Run-Install -InstallArgs @('-Prefix', (Join-Path $Tmp 'p4')) -Env @{ 'PROCESSOR_ARCHITECTURE' = 'ARM64'; 'PROCESSOR_ARCHITEW6432' = 'ARM64' }
  Write-Host "## sistema sin binario publicado (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -ne 0) { Ok 'falla con exit != 0' } else { Falla 'no fallo en un sistema sin binario' }
  if ($r.Out -match 'no published binary') { Ok 'says there is no published binary' } else { Falla 'did not say there is no binary' }
  if ($r.Out -match 'system \(ARM64\)') { Ok 'names ARM64' } else { Falla 'did not name ARM64 in the message' }
  if ($r.Out -notmatch 'system \(\s*\)') { Ok 'does not leave the architecture empty' } else { Falla 'the architecture came out empty' }
  if (-not (Test-Path -LiteralPath (Join-Path $Tmp 'p4\bin\mcview.exe'))) { Ok 'no dejo nada instalado' } else { Falla 'dejo algo instalado' }
  foreach ($k in @('PROCESSOR_ARCHITECTURE', 'PROCESSOR_ARCHITEW6432')) {
    $Ahora = [Environment]::GetEnvironmentVariable($k)
    $AntesTxt = if ($null -eq $AntesEntorno[$k]) { '(sin definir)' } else { "'$($AntesEntorno[$k])'" }
    $AhoraTxt = if ($null -eq $Ahora) { '(sin definir)' } else { "'$Ahora'" }
    if ($AntesEntorno[$k] -eq $Ahora) { Ok "$k queda como estaba: $AhoraTxt" } else { Falla "$k quedo $AhoraTxt y estaba $AntesTxt" }
  }

  # --- 5. Reinstalar sobre una version anterior.
  $P5 = Join-Path $Tmp 'p5'
  New-Item -ItemType Directory -Path (Join-Path $P5 'bin') -Force | Out-Null
  Copy-Item -LiteralPath $Viejo -Destination (Join-Path $P5 'bin\mcview.exe') -Force
  $r = Run-Install @('-Prefix', $P5)
  Write-Host "## reinstalar sobre una version anterior (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0) { Ok 'sale 0' } else { Falla "salio $($r.Code)" }
  $h = (Get-FileHash -LiteralPath (Join-Path $P5 'bin\mcview.exe') -Algorithm SHA256).Hash
  $hReal = (Get-FileHash -LiteralPath $Exe -Algorithm SHA256).Hash
  if ($h -eq $hReal) { Ok 'reemplaza el binario anterior' } else { Falla 'no reemplazo el binario anterior' }

  # --- 6. PATH sin la carpeta.
  $P6 = Join-Path $Tmp 'p6'
  $r = Run-Install @('-Prefix', $P6)
  Write-Host "## PATH sin la carpeta (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Out -match 'is not in your user PATH') { Ok 'warns that the folder is not in the user PATH' } else { Falla 'did not warn about PATH' }
  if ($r.Out.Contains($P6)) { Ok 'nombra la carpeta a agregar' } else { Falla 'no nombro la carpeta' }

  # --- 7. Otro mcview delante en el PATH.
  $Otro = Join-Path $Tmp 'otro'
  New-Item -ItemType Directory -Path $Otro -Force | Out-Null
  Copy-Item -LiteralPath $Exe -Destination (Join-Path $Otro 'mcview.exe') -Force
  $P7 = Join-Path $Tmp 'p7'
  $r = Run-Install -InstallArgs @('-Prefix', $P7) -Env @{ 'Path' = "$Otro;$env:Path" }
  Write-Host "## con otro mcview delante (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Out -match 'another mcview') { Ok 'warns that another mcview shadows it' } else { Falla 'did not warn about the other mcview' }
  if ($r.Out.Contains($Otro)) { Ok 'nombra el mcview que tapa' } else { Falla 'no nombro el que tapa' }
  $linea = '$env:Path = "' + (Join-Path $P7 'bin') + ';$env:Path"'
  if ($r.Out.Contains($linea)) { Ok 'da la linea para poner la carpeta nueva primero' } else { Falla "no dio la linea '$linea'" }

  # --- 8. Version fija.
  $P8 = Join-Path $Tmp 'p8'
  $r = Run-Install @('-Prefix', $P8, '-Version', '0.2.0')
  Write-Host "## version fija (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0) { Ok 'sale 0' } else { Falla "salio $($r.Code)" }
  $originFile = Join-Path $P8 'share\mcview-rust\installed-origin.txt'
  if (Test-Path -LiteralPath $originFile) {
    $origin = Get-Content -LiteralPath $originFile -Raw
    if ($origin -match '/v0\.2\.0/') { Ok 'instala la 0.2.0 aunque la ultima sea 0.3.0' } else { Falla "instalo otra: $origin" }
  } else { Falla 'no escribio installed-origin.txt' }
  $Extract8 = Join-Path $P8 'bin\mcview-extract.exe'
  if (-not (Test-Path -LiteralPath $Extract8)) { Ok 'no instala el mcview-extract.exe que trae la 0.2.0' } else { Falla 'instalo mcview-extract.exe' }

  # --- 8b. Actualizar desde un instalador que ponia mcview-extract.exe: quita
  # el suyo, y deja con un aviso el que no consta que puso.
  Copy-Item -LiteralPath $Viejo -Destination $Extract8 -Force
  $r = Run-Install @('-Prefix', $P8)
  Write-Host "## actualizar con el mcview-extract del instalador (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0) { Ok 'sale 0' } else { Falla "salio $($r.Code)" }
  if ((Get-Content -LiteralPath $originFile -Raw) -match '/v0\.3\.0/') { Ok 'actualiza a la 0.3.0' } else { Falla 'no actualizo a la 0.3.0' }
  if (-not (Test-Path -LiteralPath $Extract8)) { Ok 'quita el mcview-extract.exe que puso el instalador' } else { Falla 'dejo el mcview-extract.exe viejo' }
  if ($r.Out -match 'removed') { Ok 'says it removed it' } else { Falla 'did not say it removed it' }

  $Ajeno = Join-Path $Tmp 'ajeno.exe'
  Set-Content -LiteralPath $Ajeno -Value 'programa ajeno' -Encoding ASCII
  $P8b = Join-Path $Tmp 'p8b'
  $r = Run-Install @('-Prefix', $P8b, '-Version', '0.2.0')
  $P8c = Join-Path $Tmp 'p8c'
  New-Item -ItemType Directory -Path (Join-Path $P8c 'bin') -Force | Out-Null
  foreach ($caso in @(@('ajeno', $P8b, $Ajeno), @('sin rastro', $P8c, $Viejo))) {
    $dest = Join-Path $caso[1] 'bin\mcview-extract.exe'
    Copy-Item -LiteralPath $caso[2] -Destination $dest -Force
    $r = Run-Install @('-Prefix', $caso[1])
    Write-Host "## mcview-extract $($caso[0]) (exit=$($r.Code))"
    Write-Host $r.Out
    if ($r.Code -eq 0) { Ok "$($caso[0]): sale 0" } else { Falla "$($caso[0]): salio $($r.Code)" }
    if ((Test-Path -LiteralPath $dest) -and
        ((Get-FileHash -LiteralPath $dest).Hash -eq (Get-FileHash -LiteralPath $caso[2]).Hash)) {
      Ok "$($caso[0]): queda intacto"
    } else { Falla "$($caso[0]): lo toco" }
    if ($r.Out -match 'no record') { Ok "$($caso[0]): warns" } else { Falla "$($caso[0]): did not warn" }
  }

  # --- 9. Prefijo por variable de entorno.
  $P9 = Join-Path $Tmp 'p9'
  $r = Run-Install -Env @{ 'MCVIEW_INSTALL_PREFIX' = $P9 }
  Write-Host "## prefijo por MCVIEW_INSTALL_PREFIX (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0 -and (Test-Path -LiteralPath (Join-Path $P9 'bin\mcview.exe'))) {
    Ok 'acepta MCVIEW_INSTALL_PREFIX'
  } else { Falla 'MCVIEW_INSTALL_PREFIX no funciono' }

  # --- 10. PATH del usuario: agrega sin expandir entradas ni cambiar el tipo.
  $McviewInstallSkipMain = $true
  . $Install
  $ClavePath = 'Software\mcview-install-test-' + [guid]::NewGuid().ToString('N')
  $Clave = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($ClavePath)
  try {
    $Crudo = '%USERPROFILE%\bin;C:\Herramientas'
    $Clave.SetValue('Path', $Crudo, [Microsoft.Win32.RegistryValueKind]::ExpandString)
    Update-UserPath $Clave 'C:\mcview\bin' | Out-Null
    $Nuevo = [string]$Clave.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    Write-Host "## PATH del usuario: '$Nuevo' ($($Clave.GetValueKind('Path')))"
    if ($Nuevo -eq "$Crudo;C:\mcview\bin") { Ok 'agrega la carpeta sin expandir las entradas existentes' } else { Falla "el PATH quedo '$Nuevo'" }
    if ($Clave.GetValueKind('Path') -eq 'ExpandString') { Ok 'conserva el tipo ExpandString' } else { Falla "cambio el tipo a $($Clave.GetValueKind('Path'))" }
    Update-UserPath $Clave 'C:\mcview\bin' | Out-Null
    $Otra = [string]$Clave.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    if ($Otra -eq $Nuevo) { Ok 'no duplica la carpeta si ya esta' } else { Falla 'duplico la carpeta' }
  } finally {
    if ($Clave) { $Clave.Close() }
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($ClavePath, $false)
  }

  # --- 11. mcview.exe en uso: mensaje claro, binario anterior intacto, sin restos.
  $P11 = Join-Path $Tmp 'p11'
  $r = Run-Install @('-Prefix', $P11)
  $Exe11 = Join-Path $P11 'bin\mcview.exe'
  $HashAntes = (Get-FileHash -LiteralPath $Exe11 -Algorithm SHA256).Hash
  $Psi = New-Object System.Diagnostics.ProcessStartInfo
  $Psi.FileName = $Exe11
  $Psi.Arguments = '--mcp'
  $Psi.RedirectStandardInput = $true
  $Psi.UseShellExecute = $false
  $Proc = [System.Diagnostics.Process]::Start($Psi)
  try {
    $r = Run-Install @('-Prefix', $P11)
  } finally {
    if (-not $Proc.HasExited) { $Proc.Kill(); $Proc.WaitForExit() }
    $Proc.Dispose()
  }
  Write-Host "## mcview.exe en uso (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -ne 0) { Ok 'falla con exit != 0' } else { Falla 'no fallo con el exe en uso' }
  if ($r.Out -match 'in use') { Ok 'says it is in use and what to do' } else { Falla 'did not say it was in use' }
  $HashDespues = (Get-FileHash -LiteralPath $Exe11 -Algorithm SHA256).Hash
  if ($HashAntes -eq $HashDespues) { Ok 'el binario anterior queda intacto' } else { Falla 'el binario anterior cambio' }
  $Restos = @(Get-ChildItem -LiteralPath (Join-Path $P11 'bin') -Force | Where-Object { $_.Name -like '.*tmp*' })
  if ($Restos.Count -eq 0) { Ok 'no deja temporales' } else { Falla "dejo $($Restos.Name -join ', ')" }

  # --- 12. The final command carries the full path, quoted when it holds a space.
  $P12 = Join-Path $Tmp 'con espacio'
  $r = Run-Install @('-Prefix', $P12)
  Write-Host "## prefijo con espacio: comando final entre comillas (exit=$($r.Code))"
  Write-Host $r.Out
  if ($r.Code -eq 0) { Ok 'installs with a spaced prefix' } else { Falla "spaced prefix exited $($r.Code)" }
  $bin12 = Join-Path $P12 'bin'
  $esperado12 = "& '" + (Join-Path $bin12 'mcview.exe') + "' setup"
  if ($r.Out.Contains($esperado12)) { Ok 'quotes the full-path setup command' } else { Falla "did not quote the full-path setup command (expected: $esperado12)" }

  # --- 13. uninstall.ps1 (T-ONB-12): PATH del usuario y corrida completa.
  $Uninstall = Join-Path $Root 'scripts\uninstall.ps1'
  if (-not (Test-Path -LiteralPath $Uninstall)) {
    Falla 'falta scripts\uninstall.ps1'
  } else {
    # 13a. Con una clave temporal (nunca el PATH real): sale solo la
    # carpeta del instalador, duplicada o no; lo demas queda crudo.
    $McviewUninstallSkipMain = $true
    . $Uninstall
    $ClaveUPath = 'Software\mcview-uninstall-test-' + [guid]::NewGuid().ToString('N')
    $ClaveU = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($ClaveUPath)
    try {
      $ClaveU.SetValue('Path', '%USERPROFILE%\bin;C:\Herramientas;C:\mcview\bin;C:\mcview\bin', [Microsoft.Win32.RegistryValueKind]::ExpandString)
      $cambioU = Remove-UserPathEntry $ClaveU 'C:\mcview\bin'
      $NuevoU = [string]$ClaveU.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      Write-Host "## uninstall PATH: '$NuevoU' ($($ClaveU.GetValueKind('Path')))"
      if ($cambioU -and $NuevoU -eq '%USERPROFILE%\bin;C:\Herramientas') { Ok 'uninstall quita solo la carpeta del instalador, sin expandir' } else { Falla "uninstall dejo el PATH '$NuevoU'" }
      if ($ClaveU.GetValueKind('Path') -eq 'ExpandString') { Ok 'uninstall conserva el tipo ExpandString' } else { Falla "uninstall cambio el tipo a $($ClaveU.GetValueKind('Path'))" }
      $cambioU2 = Remove-UserPathEntry $ClaveU 'C:\mcview\bin'
      $OtraU = [string]$ClaveU.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      if (-not $cambioU2 -and $OtraU -eq $NuevoU) { Ok 'uninstall no toca las entradas ajenas' } else { Falla 'uninstall toco el PATH por segunda vez' }
    } finally {
      if ($ClaveU) { $ClaveU.Close() }
      [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($ClaveUPath, $false)
    }

    # 13b. Corrida completa sobre un prefijo temporal: retira el
    # binario y el estado, y nombra lo que queda en los agentes. La
    # carpeta temporal no esta en el PATH real del usuario, asi que
    # la corrida no lo escribe.
    $P13u = Join-Path $Tmp 'p13u'
    New-Item -ItemType Directory -Path (Join-Path $P13u 'bin') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $P13u 'share\mcview-rust') -Force | Out-Null
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $P13u 'bin\mcview.exe') -Force
    Set-Content -LiteralPath (Join-Path $P13u 'share\mcview-rust\installed-version.txt') -Value 'mcview 9.9.9' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $P13u 'share\mcview-rust\installed-sha.txt') -Value ('0' * 64) -Encoding ASCII
    $pathUpdateAntes = $env:MCVIEW_NO_PATH_UPDATE
    Remove-Item -LiteralPath 'env:MCVIEW_NO_PATH_UPDATE' -ErrorAction SilentlyContinue
    $eapU = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
      $outU = & $Pwsh -NoProfile -File $Uninstall -Prefix $P13u 2>&1 | Out-String
      $codeU = $LASTEXITCODE
    } finally {
      $ErrorActionPreference = $eapU
      if ($null -eq $pathUpdateAntes) {
        Remove-Item -LiteralPath 'env:MCVIEW_NO_PATH_UPDATE' -ErrorAction SilentlyContinue
      } else {
        $env:MCVIEW_NO_PATH_UPDATE = $pathUpdateAntes
      }
    }
    Write-Host "## uninstall.ps1 sobre lo instalado (exit=$codeU)"
    Write-Host $outU
    if ($codeU -eq 0) { Ok 'uninstall.ps1 sale 0' } else { Falla "uninstall.ps1 salio $codeU" }
    if (-not (Test-Path -LiteralPath (Join-Path $P13u 'bin\mcview.exe'))) { Ok 'uninstall.ps1 retira mcview.exe' } else { Falla 'uninstall.ps1 dejo mcview.exe' }
    if (-not (Test-Path -LiteralPath (Join-Path $P13u 'share\mcview-rust\installed-version.txt'))) { Ok 'uninstall.ps1 retira el estado' } else { Falla 'uninstall.ps1 dejo el estado' }
    if ($outU -match 'mcview setup --remove') { Ok 'uninstall.ps1 dice que corra mcview setup --remove antes' } else { Falla 'uninstall.ps1 no dice mcview setup --remove' }
    if ($outU -match 'What remains in your agents') { Ok 'uninstall.ps1 nombra lo que queda en los agentes' } else { Falla 'uninstall.ps1 no nombra lo que queda' }
    if ($outU -match 'MCP server registration') { Ok 'uninstall.ps1 nombra el registro MCP que queda' } else { Falla 'uninstall.ps1 no nombra el registro MCP' }
    if ($outU -match 'skill copy') { Ok 'uninstall.ps1 nombra la skill que queda' } else { Falla 'uninstall.ps1 no nombra la skill' }
    if ($outU -match 'hook entries') { Ok 'uninstall.ps1 nombra los hooks que quedan' } else { Falla 'uninstall.ps1 no nombra los hooks' }
  }
} finally {
  Remove-Item -LiteralPath $Tmp -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
if ($Fallos -eq 0) {
  Write-Host 'install_test: todo OK'
  exit 0
}
Write-Host "install_test: $Fallos fallas"
exit 1
