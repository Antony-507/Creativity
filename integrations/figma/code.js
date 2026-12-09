// Exporta la selección como el JSON que importa Creativity. Sin red.
//
// El JSON se arma aquí mismo a partir de las propiedades de la API de
// complementos (con la forma de la API REST de Figma), así funciona igual en
// la aplicación de escritorio, en el navegador y en las pruebas automáticas.

const FLAT = ["VECTOR", "LINE", "STAR", "POLYGON", "BOOLEAN_OPERATION"];
// Límites de la importación en Creativity.
const MAX_NODES = 5000;

function needsPicture(n) {
  if (FLAT.includes(n.type)) return true;
  return Array.isArray(n.fills) && n.fills.some((f) => f.type === "IMAGE" && f.visible !== false);
}

// Un nodo con relleno e hijos se exporta sin ellos: los hijos van aparte.
async function picture(n) {
  const opts = { format: "PNG", constraint: { type: "SCALE", value: 2 } };
  if (!("children" in n)) return n.exportAsync(opts);
  const copy = n.clone();
  try {
    for (const c of [...copy.children]) c.visible = false;
    return await copy.exportAsync(opts);
  } finally {
    copy.remove();
  }
}

const mixed = (v) => typeof figma !== "undefined" && v === figma.mixed;

function paints(list) {
  if (!Array.isArray(list)) return [];
  return list.map((p) => {
    const out = { type: p.type, visible: p.visible !== false, opacity: p.opacity === undefined ? 1 : p.opacity };
    if (p.color) out.color = { r: p.color.r, g: p.color.g, b: p.color.b, a: 1 };
    if (p.gradientStops) out.gradientStops = p.gradientStops.map((s) => ({ position: s.position, color: s.color }));
    return out;
  });
}

// La API de complementos usa MIN/MAX/STRETCH; la REST, LEFT/RIGHT/LEFT_RIGHT.
const H = { MIN: "LEFT", MAX: "RIGHT", CENTER: "CENTER", STRETCH: "LEFT_RIGHT", SCALE: "SCALE" };
const V = { MIN: "TOP", MAX: "BOTTOM", CENTER: "CENTER", STRETCH: "TOP_BOTTOM", SCALE: "SCALE" };

function copy(n, out, keys) {
  for (const k of keys) {
    if (k in n && n[k] !== undefined && !mixed(n[k])) out[k] = n[k];
  }
}

async function serialize(n, count) {
  if (++count.n > MAX_NODES) throw new Error(`La selección supera ${MAX_NODES} objetos; expórtala por partes.`);
  const j = { id: n.id, name: n.name, type: n.type, visible: n.visible !== false };
  copy(n, j, ["opacity", "rotation", "clipsContent", "isMask", "strokeAlign"]);
  if (n.absoluteBoundingBox) {
    const b = n.absoluteBoundingBox;
    j.absoluteBoundingBox = { x: b.x, y: b.y, width: b.width, height: b.height };
  }
  if (n.constraints) j.constraints = { horizontal: H[n.constraints.horizontal], vertical: V[n.constraints.vertical] };

  if (n.type === "TEXT") {
    // Un texto con varios estilos se exporta con el del primer tramo.
    const seg = n.getStyledTextSegments(["fills", "fontSize", "fontWeight", "fontName"]);
    const first = seg[0] || {};
    j.fills = paints(mixed(n.fills) ? first.fills : n.fills);
    j.characters = n.characters;
    j.style = {
      fontFamily: (mixed(n.fontName) ? first.fontName : n.fontName || {}).family,
      fontSize: mixed(n.fontSize) ? first.fontSize : n.fontSize,
      fontWeight: mixed(n.fontWeight) ? first.fontWeight : n.fontWeight,
      textAlignHorizontal: n.textAlignHorizontal,
      textAlignVertical: n.textAlignVertical,
      textAutoResize: n.textAutoResize,
    };
    if (seg.length > 1) j.characterStyleOverrides = seg.map((_, i) => i);
  } else if ("fills" in n) {
    j.fills = paints(mixed(n.fills) ? [] : n.fills);
  }
  if ("strokes" in n) {
    j.strokes = paints(n.strokes);
    j.strokeWeight = mixed(n.strokeWeight)
      ? Math.max(n.strokeTopWeight || 0, n.strokeRightWeight || 0, n.strokeBottomWeight || 0, n.strokeLeftWeight || 0)
      : n.strokeWeight || 0;
  }
  if ("cornerRadius" in n) {
    if (mixed(n.cornerRadius)) j.rectangleCornerRadii = [n.topLeftRadius, n.topRightRadius, n.bottomRightRadius, n.bottomLeftRadius];
    else j.cornerRadius = n.cornerRadius;
  }
  if ("effects" in n) j.effects = n.effects.map((e) => ({ type: e.type, visible: e.visible !== false }));
  copy(n, j, [
    "layoutMode", "primaryAxisAlignItems", "counterAxisAlignItems", "itemSpacing", "layoutWrap",
    "paddingTop", "paddingBottom", "paddingLeft", "paddingRight",
    "layoutPositioning", "layoutAlign", "layoutGrow", "layoutSizingHorizontal", "layoutSizingVertical",
  ]);
  if (n.type === "INSTANCE") {
    const main = await n.getMainComponentAsync();
    if (main) j.componentId = main.id;
  }
  if ("children" in n) {
    j.children = [];
    for (const c of n.children) j.children.push(await serialize(c, count));
  }
  return j;
}

async function exportSelection(sel) {
  const nodes = [];
  const images = {};
  const count = { n: 0 };
  for (const root of sel) {
    nodes.push(await serialize(root, count));
    const all = [root, ...("findAll" in root ? root.findAll(needsPicture) : [])];
    for (const n of all) {
      if (!needsPicture(n)) continue;
      try {
        images[n.id] = figma.base64Encode(await picture(n));
      } catch (e) {
        // Los nodos dentro de una instancia no se pueden clonar: van tal cual.
        images[n.id] = figma.base64Encode(await n.exportAsync({ format: "PNG" }));
      }
    }
  }
  return { creativity_figma: 1, nodes, images };
}

// ---- interfaz del complemento -------------------------------------------------
if (typeof __html__ !== "undefined") {
  figma.showUI(__html__, { width: 320, height: 190, themeColors: true });
  figma.ui.onmessage = async (m) => {
    if (m !== "export") return;
    const sel = figma.currentPage.selection;
    if (sel.length === 0) {
      figma.ui.postMessage({ error: "Selecciona uno o varios marcos." });
      return;
    }
    try {
      const data = await exportSelection(sel);
      figma.ui.postMessage({ name: sel[0].name, json: JSON.stringify(data) });
    } catch (e) {
      figma.ui.postMessage({ error: String(e && e.message ? e.message : e) });
    }
  };
}
