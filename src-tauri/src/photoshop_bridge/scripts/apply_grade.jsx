// ES3-compatible Non-Destructive Grade Applier (Photoshop CS6 through CC 2026+)
// Wraps applied 33x33x33 .cube Color Lookup layer (and optional/fallback native Adjustment Layers)
// inside a single LayerSet "ChromaBridge - <GradeName>" with group opacity linked to Intensity.
// Placeholders replaced by Rust:
//   __CUBE_PATH__
//   __RESULT_PATH__
//   __GRADE_NAME__
//   __INTENSITY_PCT__
//   __SHARPNESS_PCT__
//   __INCLUDE_NATIVE__
//   __FALLBACK_SHADOW_R__, __FALLBACK_SHADOW_G__, __FALLBACK_SHADOW_B__
//   __FALLBACK_MID_R__, __FALLBACK_MID_G__, __FALLBACK_MID_B__
//   __FALLBACK_HIGH_R__, __FALLBACK_HIGH_G__, __FALLBACK_HIGH_B__
//   __FALLBACK_CURVE_SHADOW__, __FALLBACK_CURVE_HIGH__
//   __FALLBACK_VIBRANCE__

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
            '{"ok":false,"code":"NO_DOCUMENT","error":"No active document is open in Photoshop."}'
        );
    }

    var doc = app.activeDocument;
    if (
        doc.mode === DocumentMode.BITMAP ||
        doc.mode === DocumentMode.INDEXEDCOLOR ||
        doc.mode === DocumentMode.MULTICHANNEL
    ) {
        return writeResult(
            '{"ok":false,"code":"UNSUPPORTED_MODE","error":"Cannot create adjustment layers in ' +
            esc(doc.mode) +
            ' mode. Convert document to RGB Color first."}'
        );
    }

    var origDialogs = app.displayDialogs;
    app.displayDialogs = DialogModes.NO;

    var state = {
        appliedMethod: "lut_3d",
        groupName: "ChromaBridge - __GRADE_NAME__",
        warnings: []
    };

    if (doc.mode !== DocumentMode.RGB) {
        state.warnings.push("Document is in " + String(doc.mode) + " mode; RGB sRGB is recommended for accurate 3D LUT rendering.");
    }
    if (doc.bitsPerChannel === BitsPerChannelType.THIRTYTWO) {
        state.warnings.push("Document is 32-bit HDR; 16-bit or 8-bit RGB is recommended for standard sRGB LUT response.");
    }

    function s2t(s) {
        return stringIDToTypeID(s);
    }
    function c2t(c) {
        return charIDToTypeID(c);
    }

    function createColorLookupWithCube(cubeFile, layerTitle) {
        if (!cubeFile.exists) {
            throw new Error("Generated .cube file not found at " + cubeFile.fsName);
        }

        // 1. Create empty Color Lookup Adjustment Layer
        var descMake = new ActionDescriptor();
        var refMake = new ActionReference();
        refMake.putClass(s2t("adjustmentLayer"));
        descMake.putReference(c2t("null"), refMake);

        var descLayer = new ActionDescriptor();
        descLayer.putClass(c2t("Type"), s2t("colorLookup"));
        descMake.putObject(c2t("Usng"), s2t("adjustmentLayer"), descLayer);
        executeAction(c2t("Mk  "), descMake, DialogModes.NO);

        doc.activeLayer.name = layerTitle;

        // 2. Read raw binary .cube contents & embed into LUT3DFileData so the PSD is self-contained
        cubeFile.encoding = "BINARY";
        if (!cubeFile.open("r")) {
            throw new Error("Unable to read .cube LUT file.");
        }
        var rawBytes = cubeFile.read();
        cubeFile.close();

        var descSet = new ActionDescriptor();
        var refSet = new ActionReference();
        refSet.putEnumerated(s2t("adjustmentLayer"), c2t("Ordn"), c2t("Trgt"));
        descSet.putReference(c2t("null"), refSet);

        var descLUT = new ActionDescriptor();
        descLUT.putEnumerated(s2t("lookupType"), s2t("colorLookupType"), s2t("threeDLUT"));
        descLUT.putString(c2t("Nm  "), cubeFile.name);
        descLUT.putString(s2t("LUT3DFileName"), cubeFile.fsName);
        descLUT.putData(s2t("LUT3DFileData"), rawBytes);
        descLUT.putEnumerated(s2t("LUTFormat"), s2t("LUTFormatType"), s2t("LUTFormatCUBE"));

        descSet.putObject(c2t("T   "), s2t("colorLookup"), descLUT);
        executeAction(c2t("setd"), descSet, DialogModes.NO);
    }

    function createCurvesAdjustment(layerTitle, shOut, hiOut) {
        var descMake = new ActionDescriptor();
        var refMake = new ActionReference();
        refMake.putClass(s2t("adjustmentLayer"));
        descMake.putReference(c2t("null"), refMake);

        var descLayer = new ActionDescriptor();
        var descCurves = new ActionDescriptor();
        descCurves.putEnumerated(s2t("presetKind"), s2t("presetKindType"), s2t("presetKindCustom"));
        descLayer.putObject(c2t("Type"), c2t("Crvs"), descCurves);
        descMake.putObject(c2t("Usng"), s2t("adjustmentLayer"), descLayer);
        executeAction(c2t("Mk  "), descMake, DialogModes.NO);
        doc.activeLayer.name = layerTitle;

        if (shOut !== 64 || hiOut !== 192) {
            var descSet = new ActionDescriptor();
            var refSet = new ActionReference();
            refSet.putEnumerated(s2t("adjustmentLayer"), c2t("Ordn"), c2t("Trgt"));
            descSet.putReference(c2t("null"), refSet);

            var descCrvObj = new ActionDescriptor();
            var listAdj = new ActionList();
            var descCh = new ActionDescriptor();
            var refCh = new ActionReference();
            refCh.putEnumerated(c2t("Chnl"), c2t("Chnl"), c2t("Cmps"));
            descCh.putReference(c2t("Chnl"), refCh);

            var ptList = new ActionList();
            var pts = [
                [0, 0],
                [64, Math.max(4, Math.min(120, Math.round(shOut)))],
                [192, Math.max(135, Math.min(250, Math.round(hiOut)))],
                [255, 255]
            ];
            for (var i = 0; i < pts.length; i++) {
                var ptDesc = new ActionDescriptor();
                ptDesc.putDouble(c2t("Hrzn"), pts[i][0]);
                ptDesc.putDouble(c2t("Vrtc"), pts[i][1]);
                ptList.putObject(c2t("Pnt "), ptDesc);
            }
            descCh.putList(c2t("Crv "), ptList);
            listAdj.putObject(c2t("CrvA"), descCh);
            descCrvObj.putList(s2t("adjustment"), listAdj);
            descSet.putObject(c2t("T   "), c2t("Crvs"), descCrvObj);
            executeAction(c2t("setd"), descSet, DialogModes.NO);
        }
    }

    function createColorBalanceAdjustment(layerTitle, sh, mid, hi) {
        var descMake = new ActionDescriptor();
        var refMake = new ActionReference();
        refMake.putClass(s2t("adjustmentLayer"));
        descMake.putReference(c2t("null"), refMake);

        var descLayer = new ActionDescriptor();
        descLayer.putClass(c2t("Type"), c2t("ClrB"));
        descMake.putObject(c2t("Usng"), s2t("adjustmentLayer"), descLayer);
        executeAction(c2t("Mk  "), descMake, DialogModes.NO);
        doc.activeLayer.name = layerTitle;

        var descSet = new ActionDescriptor();
        var refSet = new ActionReference();
        refSet.putEnumerated(s2t("adjustmentLayer"), c2t("Ordn"), c2t("Trgt"));
        descSet.putReference(c2t("null"), refSet);

        var descCB = new ActionDescriptor();
        var lSh = new ActionList();
        lSh.putInteger(Math.round(sh[0]));
        lSh.putInteger(Math.round(sh[1]));
        lSh.putInteger(Math.round(sh[2]));
        descCB.putList(c2t("ShdL"), lSh);

        var lMid = new ActionList();
        lMid.putInteger(Math.round(mid[0]));
        lMid.putInteger(Math.round(mid[1]));
        lMid.putInteger(Math.round(mid[2]));
        descCB.putList(c2t("MdtL"), lMid);

        var lHi = new ActionList();
        lHi.putInteger(Math.round(hi[0]));
        lHi.putInteger(Math.round(hi[1]));
        lHi.putInteger(Math.round(hi[2]));
        descCB.putList(c2t("HghL"), lHi);

        descCB.putBoolean(c2t("PrsL"), true);
        descSet.putObject(c2t("T   "), c2t("ClrB"), descCB);
        executeAction(c2t("setd"), descSet, DialogModes.NO);
    }

    function createVibranceAdjustment(layerTitle, vibVal) {
        try {
            var descMake = new ActionDescriptor();
            var refMake = new ActionReference();
            refMake.putClass(s2t("adjustmentLayer"));
            descMake.putReference(c2t("null"), refMake);

            var descLayer = new ActionDescriptor();
            descLayer.putClass(c2t("Type"), s2t("vibrance"));
            descMake.putObject(c2t("Usng"), s2t("adjustmentLayer"), descLayer);
            executeAction(c2t("Mk  "), descMake, DialogModes.NO);
            doc.activeLayer.name = layerTitle;

            if (vibVal !== 0) {
                var descSet = new ActionDescriptor();
                var refSet = new ActionReference();
                refSet.putEnumerated(s2t("adjustmentLayer"), c2t("Ordn"), c2t("Trgt"));
                descSet.putReference(c2t("null"), refSet);

                var descVib = new ActionDescriptor();
                descVib.putInteger(s2t("vibrance"), Math.max(-100, Math.min(100, Math.round(vibVal))));
                descSet.putObject(c2t("T   "), s2t("vibrance"), descVib);
                executeAction(c2t("setd"), descSet, DialogModes.NO);
            }
        } catch (eVib) {}
    }

    function createHighPassSharpenLayer(targetGroup, sharpnessVal) {
        if (sharpnessVal <= 0) return null;
        try {
            var stampLayer = null;
            // Attempt stamp-visible onto a new pixel layer before adjustment layers exist
            try {
                stampLayer = doc.artLayers.add();
                stampLayer.name = "CB Sharpness (High Pass)";
                doc.activeLayer = stampLayer;
                var descMerge = new ActionDescriptor();
                descMerge.putBoolean(c2t("Dplc"), true);
                executeAction(c2t("MrgV"), descMerge, DialogModes.NO);
            } catch (eMerge) {
                // Single-layer JPEG/Background fallback where MergeVisible is disabled
                if (stampLayer) {
                    try { stampLayer.remove(); } catch (eClean) {}
                    stampLayer = null;
                }
                for (var li = 0; li < doc.artLayers.length; li++) {
                    if (doc.artLayers[li].visible) {
                        stampLayer = doc.artLayers[li].duplicate();
                        stampLayer.name = "CB Sharpness (High Pass)";
                        break;
                    }
                }
            }

            if (!stampLayer) return null;
            doc.activeLayer = stampLayer;
            if (stampLayer.isBackgroundLayer) {
                stampLayer.isBackgroundLayer = false;
            }

            // Desaturate first so High Pass sharpens luminance edges only (zero chroma fringes)
            try {
                stampLayer.desaturate();
            } catch (eDesat) {}

            var maxDim = Math.max(Number(doc.width.as("px")), Number(doc.height.as("px")));
            var radius = Math.max(1.2, Math.min(3.2, Math.round((maxDim / 1400.0) * 1.45 * 10) / 10));
            stampLayer.applyHighPass(radius);
            stampLayer.blendMode = BlendMode.OVERLAY;
            stampLayer.opacity = Math.max(6, Math.min(100, Math.round(sharpnessVal * 0.85)));
            stampLayer.move(targetGroup, ElementPlacement.INSIDE);
            return stampLayer;
        } catch (eSharp) {
            state.warnings.push("Skipped non-destructive High Pass sharpening (" + eSharp.message + ").");
            return null;
        }
    }

    function applyInsideHistory() {
        var sharpnessPct = Math.max(0, Math.min(100, Math.round(Number(__SHARPNESS_PCT__))));
        var group = doc.layerSets.add();
        group.name = state.groupName;
        if (doc.layers.length > 1) {
            try {
                group.move(doc.layers[0], ElementPlacement.PLACEBEFORE);
            } catch (eMove) {}
        }

        // Capture ungraded composite into desaturated High Pass layer BEFORE adding LUT layers
        var sharpenLayer = createHighPassSharpenLayer(group, sharpnessPct);

        var pct = Math.max(0, Math.min(100, Math.round(Number(__INTENSITY_PCT__))));
        if (pct === 0) {
            group.opacity = 100;
            group.visible = false;
        } else {
            group.opacity = pct;
        }

        // Create a dummy anchor inside group so subsequent Action Manager adjustment layers spawn inside group
        var dummy = group.artLayers.add();
        dummy.name = "__cb_anchor__";
        doc.activeLayer = dummy;

        var includeNative = (__INCLUDE_NATIVE__ === true);
        var lutSucceeded = false;

        try {
            var cubeFile = new File("__CUBE_PATH__");
            createColorLookupWithCube(cubeFile, "ChromaBridge 3D LUT (33x33x33)");
            lutSucceeded = true;
        } catch (lutErr) {
            lutSucceeded = false;
            state.warnings.push("3D Color Lookup unavailable (" + lutErr.message + "); applied native adjustment fallback.");
        }

        if (!lutSucceeded) {
            state.appliedMethod = "native_fallback";
            createCurvesAdjustment(
                "CB Tone Curve",
                Number(__FALLBACK_CURVE_SHADOW__),
                Number(__FALLBACK_CURVE_HIGH__)
            );
            createColorBalanceAdjustment(
                "CB Color Balance",
                [Number(__FALLBACK_SHADOW_R__), Number(__FALLBACK_SHADOW_G__), Number(__FALLBACK_SHADOW_B__)],
                [Number(__FALLBACK_MID_R__), Number(__FALLBACK_MID_G__), Number(__FALLBACK_MID_B__)],
                [Number(__FALLBACK_HIGH_R__), Number(__FALLBACK_HIGH_G__), Number(__FALLBACK_HIGH_B__)]
            );
            createVibranceAdjustment("CB Vibrance", Number(__FALLBACK_VIBRANCE__));
        } else if (includeNative) {
            state.appliedMethod = "lut_plus_native";
            // Add editable fine-tune companion layers on top of the exact 3D LUT
            createCurvesAdjustment("CB Fine-Tune Curves", 64, 192);
            createColorBalanceAdjustment("CB Fine-Tune Balance", [0, 0, 0], [0, 0, 0], [0, 0, 0]);
            createVibranceAdjustment("CB Fine-Tune Vibrance", 0);
        }

        // Keep High Pass sharpening at the top of the ChromaBridge group (post-LUT luminance acutance)
        if (sharpenLayer && group.layers.length > 1) {
            try {
                sharpenLayer.move(group.layers[0], ElementPlacement.PLACEBEFORE);
            } catch (eTop) {}
        }

        try {
            dummy.remove();
        } catch (eRem) {}
        doc.activeLayer = group;
    }

    try {
        doc.suspendHistory("ChromaBridge: __GRADE_NAME__", "applyInsideHistory()");

        var warnJson = "[";
        for (var wi = 0; wi < state.warnings.length; wi++) {
            if (wi > 0) warnJson += ",";
            warnJson += '"' + esc(state.warnings[wi]) + '"';
        }
        warnJson += "]";

        return writeResult(
            '{"ok":true,"appliedMethod":"' + esc(state.appliedMethod) +
            '","groupName":"' + esc(state.groupName) +
            '","warnings":' + warnJson + '}'
        );
    } catch (err) {
        return writeResult(
            '{"ok":false,"code":"APPLY_FAILED","error":"' + esc(err.message) + '"}'
        );
    } finally {
        app.displayDialogs = origDialogs;
    }
})();
