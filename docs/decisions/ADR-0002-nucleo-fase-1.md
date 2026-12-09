# ADR-0002 — Núcleo de la Fase 1: sesión, journal, bloqueo, jobs, catálogo y MCP

**Estado:** aceptada · **Fecha:** 2026-12-02

## Decisiones

1. **`EditSession` es la única puerta de escritura.** La app de escritorio, la CLI y el
   MCP llaman a `execute/undo/redo/save` de `creativity-session`. Así no hay tres
   lógicas distintas (§13).
2. **Journal de escritura anticipada** (`journal/edits-<doc>.jsonl`): cabecera con la
   revisión guardada y una línea por comando *aplicado* (también los de deshacer y
   rehacer, como el comando exacto que mutó el documento). Guardar = escritura atómica
   del documento y borrado del journal. Al abrir:
   - si la cabecera coincide con la revisión guardada → se ofrece recuperar;
   - si no coincide → se aparta como `.stale.jsonl` (nunca se reaplica a ciegas);
   - una última línea cortada (cierre a mitad de escritura) termina el journal.
   Mientras haya recuperación pendiente se bloquean las ediciones, para no pisarla.
3. **Bloqueo por proyecto con `File::try_lock`** (Rust estándar). El SO lo libera si el
   proceso muere, así que no quedan bloqueos huérfanos.
4. **Jobs en hilos con concurrencia limitada (2)** y cancelación cooperativa
   (`ctx.progress(..)?` es punto de cancelación). Los pánicos se convierten en fallo
   del trabajo, no en caída de la app.
5. **Catálogo SQLite** (`rusqlite` con SQLite incluido, licencia MIT; SQLite es de
   dominio público) en `catalog.sqlite`, modo WAL. Migra `links.json` de la Fase 0 una
   sola vez (queda `links.json.migrated`).
6. **MCP propio por stdio, escrito a mano** (JSON-RPC 2.0, protocolo `2025-06-18`):
   pocas herramientas, nombres `[a-z_]`, anotaciones `readOnlyHint`. Las escrituras
   requieren el bloqueo del proyecto; con la app abierta el MCP solo lee. Registro
   de auditoría con argumentos filtrados.

## Pendiente

- Que la app de escritorio aloje el MCP (para editar desde un agente con el proyecto
  abierto) requiere recargar el documento en vivo; se evaluará en la Fase 2/7.
- Cliente del MCP oficial de Studio (§12.1): hecho en `creativity_mcp::client` (stdio, negociación por lista de herramientas); falta probarlo contra Studio.
