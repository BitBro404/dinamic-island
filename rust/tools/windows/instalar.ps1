# Instala la isla solo para tu usuario, sin administrador, y la abre. Volver a ejecutarlo la actualiza.
param([string]$Destino = "$env:LOCALAPPDATA\Programs\isla-dinamica", [switch]$NoAbrir)
$ErrorActionPreference = 'Stop'
$exe = "$Destino\isla-dinamica.exe"
if (-not (Test-Path "$PSScriptRoot\isla-dinamica.exe")) { throw 'Ejecútalo desde la carpeta descomprimida' }
if ($PSScriptRoot -eq $Destino) { throw 'Ejecútalo desde la carpeta descomprimida, no desde la instalada' }
if ((Test-Path "$Destino\*") -and -not (Test-Path $exe)) { throw "$Destino tiene otros archivos: no se toca" }

# solo puede haber una isla abierta
Get-Process isla-dinamica -ErrorAction SilentlyContinue | Where-Object { -not $NoAbrir -or $_.Path -eq $exe } | ForEach-Object {
    $_.Kill()
    $_.WaitForExit()
}
if (Test-Path $Destino) { Remove-Item $Destino -Recurse -Force }
New-Item -ItemType Directory (Split-Path $Destino) -Force | Out-Null
Copy-Item $PSScriptRoot $Destino -Recurse

$link = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Programs'))\Isla dinámica.lnk")
$link.TargetPath = $exe
$link.WorkingDirectory = $Destino
$link.Save()

# al actualizar se respeta si quitaste el inicio con la sesión
$app = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\isla-dinamica'
if (-not (Test-Path $app)) {
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' 'isla-dinamica' "`"$exe`""
    New-Item $app -Force | Out-Null
}
$remove = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$Destino\desinstalar.ps1`""
$size = [int]((Get-ChildItem $Destino -Recurse -File | Measure-Object Length -Sum).Sum / 1KB)
@{ DisplayName = 'Isla dinámica'; InstallLocation = $Destino; DisplayIcon = $exe; UninstallString = $remove }.GetEnumerator() |
    ForEach-Object { Set-ItemProperty $app $_.Key $_.Value }
@{ EstimatedSize = $size; NoModify = 1; NoRepair = 1 }.GetEnumerator() | ForEach-Object { Set-ItemProperty $app $_.Key $_.Value -Type DWord }

if (-not $NoAbrir) { Start-Process $exe -WorkingDirectory $Destino }
"Isla instalada en $Destino"
