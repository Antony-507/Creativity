# ADR-0001 — Stack de la Fase 0 y política de dependencias (backlog C001)

**Estado:** aceptada para la Fase 0 · **Fecha:** 2026-12-02

## Contexto

El plan maestro (§10.2) propone Rust estable, egui/eframe, wgpu, JSON versionado,
un puente HTTP en loopback y un plugin Luau. La Fase 0 debe probar el circuito
crear → enviar a Studio → deshacer → reconectar sin duplicados.

## Decisión

| Capa | Elección Fase 0 | Motivo / pendiente |
|---|---|---|
| UI de escritorio | eframe/egui 0.38, backend **glow** (OpenGL) | Arranque simple en Windows. wgpu queda para el viewport 3D (Fase 4); cambiar el backend de eframe es una línea. |
| Documento | JSON versionado (`schema_version`), escritura atómica (tmp + rename), copia `.vN.bak` antes de migrar | §11. SQLite para el catálogo llega con la biblioteca de assets (C012). |
| Comandos | `creativity-commands`: un único `Command` serializable con inverso exacto | UI, CLI y (después) MCP usan los mismos manejadores (§13). |
| Puente | `tiny_http` en 127.0.0.1, el plugin sondea cada 300 ms | Sin WebSockets (§12.1). Rechaza `Origin` y `Host` ajenos (DNS rebinding). Puerto 34880 (Rojo usa 34872). |
| Serialización Roblox | rbx-dom (`rbx_dom_weak`, `rbx_xml`, `rbx_reflection_database`) | Exportación `.rbxmx` local y empaquetado del plugin (prioridad Fase 0 de la v1.1). |
| Subida de imágenes | Open Cloud `assets/v1` con API key en el Administrador de credenciales de Windows (`keyring`) | Pendiente de validar con cuenta real: si el ID devuelto (tipo Decal) sirve directo en `ImageLabel.Image`. |
| Pruebas del plugin | `mlua` (Luau vendorizado) ejecuta el `Protocol.lua` real contra lotes del planificador Rust | No sustituye la prueba en Studio (§18). |

Versiones fijadas por `Cargo.lock`; el toolchain sigue `stable` (`rust-toolchain.toml`).

## Licencias

- Todas las dependencias directas son MIT, Apache-2.0 o doble MIT/Apache-2.0
  (egui/eframe, rbx-dom, tiny_http, ureq, serde, clap, uuid, sha2, image, rfd, keyring, mlua).
  Luau (vendorizado por mlua, solo en pruebas) es MIT.
- **No se copió código** de los repositorios de referencia (storytold/*, Blender,
  Figma, Unity, UnrealSharp, rea). Se usaron como referencia de interacción
  únicamente, según la política de incorporación del §3.
- Antes de distribuir un instalador: ejecutar `cargo deny check licenses` (o
  `cargo about`) y adjuntar el aviso de terceros generado.

## Consecuencias

- El núcleo (`core`, `document`, `commands`, `sync`, `roblox`) compila y se prueba sin ventana.
- Cambiar egui por otra UI no afecta al documento, a los comandos ni a la sincronización.
