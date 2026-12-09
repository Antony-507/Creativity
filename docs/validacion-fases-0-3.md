# Validación de las fases 0 a 3 — 3 de diciembre de 2026

Equipo: i5-1335U, 16 GB, Intel UHD, Windows 11. Compilación release. **Roblox Studio no está
instalado en este equipo**, así que nada de lo que depende de Studio se da por bueno (§18: no cubrir
la integración solo con mocks).

## Resultado

| Fase | Puerta | Estado |
|---|---|---|
| 0 — Viabilidad | Crear/actualizar/deshacer una UI en Studio y subir una imagen | **Abierta**: falta Studio real y Open Cloud con tu cuenta |
| 1 — Núcleo | Guardar/reabrir y recuperar una edición interrumpida | **Cerrada** |
| 2 — MVP de UI | HUD completo sincronizado sin duplicados, con conflictos y undo | **Abierta**: probado con el plugin Luau real, sin Studio |
| 3 — Gráficos | Cambiar un icono y actualizar sus referencias con trazabilidad | **Cerrada** |

## Cómo se comprobó

- **Pruebas automáticas:** 299 pasan, 0 fallan; clippy sin avisos.
- **Fase 1, con la ventana real:** dos «Insertar ScreenGui» y el proceso terminado con
  `taskkill /F` antes del guardado automático. El documento en disco seguía sin ellos; el journal sí
  los tenía. Al reabrir, «Recuperar» devolvió los dos.
- **Proyectos dañados** (documento cortado, vacío, binario, anidado sin fin, de versión futura;
  manifiesto cortado o que apunta fuera; catálogo SQLite roto): se rechazan con un mensaje y la
  ventana sigue. `damaged_projects_are_refused_and_the_window_goes_on`.
- **Fase 3:** `changing_an_icon_updates_its_references_with_a_trace` cambia un icono con archivos
  reales y comprueba qué imágenes se actualizan y la traza.
- **Binarios reales (CLI y MCP por stdio), 14 de 14:** proyecto nuevo, comando aplicado, `.rbxmx`
  legible con el texto editado, gráfico *emblem* y PNG exportados, imagen duplicada guardada una
  vez, MCP que lista, inspecciona, aplica, revierte con la inversa y rechaza lo que Roblox no tiene.
- **Puente:** dos sesiones distinguidas y solo la elegida cambia (C004); 100 propiedades
  confirmadas con p95 de 43,6 ms por HTTP, sin contar el ACK de Studio.
- **Lista permitida contra la API real de Roblox:** todas las clases, propiedades, tipos y enums se
  comprueban contra la base de reflexión de rbx-dom.

## Rendimiento (§14)

| Escenario | Objetivo | Medido |
|---|---|---|
| 1.000 nodos, navegar | p95 ≤ 16,7 ms | p95 6,9 ms, p99 9,0 ms |
| Comando sencillo hasta verse | p95 < 100 ms | 16,8 ms |
| Abrir proyecto | < 3 s | 72 ms |
| 100 propiedades | ACK p95 < 1 s | 43,6 ms sin Studio |

La primera medición dio **52 ms por fotograma**: el Explorador dibujaba las 1.000 filas y la
ventana copiaba el documento y rehacía el informe de fidelidad, el layout y los recortes en cada
fotograma. Ahora se calculan una vez por cambio y el Explorador solo dibuja las filas visibles.

## Fallos encontrados y corregidos

1. **Seguridad:** rutas como `\x`, `/x` o `C:x` salían de la carpeta del proyecto en Windows.
   Ahora se rechaza todo lo que no sea una ruta relativa normal.
2. **Rendimiento:** 52 → 6,9 ms con 1.000 nodos (arriba).
3. **Comandos acotados (C011, §12.4):** la CLI y el MCP aceptaban propiedades y clases que Roblox no
   tiene y solo avisaban. Ahora se rechazan sin tocar nada. `commands_outside_roblox_are_refused_and_change_nothing`.

## 4 de diciembre: cliente del MCP oficial de Studio (§12.1)

`creativity_mcp::client` arranca el servidor de Studio (`%LOCALAPPDATA%\Roblox\mcp.bat`, stdio),
hace el saludo MCP, lista sus herramientas y avisa de las que faltan antes de usarlas
(`list_roblox_studios`, `inspect_instance`, `search_game_tree`, `store_image`). Desde la CLI:
`creativity-cli studio-mcp [herramienta] [json]`. Probado por stdio real contra nuestro servidor
(`apps/cli/tests/studio_mcp.rs`); contra Studio queda pendiente porque no está instalado. 301
pruebas, clippy sin avisos.

## Lo que falta

- **Con Studio:** puertas de las fases 0 y 2; plugin con dos sesiones, Play, permisos denegados y
  conflictos manuales; atlas (`ImageRect`, `SliceCenter`) dentro de Studio.
- **Con tu cuenta:** subir una imagen por Open Cloud (tu API key) y el plugin de Figma en Figma.
- **Sin hacer:** instalador y actualización
  (C013), exportación empaquetada `.creativity` (§11), diagnóstico exportable sin secretos (§18),
  zona segura y navegación con mando o teclado en el prototipo (§5.2), sonda con objeto temporal al
  conectar (§12.2), atajos, temas y escala configurables (§4.2).
