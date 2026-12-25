// ES3-compatible Photoshop detection script (CS6 through CC 2026+)
// Placeholders replaced by Rust before execution:
//   __RESULT_PATH__

(function () {
    function esc(s) {
        var str = String(s === undefined || s === null ? "" : s);
        return str
            .replace(/\\/g, "\\\\")
            .replace(/"/g, '\\"')
            .replace(/\r/g, "\\r")
            .replace(/\n/g, "\\n")
            .replace(/\t/g, "\\t");
    }

    function writeResult(jsonStr) {
        try {
            var rf = new File("__RESULT_PATH__");
            rf.encoding = "UTF-8";
            if (rf.open("w")) {
                rf.write(jsonStr);
                rf.close();
            }
        } catch (e) {}
        return jsonStr;
    }

    try {
        var ver = esc(app.version);
        var appName = esc(app.name);
        if (app.documents.length === 0) {
            return writeResult(
                '{"ok":true,"running":true,"version":"' + ver + '","appName":"' + appName + '","hasDocument":false}'
            );
        }

        var origUnits = app.preferences.rulerUnits;
        var doc = app.activeDocument;
        var w = 0;
        var h = 0;
        try {
            app.preferences.rulerUnits = Units.PIXELS;
            w = Math.round(doc.width.as("px"));
            h = Math.round(doc.height.as("px"));
        } finally {
            app.preferences.rulerUnits = origUnits;
        }

        var isSaved = false;
        try {
            var full = doc.fullName;
            if (full) {
                isSaved = true;
            }
        } catch (eSaved) {
            isSaved = false;
        }

        var modeStr = esc(doc.mode);
        var bitsStr = esc(doc.bitsPerChannel);
        var docName = esc(doc.name);

        return writeResult(
            '{"ok":true,"running":true,"version":"' + ver +
            '","appName":"' + appName +
            '","hasDocument":true,"docName":"' + docName +
            '","width":' + w +
            ',"height":' + h +
            ',"colorMode":"' + modeStr +
            '","bitDepth":"' + bitsStr +
            '","isSaved":' + (isSaved ? "true" : "false") + '}'
        );
    } catch (err) {
        return writeResult(
            '{"ok":false,"code":"SCRIPT_ERROR","error":"' + esc(err.message) + '"}'
        );
    }
})();
