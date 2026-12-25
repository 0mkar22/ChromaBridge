// ES3-compatible Active Canvas Proxy Exporter (Photoshop CS6 through CC 2026+)
// Placeholders replaced by Rust:
//   __PROXY_PATH__
//   __RESULT_PATH__
//   __MAX_EDGE__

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

    if (app.documents.length === 0) {
        return writeResult(
            '{"ok":false,"code":"NO_DOCUMENT","error":"No active document is open in Photoshop. Open an image in Photoshop or drag a file directly into ChromaBridge."}'
        );
    }

    var origDialogs = app.displayDialogs;
    var origUnits = app.preferences.rulerUnits;
    var origDoc = app.activeDocument;
    var dup = null;

    try {
        app.displayDialogs = DialogModes.NO;
        app.preferences.rulerUnits = Units.PIXELS;

        var modeStr = String(origDoc.mode);
        if (
            origDoc.mode === DocumentMode.BITMAP ||
            origDoc.mode === DocumentMode.INDEXEDCOLOR ||
            origDoc.mode === DocumentMode.MULTICHANNEL
        ) {
            return writeResult(
                '{"ok":false,"code":"UNSUPPORTED_MODE","error":"Active Photoshop document is in ' +
                esc(modeStr) +
                ' mode. Convert to RGB Color (Image > Mode > RGB Color) before grading."}'
            );
        }

        var origW = Math.round(origDoc.width.as("px"));
        var origH = Math.round(origDoc.height.as("px"));
        var bitsStr = String(origDoc.bitsPerChannel);
        var docName = String(origDoc.name);
        var isSaved = false;
        try {
            var fn = origDoc.fullName;
            if (fn) isSaved = true;
        } catch (eS) {
            isSaved = false;
        }

        // Duplicate merged layers into temporary document without touching original history
        dup = origDoc.duplicate("ChromaBridge_Proxy_Temp", true);
        try {
            dup.flatten();
        } catch (eFlat) {}

        // Safely step down 32-bit / 16-bit proxy to 8-bit for sRGB JPEG export
        if (dup.bitsPerChannel === BitsPerChannelType.THIRTYTWO) {
            dup.bitsPerChannel = BitsPerChannelType.SIXTEEN;
        }
        if (dup.bitsPerChannel !== BitsPerChannelType.EIGHT) {
            dup.bitsPerChannel = BitsPerChannelType.EIGHT;
        }

        if (dup.mode !== DocumentMode.RGB) {
            dup.changeMode(ChangeMode.RGB);
        }

        try {
            dup.convertProfile("sRGB IEC61966-2.1", Intent.RELATIVECOLORIMETRIC, true, false);
        } catch (eProf) {}

        var maxEdge = Number(__MAX_EDGE__);
        var w = dup.width.as("px");
        var h = dup.height.as("px");
        if (w > maxEdge || h > maxEdge) {
            if (w >= h) {
                dup.resizeImage(UnitValue(maxEdge, "px"), null, null, ResampleMethod.BICUBIC);
            } else {
                dup.resizeImage(null, UnitValue(maxEdge, "px"), null, ResampleMethod.BICUBIC);
            }
        }

        var outFile = new File("__PROXY_PATH__");
        var folder = outFile.parent;
        if (folder && !folder.exists) {
            folder.create();
        }
        if (outFile.exists) {
            outFile.remove();
        }

        var jpgOpts = new JPEGSaveOptions();
        jpgOpts.quality = 10;
        jpgOpts.embedColorProfile = true;
        jpgOpts.formatOptions = FormatOptions.STANDARDBASELINE;
        dup.saveAs(outFile, jpgOpts, true, Extension.LOWERCASE);

        dup.close(SaveOptions.DONOTSAVECHANGES);
        dup = null;
        app.activeDocument = origDoc;

        return writeResult(
            '{"ok":true,"docName":"' + esc(docName) +
            '","width":' + origW +
            ',"height":' + origH +
            ',"colorMode":"' + esc(modeStr) +
            '","bitDepth":"' + esc(bitsStr) +
            '","isSaved":' + (isSaved ? "true" : "false") +
            ',"proxyPath":"' + esc(outFile.fsName) +
            '","psVersion":"' + esc(app.version) + '"}'
        );
    } catch (err) {
        if (dup !== null) {
            try {
                dup.close(SaveOptions.DONOTSAVECHANGES);
            } catch (eClose) {}
        }
        try {
            app.activeDocument = origDoc;
        } catch (eAct) {}
        return writeResult(
            '{"ok":false,"code":"EXPORT_FAILED","error":"' + esc(err.message) + '"}'
        );
    } finally {
        app.preferences.rulerUnits = origUnits;
        app.displayDialogs = origDialogs;
    }
})();
