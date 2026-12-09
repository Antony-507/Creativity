# ADR-0006 — Animator nativo de la Fase 5A: clips, horneado y entrega a Studio

**Estado:** aceptada · **Fecha:** 2026-12-03

## Decisiones

1. **Un clip es un `Document` más** (`DocumentKind::Animation`) ligado a una escena y a un
   modelo con `Motor6D`. Guarda pistas por unión y claves con `CFrame`; los huesos no se
   duplican: salen del `RigDocument` de la Fase 4.
2. **Huella del rig.** El clip recuerda la estructura con la que se hizo. Si el rig cambia,
   se puede ver y editar, pero no exportar ni enviar hasta *aceptar el rig como está ahora*
   (por identidad de unión y, si no, por nombre de pieza). Si falta una unión animada, se niega.
3. **Cinemática directa** con la fórmula del ADR-0005. Un clip escribe `Transform` de cada
   unión; `C0` y `C1` no se tocan.
4. **Se entrega `KeyframeSequence`**, editable en Studio. Viajan tal cual *Linear* y
   *Constant*; cúbica, rebote, elástica y Bézier se hornean, con una clave por fotograma y
   más (hasta 1/8) donde no baste. No se confía en que las curvas de Roblox coincidan.
5. **Tolerancia medida**: 0,01 studs y 0,5° por pieza, comparando el clip con lo que se
   exporta. Lo que no cabe se lista por pieza antes de enviar.
6. **Comparar diez instantes en Studio** (la puerta de la fase): el plugin clona el rig sin
   scripts, aplica la secuencia con un id temporal de `AnimationClipProvider`, mide cada
   pieza y devuelve las diferencias. El rig original no se toca. La vista previa en vivo usa
   el mismo clon.
7. **Publicar sigue siendo manual.** El plugin instala la secuencia en
   `ServerStorage/CreativityAnimations` y solo sustituye lo que creó este proyecto. El
   `AnimationId` se pega en Creativity, que avisa si el clip cambió después.
8. **Modelo, cámara y objetos** no caben en la animación de un personaje: van a un
   `ModuleScript` de datos aparte, `*.controlador.luau`, que aplica tu código. Los
   marcadores van como `KeyframeMarker`.
9. **Solo datos entre Creativity y el plugin.** Se validan en los dos lados (números finitos,
   nombres, límites de claves y de duración: 600 s como máximo).
10. **MCP**: `animation_inspect` y `animation_sample` solo leen; `animation_apply` valida
    rig, fotogramas y duración, y devuelve el inverso; `animation_bake` escribe en `exports/`.
11. **Avatares con `AnimationConstraint`**: el plugin los lee igual que `Motor6D`.
12. **Sin dependencias nuevas.**

## Fuera de esta fase

IK, mallas con hueso, retargeting, capas y varios rigs (5B); vídeo de referencia (Fase 5).

## Cómo cerrar la puerta en Studio real

1. Instala `dist\CreativityBridge.rbxmx` (el plugin anterior no conoce animaciones) y
   reinicia Studio.
2. Pon en el place un rig R15, selecciónalo y pulsa *Enviar rig seleccionado* en el plugin.
   En Creativity, panel *Animación → Rigs enviados desde Studio → Importar*, y crea el clip
   sobre ese modelo.
3. Anima sin conexión si quieres. Con Studio conectado y el rig elegido, pulsa *Comparar*: la tabla debe dar
   diez instantes dentro de tolerancia.

## Sin comprobar en Studio real

- Que el `Animator` reproduzca el id temporal en modo edición, y cuánto tarda en aplicarse.
- La lectura de avatares con `AnimationConstraint`.
- Si Studio reduce claves al publicar una secuencia horneada.
