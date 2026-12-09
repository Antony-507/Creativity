# Compila Creativity en modo release y genera el instalador dist\Instalar-Creativity.exe.
#
# Uso (desde la raíz del proyecto):
#   powershell -ExecutionPolicy Bypass -File scripts\instalador.ps1
#
# 1. Compila la aplicación, la línea de órdenes y la extensión de ejemplo.
# 2. Arma el paquete en target\paquete (programas, complemento de Studio y extensión).
# 3. Compila el instalador con ese paquete comprimido dentro (CREATIVITY_PAYLOAD).
# 4. Copia todo a dist\.

$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent $PSScriptRoot
Set-Location $raiz
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

Write-Host '== 1/4 Compilando Creativity (release)' -ForegroundColor White
cargo build --release -p creativity-desktop -p creativity-cli -p creativity-mcp --bins
if ($LASTEXITCODE -ne 0) { throw 'Falló la compilación de Creativity' }

$rel = Join-Path $raiz 'target\release'
$paquete = Join-Path $raiz 'target\paquete'
Write-Host '== 2/4 Armando el paquete' -ForegroundColor White
if (Test-Path $paquete) { Remove-Item -Recurse -Force $paquete }
New-Item -ItemType Directory -Force (Join-Path $paquete 'extensions\ejemplo') | Out-Null
Copy-Item (Join-Path $rel 'Creativity.exe') $paquete
Copy-Item (Join-Path $rel 'creativity-cli.exe') $paquete
Copy-Item (Join-Path $raiz 'THIRD-PARTY-NOTICES.md') $paquete
& (Join-Path $rel 'creativity-cli.exe') plugin build --out (Join-Path $paquete 'CreativityBridge.rbxmx')
if ($LASTEXITCODE -ne 0) { throw 'No se pudo generar el complemento de Studio' }
Copy-Item (Join-Path $rel 'ext-ejemplo.exe') (Join-Path $paquete 'extensions\ejemplo')
$manifiesto = [ordered]@{
    name        = 'Ejemplo'
    version     = '1.0.0'
    description = 'Extensión de ejemplo: cuenta nodos y pasa los textos a mayúsculas o minúsculas'
    command     = 'ext-ejemplo.exe'
    permission  = 'edit'
}
$json = $manifiesto | ConvertTo-Json
[System.IO.File]::WriteAllText((Join-Path $paquete 'extensions\ejemplo\extension.json'), $json, (New-Object System.Text.UTF8Encoding $false))

Write-Host '== 3/4 Compilando el instalador' -ForegroundColor White
$env:CREATIVITY_PAYLOAD = $paquete
cargo build --release -p creativity-installer
$codigo = $LASTEXITCODE
Remove-Item Env:CREATIVITY_PAYLOAD
if ($codigo -ne 0) { throw 'Falló la compilación del instalador' }

Write-Host '== 4/4 Copiando a dist' -ForegroundColor White
$dist = Join-Path $raiz 'dist'
New-Item -ItemType Directory -Force (Join-Path $dist 'extensions\ejemplo') | Out-Null
Copy-Item (Join-Path $paquete '*') $dist -Recurse -Force
Copy-Item (Join-Path $rel 'Instalar-Creativity.exe') $dist -Force
$mb = [math]::Round((Get-Item (Join-Path $dist 'Instalar-Creativity.exe')).Length / 1MB, 1)
Write-Host "Listo: dist\Instalar-Creativity.exe ($mb MB)" -ForegroundColor Green
