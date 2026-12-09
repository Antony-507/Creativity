# ADR-0003 — MVP de UI de la Fase 2: componentes, tokens, ensayo, Figma y PNG

**Estado:** aceptada · **Fecha:** 2026-12-02

## Decisiones

1. **Los componentes se resuelven al expandir el comando.** `expand(doc, cmd)` convierte
   un cambio en el original en un único lote que también actualiza las instancias, los
   tokens y la estructura. El documento siempre contiene nodos concretos, así que el
   planificador a tres vías, la exportación y el journal no saben nada de componentes.
   Deshacer es el inverso exacto del lote. La recuperación usa `execute_raw` porque el
   journal guarda el comando ya expandido. Los ciclos se rechazan.
2. **Overrides explícitos por propiedad.** Editar una instancia marca la propiedad; el
   original deja de pisarla hasta que se restablece. Una variante es un conjunto con
   nombre de overrides. La posición y el nombre del nodo raíz (`PLACEMENT`) nunca se propagan.
3. **Esquema de documento 2.** `NodeMeta` y `Document.design` tienen valores por
   defecto; la migración desde el 1 es la identidad y conserva la copia previa.
4. **Los estados simulados solo son vista previa.** Un escenario guarda cambios
   aparte; nunca se envían a Studio ni se exportan a `.rbxmx`.
5. **Contrato Luau en dos archivos.** `.gen.luau` se reescribe siempre; `.luau` se crea una
   sola vez y no se toca más. Solo presentación: ninguna lógica de daño, compra o recompensa.
6. **Reimportar de Figma es una fusión a tres vías** con la base guardada en `Origin`. Lo
   que cambiaste tú se conserva; si Figma también lo cambió, es un conflicto visible. El
   exportador es un plugin sin acceso a red, por lo que no hay credenciales de Figma.
7. **PNG con el mismo dibujo del lienzo** en un framebuffer fuera de pantalla: no hay un
   segundo renderizador que pueda divergir.
8. **Conflicto de Studio como variante (C009).** Además de conservar un lado, se
   puede guardar la versión de Studio como copia.

## Límites conocidos

- Las variantes no guardan propiedades borradas.
- El ensayo estima el ancho del texto y mide el contraste solo contra los ancestros.
- Degradados, sombras y rotación de Figma se informan como pérdida.
- No probado en Roblox Studio real ni en Figma real.
