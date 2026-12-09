# ADR-0012 — Código ↔ diseño en Luau declarativo

**Estado:** aceptada · **Fecha:** 2026-12-04

Primer punto del orden sugerido en `Creativity_Pendiente.md` (plan unificado §5.3–5.5 y §20).

## Decisiones

1. **Formato:** `return UI.Clase({ id = "…", Name = "…", Propiedad = valor }, { hijos })`, con los
   nombres de clase y de propiedad de Roblox, así el mapeo es 1:1 y estable. Se aceptan los alias
   `UI.Screen`, `UI.Panel`, `UI.Label`, `UI.Button` y `UI.Image` del ejemplo del plan. El archivo es
   Luau válido: una prueba lo ejecuta en Luau real con un `UI` simulado.
2. **Analizador propio, no Tree-sitter ni `full_moon`:** el subconjunto (tablas, textos, números,
   `true/false`, `Enum.X.Y` y constructores como `UDim2.fromOffset`) cabe en unas 400 líneas y
   guarda la posición de cada objeto y propiedad. No añade dependencias. Si hace falta Luau completo,
   se cambia por `full_moon`.
3. **Solo valores escritos.** Expresiones como `theme.spacing * 2` dan un error con su línea.
   Las propiedades calculadas quedan pendientes.
4. **Código → documento:** se compara con el documento y sale un solo comando `Group`, es decir, un
   paso de deshacer. Los objetos sin `id` reciben uno y se escribe en el código. No se puede cambiar
   la clase de un `id` existente (hay que quitarle el id). Las propiedades `Ref` y `CFrame` no van en
   el código y el documento las conserva.
5. **Documento → código:** se reescribe solo el valor que cambió, y se añaden o quitan líneas de
   propiedades, así que los comentarios y el formato se conservan. El resultado se relee para
   confirmar que coincide con el documento; si no coincide, se reescribe el archivo entero. Añadir,
   borrar o mover objetos desde el lienzo también reescribe el archivo y pierde los comentarios
   (`ponytail:` en el código, con la mejora indicada).
6. **Un error al escribir no cambia nada:** el lienzo se queda en la última versión válida y se
   muestra la línea del error. Si mientras tanto se cambia el lienzo, al arreglar el código manda el
   código; se avisa en el panel. La fusión a tres vías queda pendiente.
7. **Dónde vive:** en `code/ui.luau` dentro del proyecto. Se accede desde la pestaña *Código* del
   panel izquierdo (que guarda su propio ancho, hasta 900 px), con `creativity-cli code [--apply]` y
   con las herramientas MCP `code_read` y `code_patch`. Todas usan `creativity_ui_editor::code`.

## Pruebas

- `crates/ui-editor/src/code.rs`: ida y vuelta exacta, el ancho editado desde los dos lados,
  errores con línea, ids nuevos, borrados, Luau real y 100 ediciones alternadas que conservan ids
  y comentarios (aceptación del §5.7).
- `apps/cli/tests/code.rs`, `crates/mcp/src/tests.rs` (`code_is_read_and_patched_like_the_canvas`)
  y `apps/desktop/src/ui_tests.rs` (`code_and_canvas_edit_the_same_button`).
