# ADR-0004 — Gráficos de la Fase 3: documentos, dibujo y salidas vinculadas

**Estado:** aceptada · **Fecha:** 2026-12-02

## Decisiones

1. **Un gráfico es un `Document` más** (`DocumentKind::Graphic`, esquema 3). Reutiliza
   comandos, deshacer, journal de recuperación y guardado. Todos los documentos del
   proyecto comparten el bloqueo; cada uno tiene su historial y su journal.
2. **Un solo dibujo, en CPU** (`vello_cpu`). El lienzo, las salidas, las miniaturas y la
   terminal usan el mismo código: lo que se ve es lo que se exporta, sin depender de la GPU.
   Al arrastrar documentos pesados el lienzo baja a media resolución.
3. **Las salidas son recetas con hash.** `planned` calcula el hash de lo que afecta al
   aspecto (capas resueltas, tokens, estado, fuentes, imágenes) sin dibujar. El archivo lleva el
   hash en el nombre y no se sobrescribe: deshacer recupera el anterior. Mover una mesa de
   trabajo no invalida nada; un token solo invalida a quien lo usa.
4. **Actualizar es una acción del usuario**: un comando deshacible por gráfico, con traza
   (`journal/derivados.jsonl`: de, a, revisión, imagen publicada que se conserva).
5. **Lo publicado no se rompe.** Una imagen con ID conserva su ID hasta subir la nueva. Si
   depende de un recorte o de `SliceCenter`, toda la imagen espera, porque esas medidas solo
   encajan con el archivo publicado.
6. **Estados = escenarios de la Fase 2** aplicados al gráfico; un estado guarda diferencias.
7. **Booleanas no destructivas** (`i_overlay`) y pinceladas como trazos: todo se puede
   volver a editar.
8. **SVG por subconjunto declarado**: lo que no cabe se informa como pérdida. Sin scripts,
   sin referencias externas y con límites de capas y profundidad.
9. **Dependencias nuevas**, todas MIT u Apache-2.0: `vello_cpu`, `kurbo`, `skrifa`,
   `i_overlay`, `xml`, `image` (ya presente). Fuente de respaldo: Ubuntu de `epaint_default_fonts`.

## Límites conocidos

- Texto sin kerning ni composición compleja (árabe, índicas). Si falta una fuente en
  el equipo se usa Ubuntu y el hash cambia.
- Degradados de dos colores. Un gráfico no puede incluir la salida de otro.
- Actualizar usos dibuja en el hilo de la interfaz.
- Extrusión, relieve y composición 3D (§6) quedan para la Fase 4, con su visor.
- FPS y memoria reales se miden en Studio; aquí solo peso y memoria de textura estimados.
- No probado en Roblox Studio real.
