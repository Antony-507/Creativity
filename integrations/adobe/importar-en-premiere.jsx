// Creativity → Adobe Premiere Pro (ExtendScript).
// Archivo > Scripts (o la extensión ExtendScript de VS Code): elige el .xml
// que generó `creativity-cli connect run premiere`. Premiere crea la secuencia
// con sus cortes, pistas, marcadores y enlaces a los medios.
(function () {
    if (typeof app === "undefined" || !app.project) {
        alert("Abre un proyecto de Premiere Pro antes de importar.");
        return;
    }
    var f = File.openDialog("XML de Creativity", "XML:*.xml");
    if (!f) return;
    var ok = app.project.importFiles([f.fsName], true, app.project.getInsertionBin(), false);
    alert(ok ? "Secuencia de Creativity importada." : "Premiere no pudo importar " + f.name);
})();
