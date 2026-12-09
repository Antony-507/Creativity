# ADR-0013: logo e instalador propios

Fecha: 4 dic 2026. Estado: aceptada.

## Contexto

El usuario entregó el logo de Creativity (una «C/E» blanca con un destello de
cuatro puntas, sobre una baldosa negra) y pidió dos cosas: que sustituya al
icono por defecto en todas partes, y un instalador llamativo con los colores
del logo. En el equipo no hay Inno Setup, NSIS ni WiX, y descargarlos
requiere permiso.

## Decisión

- **Logo**: `assets/brand/logo.png` (512 px, fondo transparente, recortado
  del original) y `logo.ico` (de 16 a 256 px).
  - La ventana y la barra de tareas lo toman con `with_icon`.
  - La barra de menús lo muestra a 18 px y la pantalla de inicio a 112 px, con
    el texto alternativo «Logo de Creativity» (`theme::logo`).
- **Icono de los .exe**: `assets/brand/winres.rs` escribe a mano el recurso
  compilado (`.res`) con `RT_ICON` y `RT_GROUP_ICON`. El enlazador de MSVC lo
  acepta tal cual, así que no hace falta `rc.exe` ni un crate más. Lo usan el
  `build.rs` de la app, de la CLI y del instalador.
- **Instalador** (`apps/installer`, `Creativity-Instalador.exe`):
  - Una sola ventana egui, sin marco, en negro y blanco. El trazo diagonal
    del logo cruza la ventana con un brillo que lo recorre (más rápido
    mientras instala), con luz suave detrás del logo y destellos de cuatro
    puntas. Usa Bahnschrift para los títulos y Segoe UI para el texto.
  - Lleva la app y la CLI comprimidas con deflate (`flate2`, ya presente):
    pasan de 52 MB a 28 MB.
  - Instala solo para el usuario, sin permisos de administrador, en
    `%LOCALAPPDATA%\Programs\Creativity`.
  - Crea el acceso en el menú Inicio (y en el escritorio si se elige) con
    WScript.Shell, y registra la entrada de desinstalación en HKCU.
  - Copia el plugin de Studio a la carpeta de instalación, pero no lo
    instala en Roblox.
  - Deja una copia de sí mismo como «Desinstalar Creativity.exe», que con
    `--uninstall` quita los accesos, la entrada y los archivos. Los proyectos
    y la configuración se quedan.
  - `scripts/instalador.ps1` compila en orden: primero la app y la CLI, luego
    el instalador.

## Consecuencias

- Hay pruebas para el recurso de icono, el logo en la interfaz, el paquete
  comprimido, instalar sobre una instalación previa y desinstalar sin restos.
  En las pruebas no se tocan los accesos ni el registro.
- La parte de sistema (accesos directos y registro) solo se comprobó sin
  ejecutarla: el script de PowerShell se analizó y no tiene errores de
  sintaxis. Falta una instalación real.
- El instalador no está firmado: Windows SmartScreen puede avisar la primera
  vez.
- El icono del plugin dentro de Studio necesitaría subir la imagen a Roblox:
  no se hace sin que el usuario lo pida.
