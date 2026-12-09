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
