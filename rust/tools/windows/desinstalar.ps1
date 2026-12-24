# Quita la isla. Tus ajustes solo se borran si lo confirmas; -Datos responde sin preguntar.
param([ValidateSet('Preguntar', 'Borrar', 'Conservar')][string]$Datos = 'Preguntar')
$ErrorActionPreference = 'Stop'
$app = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\isla-dinamica'
$dir = (Get-ItemProperty $app -ErrorAction SilentlyContinue).InstallLocation
# solo se borra la carpeta que creó el instalador
if (-not $dir -or -not (Test-Path "$dir\isla-dinamica.exe")) { throw 'La isla no está instalada' }

if ($Datos -eq 'Preguntar') {
    Add-Type -AssemblyName System.Windows.Forms
    $text = "¿Borrar también tus ajustes, recordatorios, rostro registrado y el Python de la cámara?`n`nSí: se borra todo y no se puede deshacer.`nNo: solo se quita el programa."
    $answer = [Windows.Forms.MessageBox]::Show($text, 'Desinstalar la isla dinámica', 'YesNoCancel', 'Question', 'Button2')
    if ($answer -eq 'Cancel') { return }
    $Datos = if ($answer -eq 'Yes') { 'Borrar' } else { 'Conservar' }
}

Set-Location $env:TEMP
Get-Process isla-dinamica -ErrorAction SilentlyContinue | Where-Object Path -eq "$dir\isla-dinamica.exe" | ForEach-Object {
    $_.Kill()
    $_.WaitForExit()
}
# quita la línea de «Comando largo» de tu perfil de PowerShell
Start-Process "$dir\isla-dinamica.exe" '--limpiar' -Wait
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' 'isla-dinamica' -ErrorAction SilentlyContinue
Remove-Item "$([Environment]::GetFolderPath('Programs'))\Isla dinámica.lnk" -ErrorAction SilentlyContinue
Remove-Item $dir -Recurse -Force
if ($Datos -eq 'Borrar') {
    foreach ($own in "$env:LOCALAPPDATA\isla-dinamica", "$env:USERPROFILE\.isla-dinamica") {
        if (Test-Path $own) { Remove-Item $own -Recurse -Force }
    }
}
Remove-Item $app -Recurse
