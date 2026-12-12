# Código de terceros adaptado en Creativity

Las dependencias de Cargo llevan su licencia en su propio paquete (ver `Cargo.lock`). Este archivo recoge el código fuente de otros proyectos que se ha **adaptado dentro de Creativity**, con su origen exacto.

## FigCraft

- Origen: https://github.com/storytold/figcraft, commit `04a473eb1513a7af5266848daed6f28181162175`.
- Copyright (c) 2026 ArtCraft Team and the FigCraft contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/ui-editor/src/arrange.rs` | `crates/engine/src/canvas/snap.rs` | Imán con guías inteligentes: bordes y centros de los objetos vecinos y del contenedor, espaciado igual con sus distancias, imán de un punto al redimensionar. |
| `crates/ui-editor/src/autolayout.rs` | `crates/engine/src/cmd/structure.rs` (`layout.add`) | Disposición automática: dirección deducida del reparto, espaciado como media de los huecos, márgenes según la posición del contenido, contenedor nuevo que se ajusta a lo que contiene. |

Se adaptó a los rectángulos y propiedades de interfaz de Roblox (UDim2, UIListLayout, UIPadding y AutomaticSize). Alinear, distribuir, medir, la selección por recuadro, la exportación a PDF y la vista de varias pantallas se escribieron para Creativity.

```
MIT License

Copyright (c) 2026 ArtCraft Team and the FigCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## craft-libs (EPS y revelado)

- Origen: https://github.com/storytold/craft-libs, commit `4844c8b633ae6627ce387f26ab9c925c1c7ad17d`.
- Copyright (c) 2026 ArtCraft Team and the craft-libs contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/eps/src/container/` | `crates/eps/src/` (craft-eps) | El contenedor EPS: cabecera binaria DOS, comentarios DSC y cajas, vista previa EPSI, ASCII85, flujos de Illustrator. Sin la función opcional `paths` ni sus pruebas con proptest. |
| `crates/eps/src/read/` | `crates/ps/src/read/` (craft-ps) | El intérprete de PostScript: lenguaje, trazados, pintura, recortes, colores (también Separation, DeviceN e Indexed), imágenes con sus filtros, sombreados, motivos y fuentes Type 1, Type 3, Type 42 y CFF. **Su salida a PDF (`pdf.rs`) no se copió**: `read/out.rs` es nuevo y guarda lo pintado como formas. |
| `crates/eps/src/write.rs` | `crates/ps/src/write.rs` (craft-ps) | Primitivas para escribir PostScript (números, cadenas, trazados, imágenes). La compresión usa miniz_oxide en lugar de flate2. |
| `crates/graphics/src/develop.rs` | `crates/develop/src/curve.rs`, `colorops.rs`, `lut.rs` (craft-develop, el núcleo de LightCraft y PhotoCraft) | La curva de tonos por zonas (sombras, oscuros, claros y luces, siempre creciente), el mezclador de color de ocho bandas en OkLCh y la lectura y consulta trilineal de LUT `.cube` 3D. Con números sueltos en lugar de su modelo de ajustes y las matrices OkLab de sRGB lineal en lugar de craft-color-transform. |

La conversión a capas de Creativity (`crates/graphics/src/eps.rs`) y la exportación de mesas a EPS se escribieron para Creativity.

```
MIT License

Copyright (c) 2026 ArtCraft Team and the craft-libs contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## VectorCraft (pinceles)

- Origen: https://github.com/storytold/vectorcraft, commit `f67be4cdf6a581e10159fd9bfc92282750e2544b`.
- Copyright (c) 2026 ArtCraft Team and the VectorCraft contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/graphics/src/brush/track.rs` | `crates/brush/src/track.rs` | Recorrido de un trazado por longitud de arco, con tangentes suaves y esquinas; números pseudoaleatorios con semilla del trazado. Con kurbo en lugar de craft-geom. |
| `crates/graphics/src/brush/mod.rs` | `crates/brush/src/calli.rs`, `warp.rs`, `defaults.rs` | La plumilla elíptica que barre el trazado, el reparto a lo largo del trazado con guías, la colocación de copias dispersas y los dibujos de la biblioteca (gota afilada, carboncillo, flecha, hojas, confeti, cadena, puntadas, rombos). Con arte de (trazado, color) en lugar de sus tipos de documento; los pinceles de cerdas, la presión del lápiz y las esquinas de los motivos no se adaptaron. |

```
MIT License

Copyright (c) 2026 ArtCraft Team and the VectorCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## FilmCraft (montaje)

- Origen: https://github.com/storytold/filmcraft, commit `524efb6ee39c6a273174c0674583f6ec81e73789`.
- Copyright (c) 2026 ArtCraft Team and the FilmCraft contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/timeline/src/ops.rs` (`slip`, `slide`, `roll`) | `crates/edit/src/lib.rs` (`slip`, `slide`, `roll`, `roll_limit`) | Deslizar el contenido, deslizar entre vecinos y mover el corte, con sus límites: cada elemento conserva al menos un fotograma y no pasa del original. Sobre los elementos de Creativity, con los enlazados moviéndose juntos; sin clips invertidos ni congelados.|

```
MIT License

Copyright (c) 2026 ArtCraft Team and the FilmCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## DeckCraft (transiciones)

- Origen: https://github.com/storytold/deckcraft, commit `a198beff6d156595e8757d8276d3ef161e54f19a`.
- Copyright (c) 2026 ArtCraft Team and the DeckCraft contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/timeline/src/stage.rs` (barridos y empujes verticales, apertura desde el centro, acercamiento) | `crates/anim/src/transition_fx.rs` (`wipe`, `push`, `split`, `zoom`) | La idea y la curva de cada transición, dibujadas como máscara, desplazamiento o escala de cada elemento en lugar de sus capas de diapositiva. |

```
MIT License

Copyright (c) 2026 ArtCraft Team and the DeckCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## EffectCraft (efectos)

- Origen: https://github.com/storytold/effectcraft, commit `92b60146a0c2fc2cf2110975a1e831242121f78f`.
- Copyright (c) 2026 ArtCraft Team and the EffectCraft contributors.
- Licencia: MIT o Apache 2.0, a elección. Se usa bajo la licencia MIT, cuyo texto se reproduce abajo.

| En Creativity | Adaptado de | Qué se adaptó |
|---|---|---|
| `crates/graphics/src/effects.rs` (`box_radii`, `gaussian`, `directional_blur`, `radial_blur`) | `crates/raster/src/blur.rs` (`box_radii`, `box_h_into`, `directional_blur`, `radial_blur`, `radial_blur_zoom_scale`) | Las cajas que imitan un desenfoque gaussiano, el desenfoque de movimiento y los de acercamiento y giro, sobre píxeles premultiplicados con transparencia fuera y en hilos propios. |
| `crates/graphics/src/effects.rs` (`remap`, `twirl`, `bulge`, `ripple`, `wave`) | `crates/effects/src/distort.rs` (`remap`, `twirl`, `bulge`, `ripple`, `wave_warp`) | Las deformaciones por muestreo inverso, con un solo radio y sin las opciones de calidad ni de bordes fijos. |
| `crates/graphics/src/effects.rs` (`glow`), `crates/graphics/src/render.rs` (`glow_sigma`) | `crates/effects/src/misc.rs` (`glow`, `glow_sigma`) | La pasada de lo brillante con umbral, el desenfoque de σ = 0,384 × radio y la suma por encima; sin los modos de color A y B ni el mapa arbitrario. |
| `crates/timeline/src/expr.rs` (`hash64`, `noise1`, `wiggle`) | `crates/expr/src/noise.rs` (`hash64`, `mix`, `unit`, `noise1`, `wiggle`) y el significado de `wiggle`, `linear` y `ease` de `crates/expr/src/prelude.js` | El ruido suave determinista y la suma de octavas del temblor. El lenguaje de fórmulas es propio de Creativity: no usa el motor de JavaScript de EffectCraft. |

```
MIT License

Copyright (c) 2026 ArtCraft Team and the EffectCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
