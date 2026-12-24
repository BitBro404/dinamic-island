# Compila la isla y crea su instalador para Windows 11, un .exe con GTK incluido, y el mismo paquete en .zip.
#   -Gtk      carpeta de GTK 3 para MSVC (gvsbuild)
#   -Exe      usa este ejecutable en vez de compilar
param([string]$Gtk = 'C:\gtk', [string]$Exe)
$ErrorActionPreference = 'Stop'
$rust = Resolve-Path "$PSScriptRoot\..\.."
$repo = Resolve-Path "$rust\.."
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$rust\target" }
$out = "$target\paquete\isla-dinamica"

$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * -latest -property installationPath
$dumpbin = Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\*.CRT" -Directory | Select-Object -Last 1
if (-not $dumpbin -or -not $crt) { throw 'Faltan las herramientas de C++ de Visual Studio' }

if (-not $Exe) {
    $env:PATH = "$Gtk\bin;$env:PATH"
    $env:PKG_CONFIG_PATH = "$Gtk\lib\pkgconfig"
    cargo build --release --locked --manifest-path "$rust\Cargo.toml"
    if ($LASTEXITCODE) { throw 'No compila' }
    $Exe = "$target\release\isla-dinamica.exe"
}

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory $out | Out-Null
Copy-Item $Exe "$out\isla-dinamica.exe"

# lo que GTK abre por su cuenta: iconos, esquemas, lector de SVG, fuentes y textos en español
foreach ($path in 'share\icons', 'share\glib-2.0\schemas', 'share\locale\es', 'lib\gdk-pixbuf-2.0', 'etc\fonts', 'etc\gtk-3.0', 'share\licenses') {
    New-Item -ItemType Directory (Split-Path "$out\$path") -Force | Out-Null
    Copy-Item "$Gtk\$path" "$out\$path" -Recurse
}
Get-ChildItem $out -Recurse -Include *.pdb, *.lib | Remove-Item

# las DLL que hacen falta, siguiendo sus dependencias
$pending = [Collections.Generic.Queue[string]]::new()
$pending.Enqueue("$out\isla-dinamica.exe")
Get-ChildItem "$out\lib" -Recurse -Filter *.dll | ForEach-Object { $pending.Enqueue($_.FullName) }
while ($pending.Count) {
    foreach ($line in & $dumpbin /nologo /dependents $pending.Dequeue()) {
        $name = $line.Trim()
        if ($name -notmatch '^[\w.+-]+\.dll$' -or (Test-Path "$out\$name")) { continue }
        $from = "$($crt.FullName)\$name", "$Gtk\bin\$name" | Where-Object { Test-Path $_ } | Select-Object -First 1
        if ($from) {
            Copy-Item $from $out
            $pending.Enqueue("$out\$name")
        } elseif (-not (Test-Path "$env:SystemRoot\System32\$name") -and $name -notlike 'api-ms-*') {
            throw "Falta $name"
        }
    }
}

# licencias de las bibliotecas
foreach ($doc in Get-ChildItem "$Gtk\share\doc" -Directory) {
    $texts = Get-ChildItem $doc.FullName -File | Where-Object Name -match '^(COPYING|LICEN[CS]E|COPYRIGHT)'
    if ($texts) {
        New-Item -ItemType Directory "$out\share\licenses\$($doc.Name)" -Force | Out-Null
        $texts | Copy-Item -Destination "$out\share\licenses\$($doc.Name)"
    }
}

# gvsbuild no trae el texto de estas
Set-Content "$out\share\licenses\OTRAS.txt" -Encoding UTF8 @'
FreeType    Portions of this software are copyright The FreeType Project (www.freetype.org). Licencia FTL: https://freetype.org/license.html
libtiff     https://libtiff.gitlab.io/libtiff/project/license.html
libxml2     MIT: https://gitlab.gnome.org/GNOME/libxml2/-/blob/master/Copyright
zlib        https://zlib.net/zlib_license.html
Visual C++  VCRUNTIME140: redistribuible de Microsoft Visual Studio 2022
'@

# el proceso de la cámara
New-Item -ItemType Directory "$out\isla_dinamica\services" | Out-Null
foreach ($name in '__init__', 'camera_worker', 'face_detector', 'identity') {
    Copy-Item "$repo\isla_dinamica\services\$name.py" "$out\isla_dinamica\services"
}
Copy-Item "$PSScriptRoot\Instalar.cmd", "$PSScriptRoot\instalar.ps1", "$PSScriptRoot\desinstalar.ps1", "$PSScriptRoot\isla.ico" $out
$version = [regex]::Match((Get-Content "$rust\Cargo.toml" -Raw), '(?m)^version = "(.+)"').Groups[1].Value
Set-Content "$out\version.txt" $version

$zip = "$target\paquete\isla-dinamica-windows.zip"
Compress-Archive $out $zip -Force
$size = (Get-ChildItem $out -Recurse -File | Measure-Object Length -Sum).Sum

# el instalador lo crea IExpress, que viene con Windows
$setup = "$target\paquete\isla-dinamica-instalador.exe"
$sed = "$target\paquete\instalador.sed"
if (Test-Path $setup) { Remove-Item $setup }
Copy-Item "$PSScriptRoot\asistente.ps1" "$target\paquete"
$run = 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File asistente.ps1'
Set-Content $sed -Encoding Default @"
[Version]
Class=IEXPRESS
SEDVersion=3
[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=1
HideExtractAnimation=1
UseLongFileName=1
InsideCompressed=0
CAB_FixedSize=0
CAB_ResvCodeSigning=0
RebootMode=N
InstallPrompt=
DisplayLicense=
FinishMessage=
TargetName=$setup
FriendlyName=Isla dinámica $version
AppLaunched=$run
PostInstallCmd=<None>
AdminQuietInstCmd=$run -Silencioso
UserQuietInstCmd=$run -Silencioso
SourceFiles=SourceFiles
[SourceFiles]
SourceFiles0=$target\paquete\
[SourceFiles0]
%FILE0%=
%FILE1%=
[Strings]
FILE0="isla-dinamica-windows.zip"
FILE1="asistente.ps1"
"@
# no entiende rutas entre comillas: se le da solo el nombre
Start-Process "$env:SystemRoot\System32\iexpress.exe" '/N /Q instalador.sed' -WorkingDirectory "$target\paquete" -Wait
Remove-Item $sed, "$target\paquete\asistente.ps1"
if (-not (Test-Path $setup)) { throw 'IExpress no creó el instalador' }
'{0}: {1:N0} MB' -f $setup, ((Get-Item $setup).Length / 1MB)
'{0}: {1:N0} MB, {2:N0} MB instalada' -f $zip, ((Get-Item $zip).Length / 1MB), ($size / 1MB)
