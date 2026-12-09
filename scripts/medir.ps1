# Mide el rendimiento de Creativity en este equipo y deja un informe en docs\mediciones.
#
# Uso (desde la raíz del proyecto):
#   powershell -ExecutionPolicy Bypass -File scripts\medir.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Exe "C:\Program Files\Creativity\Creativity.exe" -Instalado "C:\Program Files\Creativity"
#
# Abre dos veces una ventana «Creativity (medición)» sobre proyectos temporales:
#   1. --medir-reposo: editor con un HUD pequeño, quieto 8 s (memoria base).
#   2. --medir: HUD de 500 objetos a 1280 x 720, arrastre, reposo, código de más
#      de mil líneas y escena por CPU de unos 20 000 triángulos a 640 x 360.
# No toca los proyectos ni los ajustes del usuario. No mueva la ventana mientras mide.

param(
    [string]$Exe = "",
    [string]$Salida = "",
    [string]$Instalado = ""
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$raiz = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    foreach ($c in "dist\Creativity.exe", "target\release\Creativity.exe") {
        $p = Join-Path $raiz $c
        if (Test-Path $p) { $Exe = $p; break }
    }
}
if (-not $Exe -or -not (Test-Path $Exe)) { throw "No encuentro Creativity.exe. Compila con: cargo build -p creativity-desktop --release" }
$Exe = (Resolve-Path $Exe).Path
if (-not $Salida) { $Salida = Join-Path $raiz "docs\mediciones" }
New-Item -ItemType Directory -Force $Salida | Out-Null

# Memoria máxima del proceso (conjunto de trabajo), muestreada cada 200 ms.
function Medir-Proceso([string]$argumentos, [int]$limite) {
    $p = Start-Process -FilePath $Exe -ArgumentList $argumentos -PassThru
    $max = 0
    $t0 = Get-Date
    while (-not $p.HasExited) {
        try { $p.Refresh(); if ($p.WorkingSet64 -gt $max) { $max = $p.WorkingSet64 } } catch {}
        if (((Get-Date) - $t0).TotalSeconds -gt $limite) {
            Stop-Process -Id $p.Id -Force
            throw "La medición tardó más de $limite s"
        }
        Start-Sleep -Milliseconds 200
    }
    [math]::Round($max / 1MB)
}

function Carpeta-MB([string]$dir) {
    if (-not $dir -or -not (Test-Path $dir)) { return $null }
    [math]::Round(((Get-ChildItem $dir -Recurse -File | Measure-Object Length -Sum).Sum) / 1MB, 1)
}

Write-Host "== 1/2 Memoria del editor en reposo"
$base = Medir-Proceso "--medir-reposo" 120
Write-Host "== 2/2 HUD de 500 objetos, código y escena"
$json = Join-Path $env:TEMP ("creativity-medicion-{0}.json" -f [guid]::NewGuid())
$carga = Medir-Proceso ("--medir `"{0}`"" -f $json) 600
if (-not (Test-Path $json)) { throw "La aplicación no escribió el resultado" }
$m = Get-Content $json -Raw -Encoding UTF8 | ConvertFrom-Json

$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
$ram = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
$gpus = (Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name) (controlador $($_.DriverVersion))" }) -join "; "
$video = Get-CimInstance Win32_VideoController | Where-Object { $_.CurrentHorizontalResolution } | Select-Object -First 1
$pantalla = if ($video) { "$($video.CurrentHorizontalResolution) x $($video.CurrentVerticalResolution)" } else { "desconocida" }
$so = Get-CimInstance Win32_OperatingSystem
$exeMB = [math]::Round((Get-Item $Exe).Length / 1MB, 1)
$msi = Join-Path (Split-Path $Exe) "Creativity.msi"
$msiMB = if (Test-Path $msi) { [math]::Round((Get-Item $msi).Length / 1MB, 1) } else { $null }
if (-not $Instalado) {
    foreach ($c in "$env:ProgramFiles\Creativity", "$env:LOCALAPPDATA\Programs\Creativity") { if (Test-Path $c) { $Instalado = $c; break } }
}
$instMB = Carpeta-MB $Instalado

function Veredicto([bool]$ok) { if ($ok) { "Cumple" } else { "No cumple" } }
$a = $m.arrastre
$c = $m.codigo.vista_valida
$e = $m.escena_cpu
$paquete = if ($msiMB) { $msiMB } else { $exeMB }
$filas = @(
    "| Editor con documento pequeño | Proceso por debajo de 500 MB | $base MB | $(Veredicto ($base -lt 500)) |",
    "| HUD de $($m.objetos_del_hud) objetos, CPU, 1280 x 720, arrastrando | 30 FPS y p95 por debajo de 200 ms | $($a.fps_medio) FPS, p95 $($a.ms_p95) ms | $(Veredicto (($a.fps_medio -ge 30) -and ($a.ms_p95 -lt 200))) |",
    "| Código UI de $($c.lineas) líneas | Vista válida en menos de 300 ms p95, tras la espera configurada | p95 $($c.ms_p95) ms + espera de $($m.codigo.espera_configurada_ms) ms | $(Veredicto ($c.ms_p95 -lt 300)) |",
    "| Escena por CPU, $($e.triangulos) triángulos, $($e.ancho) x $($e.alto) | 15 FPS | $($e.fps_medio) FPS, p95 $($e.ms_p95) ms | $(Veredicto ($e.fps_medio -ge 15)) |",
    "| Escena con iGPU, 100 000 triángulos, 1280 x 720 | 30 FPS | No aplica: el visor 3D dibuja por CPU | — |",
    "| Paquete base | Menos de 150 MB | $paquete MB$(if ($msiMB) { ' (MSI)' } else { ' (ejecutable)' }) | $(Veredicto ($paquete -lt 150)) |"
)
$fecha = Get-Date -Format "yyyy-MM-dd HH:mm"
$informe = @"
# Medición de rendimiento · $fecha

Generado por ``scripts/medir.ps1`` con ``$(Split-Path $Exe -Leaf)`` versión $($m.version).

## Equipo

| Dato | Valor |
|---|---|
| Procesador | $cpu |
| Memoria | $ram GB |
| Tarjetas gráficas | $gpus |
| Pantalla | $pantalla, escala $($m.escala_de_pantalla) |
| Sistema | $($so.Caption) $($so.Version) |
| Motor de dibujo | $($m.motor_de_dibujo) |

## Metas del plan

| Escenario | Meta | Medido | Resultado |
|---|---|---|---|
$($filas -join "`n")

## Detalle

| Medida | Valor |
|---|---|
| Arrastre | $($a.fotogramas) fotogramas, $($a.fps_medio) FPS, p50 $($a.ms_p50) ms, p95 $($a.ms_p95) ms |
| Tiempo de la aplicación por fotograma al arrastrar | p50 $($m.actualizacion_al_arrastrar.ms_p50) ms, p95 $($m.actualizacion_al_arrastrar.ms_p95) ms |
| Reposo con 500 objetos | $($m.reposo.fps_medio) FPS, p95 $($m.reposo.ms_p95) ms |
| Memoria máxima con 500 objetos | $carga MB |
| Ejecutable | $exeMB MB |
| Instalado | $(if ($instMB) { "$instMB MB en $Instalado" } else { "sin instalar en este equipo" }) |

Los FPS se miden sin sincronía vertical, para que el refresco de la pantalla no sea el techo. La memoria es el conjunto de trabajo máximo del proceso, muestreado cada 200 ms.
"@
$nombre = "medicion-" + (Get-Date -Format "yyyy-MM-dd-HHmm")
$informe | Out-File -Encoding utf8 (Join-Path $Salida "$nombre.md")
Copy-Item $json (Join-Path $Salida "$nombre.json")
Remove-Item $json
Write-Host "Listo: $(Join-Path $Salida "$nombre.md")"
