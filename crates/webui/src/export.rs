//! Document -> HTML/CSS and TSX.

use crate::markup::escape_text;
use crate::style::{self, Decls, MODIFIERS};
use crate::Report;
use creativity_core::NodeId;
use creativity_document::Document;
use creativity_ui_editor::luau::ident;
use std::collections::BTreeSet;
use std::fmt::Write;

pub(crate) struct Elem {
    pub id: NodeId,
    pub class: String,
    pub name: String,
    pub tag: &'static str,
    pub decls: Decls,
    pub text: Option<String>,
    pub modifiers: Vec<(String, NodeId)>,
    pub children: Vec<Elem>,
}

fn tag_for(class: &str) -> &'static str {
    match class {
        "TextButton" | "ImageButton" => "button",
        "TextLabel" => "span",
        _ => "div",
    }
}

fn build(doc: &Document, id: &NodeId, report: &mut Report) -> Option<Elem> {
    let n = doc.get(id)?;
    let decls = style::node_decls(doc, id, Some(report));
    let mut modifiers = Vec::new();
    let mut children = Vec::new();
    for c in &n.children {
        let cn = &doc.nodes[c];
        if MODIFIERS.contains(&cn.class.as_str()) {
            modifiers.push((cn.class.clone(), c.clone()));
        } else if matches!(cn.class.as_str(), "Frame" | "ScrollingFrame" | "TextLabel" | "TextButton" | "TextBox" | "ImageLabel" | "ImageButton") {
            children.extend(build(doc, c, report));
        } else {
            report.warnings.push(format!("«{}» ({}) no tiene equivalente web y no se exporta", cn.name, cn.class));
        }
    }
    Some(Elem { id: id.clone(), class: n.class.clone(), name: n.name.clone(), tag: tag_for(&n.class), decls, text: style::node_text(n), modifiers, children })
}

pub(crate) fn tree(doc: &Document) -> (Vec<Elem>, Report) {
    let mut report = Report::default();
    let screens = doc.roots.iter().filter_map(|r| build(doc, r, &mut report)).collect();
    (screens, report)
}

/// Fidelity of every property, without writing files.
pub fn fidelity(doc: &Document) -> Report {
    tree(doc).1
}

pub(crate) fn modifiers_attr(m: &[(String, NodeId)]) -> String {
    m.iter().map(|(c, id)| format!("{c}:{id}", id = id.as_str())).collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug)]
pub struct HtmlExport {
    pub html: String,
    pub css: String,
    pub report: Report,
}

/// `css_href` is the stylesheet path written into the HTML `<link>`.
pub fn export_html(doc: &Document, css_href: &str) -> HtmlExport {
    let (screens, report) = tree(doc);
    let mut html = String::new();
    let mut css = String::from("/* Generado por Creativity. Los selectores usan data-creativity-id para volver al documento. */\n");
    let _ = write!(
        html,
        "<!DOCTYPE html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<link rel=\"stylesheet\" href=\"{}\">\n</head>\n<body>\n",
        escape_text(&doc.name),
        escape_text(css_href)
    );
    fn walk(e: &Elem, depth: usize, html: &mut String, css: &mut String) {
        let pad = "  ".repeat(depth);
        let _ = write!(
            html,
            "{pad}<{tag} data-creativity-id=\"{id}\" data-creativity-class=\"{class}\" data-creativity-name=\"{name}\"",
            tag = e.tag,
            id = escape_text(e.id.as_str()),
            class = e.class,
            name = escape_text(&e.name)
        );
        if e.class == "ScreenGui" {
            html.push_str(" class=\"creativity-screen\"");
        }
        if !e.modifiers.is_empty() {
            let _ = write!(html, " data-creativity-modifiers=\"{}\"", escape_text(&modifiers_attr(&e.modifiers)));
        }
        html.push('>');
        if let Some(t) = &e.text {
            html.push_str(&escape_text(t));
        }
        if !e.children.is_empty() {
            html.push('\n');
            for c in &e.children {
                walk(c, depth + 1, html, css);
            }
            html.push_str(&pad);
        }
        let _ = writeln!(html, "</{}>", e.tag);
        let _ = writeln!(css, "\n/* {} ({}) */\n[data-creativity-id=\"{}\"] {{", e.name.replace("*/", "* /"), e.class, e.id.as_str());
        for (k, v) in &e.decls {
            let _ = writeln!(css, "  {k}: {v};");
        }
        css.push_str("}\n");
    }
    for s in &screens {
        walk(s, 1, &mut html, &mut css);
    }
    html.push_str("</body>\n</html>\n");
    HtmlExport { html, css, report }
}

#[derive(Clone, Debug)]
pub struct TsxScreen {
    pub id: NodeId,
    pub component: String,
    pub file_name: String,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct TsxExport {
    pub screens: Vec<TsxScreen>,
    pub report: Report,
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_ascii_lowercase().to_string() + c.as_str()).unwrap_or_default()
}

fn unique(base: String, used: &mut BTreeSet<String>) -> String {
    let mut name = base.clone();
    let mut i = 2;
    while !used.insert(name.clone()) {
        name = format!("{base}{i}");
        i += 1;
    }
    name
}

fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// One React component per screen (root), with typed props for texts and
/// button handlers.
pub fn export_tsx(doc: &Document) -> TsxExport {
    let (screens, report) = tree(doc);
    let mut used_components = BTreeSet::new();
    let mut out = Vec::new();
    for s in &screens {
        let component = unique(ident(&s.name), &mut used_components);
        let mut keys = BTreeSet::new();
        let mut texts = String::new();
        let mut handlers = String::new();
        let mut body = String::new();
        fn walk(e: &Elem, depth: usize, keys: &mut BTreeSet<String>, texts: &mut String, handlers: &mut String, body: &mut String) {
            let pad = "  ".repeat(depth);
            let key = (e.text.is_some() || e.tag == "button").then(|| unique(lower_first(&ident(&e.name)), keys));
            let _ = write!(body, "{pad}<{} data-creativity-id={} data-creativity-class={}", e.tag, js(e.id.as_str()), js(&e.class));
            if !e.modifiers.is_empty() {
                let _ = write!(body, " data-creativity-modifiers={}", js(&modifiers_attr(&e.modifiers)));
            }
            if e.tag == "button" {
                let k = key.as_deref().unwrap_or_default();
                let _ = writeln!(handlers, "    {k}?: () => void;");
                let _ = write!(body, " onClick={{props.onActivated?.{k}}}");
            }
            let style: Vec<String> = e.decls.iter().map(|(k, v)| format!("{}: {}", style::camel(k), js(v))).collect();
            let _ = write!(body, " style={{{{ {} }}}}", style.join(", "));
            if e.text.is_none() && e.children.is_empty() {
                body.push_str(" />\n");
                return;
            }
            body.push_str(">\n");
            if let Some(t) = &e.text {
                let k = key.as_deref().unwrap_or_default();
                let _ = writeln!(texts, "    {k}?: string;");
                let _ = writeln!(body, "{pad}  {{props.texts?.{k} ?? {}}}", js(t));
            }
            for c in &e.children {
                walk(c, depth + 1, keys, texts, handlers, body);
            }
            let _ = writeln!(body, "{pad}</{}>", e.tag);
        }
        walk(s, 2, &mut keys, &mut texts, &mut handlers, &mut body);
        let mut src = format!(
            "// Generado por Creativity a partir de «{}». data-creativity-id enlaza cada elemento con el documento.\n\nexport interface {component}Props {{\n",
            doc.name.replace('\n', " ")
        );
        if !texts.is_empty() {
            let _ = write!(src, "  /** Textos que sustituyen a los del diseño. */\n  texts?: {{\n{texts}  }};\n");
        }
        if !handlers.is_empty() {
            let _ = write!(src, "  /** Pulsaciones de los botones. */\n  onActivated?: {{\n{handlers}  }};\n");
        }
        let _ = write!(src, "}}\n\nexport function {component}(props: {component}Props) {{\n  return (\n{body}  );\n}}\n\nexport default {component};\n");
        out.push(TsxScreen { id: s.id.clone(), file_name: format!("{component}.tsx"), component, source: src });
    }
    TsxExport { screens: out, report }
}
