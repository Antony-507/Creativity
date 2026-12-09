# ADR-0005 — Pipeline 3D de la Fase 4: escenas, visor y envío de mallas

**Estado:** aceptada · **Fecha:** 2026-12-02

## Decisiones

1. **Una escena es un `Document` más** (`DocumentKind::Scene`, esquema 4) con clases de
   Roblox: `Model`, `Part`, `MeshPart`, `SurfaceAppearance`, `Attachment`, `WeldConstraint`,
   `Motor6D`, más `Render` (cámara), que nunca se envía. Los `CFrame` son relativos al padre
   y se pasan a espacio del mundo al enviar.
2. **Visor por software, en varios hilos.** El visor, los iconos, las miniaturas y la
   terminal comparten el mismo código: lo que se ve es lo que se exporta, y se comprueba sin
   GPU. Frente a wgpu se pierde rendimiento en escenas grandes; mientras algo se mueve, el
   visor baja de resolución. Si un proyecto real lo satura, wgpu entra detrás de
   `render::render` sin cambiar el resto.
3. **Importar es reversible y en tres vías.** Cada nodo importado recuerda su clave y sus
   valores base (`Origin`). Al reimportar se aplica lo nuevo del archivo y se conserva lo
   editado aquí, los sockets y las uniones. Se guarda el nombre del archivo, no su ruta.
4. **Contrato de asset** (pivote, triángulos, piezas, texturas, memoria, tamaño, colisión,
   sockets). Se comprueba antes de importar: los errores nuevos se muestran, y la terminal y
   MCP se niegan a importar. Cada aviso lleva a su pieza y a sus caras.
5. **Variantes = instancias de componente con perfil** (Móvil 35 % y 512 px, Estándar 65 % y
   1024 px, Alta). La malla y las texturas reducidas se derivan por hash; lo editado en una
   variante se conserva.
6. **Los volúmenes siguen a su vector** (`meta.graphic`) y las imágenes de la interfaz
   siguen a su cámara. Orden de actualización: volúmenes, gráficos, cámaras. Siempre a
   petición, con traza y deshacer.
7. **Un solo lote a Studio** con la interfaz y las escenas (`studio::gather`), en la app, la
   terminal y MCP. Con dos lotes el planificador borraría lo del otro.
8. **`MeshId` no se puede escribir** en Studio. El plugin crea la pieza con
   `AssetService:CreateMeshPartAsync` antes del lote y la cambia con `MeshPart:ApplyMesh`.
   Open Cloud sube `Model`, no `Mesh`: los MeshId se leen después con el plugin. Creativity
   no usa una pieza sustituta: lo que no está publicado se omite y se dice.
9. **`RigDocument` se deriva** de los `Motor6D` (`Part1 = Part0 · C0 · Transform · C1⁻¹`) con
   una huella de estructura. Lo usará la Fase 5A.
10. **FBX y .blend solo a través de Blender**, sin ejecutar scripts del archivo
    (`--disable-autoexec`) y con límite de 5 minutos.
11. **MCP importa solo desde `inbox/`** del proyecto y exporta solo a `exports/`.
12. **Dependencias nuevas**, todas MIT o Apache-2.0: `glam`, `gltf`, `meshopt`, `earcutr`,
    `base64`.

## Importación a mano (fallback)

Cuando no hay API key, o Open Cloud rechaza el modelo:

1. Panel *Escenas* → *Guardar para importar a mano* (o `creativity-cli scene meshes`).
   Escribe `exports/<escena>-mallas.glb`; cada malla se llama `cr_<hash>`.
2. En Studio: *Importador 3D* → ese archivo. No cambies los nombres.
3. Selecciona lo importado y pulsa *Vincular mallas seleccionadas* en el plugin.
4. Creativity recibe los MeshId, los guarda en el catálogo por contenido y el siguiente
   *Enviar* crea las piezas. Lo importado a mano se puede borrar.
5. Si tampoco hay plugin: `creativity-cli scene export <proyecto> <escena> --out x.glb`.

## Diferencias visuales conocidas con Studio

- Iluminación: Studio usa la de `Lighting`; aquí hay una luz y un cielo neutro.
- Materiales de Roblox sin textura propia (madera, ladrillo…) se ven lisos aquí.
- Metal y rugosidad sin textura se aproximan con `Color` y `Material`.
- `RenderFidelity` automático simplifica al alejarse; aquí se ve el detalle completo.

La lista que corresponde a cada modelo está en *Propiedades → Se verá distinto en Studio*.

## Límites conocidos

- No probado en Roblox Studio real: `CreateMeshPartAsync`, `ApplyMesh`, el registro de
  deshacer de esas llamadas y la subida de modelos se prueban con un Studio simulado.
- Blender no está instalado en el equipo de desarrollo: la conversión y el complemento solo
  están comprobados en su sintaxis y en sus errores.
- Se informan como pérdida: huesos, animación, emisivo, oclusión, color por vértice y
  texturas que no sean PNG o JPEG.
- Edición de vértices y pintura quedan para la Fase 6; el animador, para la 5A.
