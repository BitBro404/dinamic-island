# Lo que ejecuta el instalador de un solo archivo: pregunta, descomprime e instala.
# -Silencioso no pregunta ni enseña ventanas; el código de salida dice si fue bien.
param([switch]$Silencioso, [switch]$NoAbrir)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.IO.Compression.FileSystem
[Windows.Forms.Application]::EnableVisualStyles()
$title = 'Isla dinámica'
$front = New-Object Windows.Forms.Form -Property @{ TopMost = $true } # la ventana sale delante de las demás
function Show-Message([string]$text, [string]$buttons, [string]$icon) {
    [Windows.Forms.MessageBox]::Show($front, $text, $title, $buttons, $icon)
}
try {
    if (-not [Environment]::Is64BitOperatingSystem -or [Environment]::OSVersion.Version.Build -lt 22000) {
        throw 'Hace falta Windows 11 de 64 bits.'
    }
    if (-not $Silencioso) {
        $text = "Se instalará la isla solo para tu usuario, sin administrador. Arrancará con tu sesión.`n`nSi ya la tienes, se actualiza y conserva tus ajustes."
        if ((Show-Message $text 'OKCancel' 'Information') -ne 'OK') { exit 1 }
        $form = New-Object Windows.Forms.Form -Property @{
            Text = $title; ClientSize = '320,90'; StartPosition = 'CenterScreen'; FormBorderStyle = 'FixedDialog'; ControlBox = $false; TopMost = $true
        }
        $form.Controls.Add((New-Object Windows.Forms.Label -Property @{ Text = 'Instalando…'; Dock = 'Fill'; TextAlign = 'MiddleCenter' }))
        $form.Show()
        $form.Refresh()
    }
    [IO.Compression.ZipFile]::ExtractToDirectory("$PSScriptRoot\isla-dinamica-windows.zip", "$PSScriptRoot\paquete")
    & "$PSScriptRoot\paquete\isla-dinamica\instalar.ps1" -NoAbrir:$NoAbrir | Out-Null
    if ($form) {
        $form.Close()
        Show-Message 'La isla está instalada. La tienes arriba, en el centro de la pantalla, y en el menú Inicio.' 'OK' 'Information' | Out-Null
    }
} catch {
    if ($form) { $form.Close() }
    if (-not $Silencioso) { Show-Message "No se pudo instalar.`n`n$_" 'OK' 'Error' | Out-Null }
    exit 1
}
