# Plan hacia el objetivo: Figma y Framer, Blender y las apps craft

Fecha: 2026-12-09. Objetivo del usuario: «editar interfaz como Figma y Framer, hacer renders como en Blender y hacerlo todo completo como en las apps craft y sus repositorios».

## De dónde se reutiliza

Las apps craft son de `github.com/storytold`. Todas están escritas en Rust y llevan licencia Apache 2.0; las copias guardadas en Dashbytics indican también MIT. **figcraft y vectorcraft usan egui**, igual que Creativity: su código se puede reutilizar casi tal cual, sin traducirlo. Lo que se incorpore lleva su atribución en `THIRD-PARTY-NOTICES.md` y el commit de origen.

| Repositorio | Qué aporta a Creativity | Tamaño en GitHub (con historial) |
|---|---|---|
| figcraft | Diseño de interfaces y prototipos: motor, lienzo egui, disposición, texto, operaciones booleanas, SVG, PDF, colaboración | 60 MB |
| materialcraft | Editor de materiales por nodos, como los nodos de sombreado de Blender | 60 MB |
| craft-libs | Bibliotecas compartidas por las apps craft | 139 MB |
| vectorcraft | Vectores: pluma completa, booleanas robustas, calco de imágenes, efectos, pinceles, PDF, EPS y SVG | 1,1 GB |
| photocraft y lightcraft | Retoque y revelado de fotos: curvas, niveles, HSL, LUT, máscaras | 243 MB y 96 MB |
| filmcraft, effectcraft, anicraft, deckcraft | Montaje de vídeo, composición y gráficos en movimiento, animación 2D, transiciones | 56, 58, 18 y 17 MB |
| designcraft, texturecraft, soundcraft | Maquetación de páginas, pintura de texturas 3D, sonido | 57, 36 y 14 MB |

En Dashbytics (`third_party/storytold`) solo hay archivos sueltos de algunos de ellos. Para reutilizar de verdad hacen falta los repositorios completos. Basta con una clonación superficial (solo la última versión), mucho más pequeña que lo que indica la tabla.

## Dónde está Creativity hoy

| Área | Ya tiene | Le falta para estar a la altura |
|---|---|---|
| **Interfaz (Figma y Framer)** | Lienzo con tiradores, imán y zoom; componentes con variantes y propiedades expuestas; variables con modos; ensayo de tamaños de pantalla; importación de Figma; código Luau; varios objetos con valores mixtos; **(bloque 1, 9-12-2026)** todas las pantallas lado a lado, selección por recuadro y varios objetos, alinear y distribuir, guías inteligentes con espaciado igual, medidas con Alt, disposición automática con espaciado y márgenes arrastrables, exportar la selección a PNG, SVG y PDF; **(bloque 2, 9-12-2026)** prototipos: clic, puntero, tecla y tiempo; ir a, volver, abrir y cerrar encima, mostrar u ocultar; fundido, deslizar, empujar y animación inteligente con curvas de Roblox; modo presentación; exportación a un LocalScript con TweenService | Prototipos: conectores dibujados sobre el lienzo y estados que se superponen al pasar el ratón (hoy son interacciones del inspector); panel de recursos; comentarios; reglas fijas en los bordes del lienzo |
| **Gráficos vectoriales** | Rectángulo, elipse, pluma, texto, marco; trazados editables; booleanas; degradados y sombras en el modelo | Booleanas robustas (pathops de vectorcraft); edición completa de nodos con la pluma; texto sobre trazado; calco de imágenes; pinceles; importar y exportar PDF y EPS |
| **Render (Blender)** | Trazador de rayos por CPU (`crates/native`): materiales PBR, luces de área, sombras suaves, iluminación global, acumulación progresiva y eliminación de ruido; botón «Renderizar escena» en Efectos; vista 3D rasterizada con sombras | Vista renderizada dentro de la ventana 3D (progresiva mientras editas); iluminación por imagen de entorno (HDRI); profundidad de campo y desenfoque de movimiento; pasadas de render (profundidad, normales, color base); gestión de color con curva fílmica; **materiales por nodos** (materialcraft); renderizar animaciones a vídeo; ajustes de cámara física; aceleración por tarjeta gráfica (wgpu) |
| **Vídeo y animación** | Línea de tiempo con reloj compartido, pistas, mezcla de audio, exportación; animación de huesos con capas, IK y redireccionamiento | Herramientas de montaje de filmcraft (deslizar, rodar, ondular) si faltan; efectos y transiciones de effectcraft y deckcraft; animación 2D por fotogramas (anicraft) |
| **Fotos** | Capas de textura PBR | Ajustes de imagen no destructivos de photocraft y lightcraft |

## Orden de trabajo propuesto

Cada bloque termina igual: pruebas de ventana con el arnés, registro de auditoría, commit local y MSI.

1. **Interfaz como Figma (con figcraft). Hecho el 9-12-2026**, ver el registro de auditoría (D-17 a D-21). Lienzo infinito con varias pantallas, selección por recuadro, alinear y distribuir, guías y medidas, disposición automática editable sobre el lienzo, exportar a PNG, SVG y PDF.
2. **Prototipos como Framer. Hecho el 9-12-2026**, ver el registro de auditoría (D-22 a D-24). Conexiones entre pantallas, disparadores (clic, pasar el ratón, al aparecer), transiciones con animación inteligente, modo presentación dentro de la app. Se traduce a Luau con TweenService para que funcione en Roblox.
3. **Render como Blender. Hecho el 9-12-2026** (D-25 a D-30): cielo e HDRI, profundidad de campo, exposición y curva fílmica, pasadas de color, normales y profundidad; vista «Render» progresiva dentro de la ventana 3D; animaciones renderizadas a vídeo (MP4, MOV, WebM, GIF) o a una serie de PNG; materiales por nodos que se hornean en el SurfaceAppearance de las mallas. **Queda para más adelante:** desenfoque de movimiento y la aceleración por tarjeta gráfica (bloque 6).
4. **Vectores completos. Hecho el 9 y el 10-12-2026** (D-31 a D-35): calco de imágenes, contornear trazo y desplazar trazado; importar y exportar EPS (intérprete de PostScript de craft-libs, sin su salida a PDF); pinceles artísticos de vectorcraft (caligráficos, de arte, de dispersión y de motivo). Ya existían la pluma, la edición de puntos, el texto sobre trazado, el pincel y las booleanas con i_overlay. **Descartado por decisión del usuario:** importar PDF.
5. **Fotos, vídeo y movimiento. Hecho el 10-12-2026** (D-36 a D-41): revelado de fotos (exposición, balance de blancos, altas luces y sombras, niveles con modo automático, intensidad y viñeta); curva de tonos, mezclador de color por bandas y LUT `.cube` (de craft-develop); deslizar contenido, deslizar entre vecinos y mover el corte en la línea de tiempo (de filmcraft); seis transiciones más (de deckcraft); zonas y máscaras pintadas para las capas de ajuste; desenfoques de movimiento, acercamiento y giro, resplandor y distorsiones (de effectcraft). **Queda para después:** asas sobre el lienzo para la zona del ajuste y fotogramas clave con expresiones.
6. **Aceleración por tarjeta gráfica.** Vista 3D y render con wgpu, para escenas grandes.

## Lo que necesita al usuario

- **Permiso para descargar** los repositorios. Primero figcraft, materialcraft y craft-libs (bloques 1 a 3); vectorcraft y los demás cuando lleguen sus bloques. Se clonan en `third_party/storytold/` dentro de Creativity, en su propia carpeta, y no se ejecuta nada de ellos sin leerlo antes.
- Las pruebas reales en Studio y en el equipo de 8 GB siguen pendientes, como dice el registro de auditoría.
