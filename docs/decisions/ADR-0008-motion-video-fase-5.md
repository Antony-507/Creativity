# ADR-0008 — Motion y Video (Fase 5): secuencias, reloj, render y entrega a Roblox

**Estado:** aceptada · **Fecha:** 2026-12-03

## Decisiones

1. **Una secuencia es otro documento** (`DocumentKind::Video`): pistas, elementos, claves y
   marcadores son nodos con los mismos comandos, journal, recuperación y comprobaciones.
2. **Reloj racional.** El tiempo son ticks enteros (705 600 000 por segundo: exactos a 24, 25, 30,
   60 y 120 fps, en sus variantes NTSC y en 44,1 y 48 kHz). Los fps son una fracción. Cambiarlos no
   mueve nada: avisa de lo que cae entre fotogramas y «Ajustar a fotogramas» es otro paso.
3. **Marcadores del juego** en su tiempo, no en un fotograma. Solo se mueven al arrastrarlos, o con
   el elemento al que *siguen* cuando este se mueve, recorta o cambia de velocidad.
4. **FFmpeg como proceso externo**, sin enlazarlo ni incluirlo. Sin él se edita, pero no se leen
   vídeos ni se exporta, y la app lo dice.
5. **Los vídeos de fotogramas variables se convierten una vez** a constantes al importarlos; el
   original se queda. El sonido se decodifica una vez a PCM.
6. **Un solo dibujo.** Monitor, imagen suelta, exportación, atlas, CLI y MCP usan `Stage::frame`;
   gráficos, escenas y animaciones se dibujan con sus propios motores en su propio tiempo.
7. **Las copias ligeras son solo del monitor**: se exporta siempre con los originales.
8. **El sonido manda al reproducir**: la imagen va adonde dice el reloj del dispositivo (WASAPI, con
   `cpal`, Apache-2.0) y se salta fotogramas si no llega. El monitor dibuja en otro hilo; la ventana
   nunca espera.
9. **Arrastrar propone, soltar hace.** Durante el arrastre se enseña el resultado exacto sobre una
   copia; al soltar es un comando y un paso de deshacer. Lo que no se puede, no se enseña.
10. **Exportar es un trabajo cancelable.** Escribe en una carpeta temporal y cambia de nombre al
    terminar: cancelar o fallar no deja nada a medias ni toca el archivo anterior.
11. **Roblox.** El preset comprueba los límites publicados (5 min, 4096×2160, 3,75 GB). Creativity
    **no sube vídeos**: cuesta 2.000 Robux por subida y pide identidad verificada; se anota el id.
    La entrega es un `VideoFrame` con reproductor y marcadores, o un **atlas con metadatos** y un
    reproductor acotado (presupuesto de memoria de textura).
12. **OTIO** para otros editores, con la lista de lo que no viaja.

## Puerta del plan

«Pieza de prueba exportada con sincronía y cancelación correctas»: `crates/timeline/tests/phase5.rs`
crea las piezas con FFmpeg, las exporta y **vuelve a leer el archivo**: cada destello coincide con su
pitido (≤ 1 fotograma, ≤ 12 ms), sin deriva, con fuentes de 24, 25, 29,97 y 60 fps y de
fotogramas variables. Cancelar deja el destino como estaba. `vid_tests.rs` edita, reproduce, exporta y cancela desde la
ventana, con ratón y teclado.

## Límites conocidos

- Cambiar la velocidad cambia el tono, como en una cinta.
- Máscaras, croma y composición por nodos quedan para etapas posteriores (§7.2).
- El sonido no tiene fundido cruzado propio: se hace con las entradas y salidas graduales.
- Al repetir en bucle o editar mientras suena hay un corte breve de sonido.
- Vídeo o audio de referencia dentro del Animator (§7.3, opcional): no está. Se ponen la animación
  y la referencia en una secuencia.
- Sin comprobar en Studio real: `VideoFrame` con un vídeo publicado y el atlas en un juego.
