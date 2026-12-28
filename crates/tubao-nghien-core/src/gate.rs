//! What an agent may ask for: one place, everything not listed is refused.

use serde_json::{Map, Value as Json};

type Command = (&'static str, &'static [&'static str]);

/// Commands an agent may run, each with the parameters it may pass.
#[rustfmt::skip]
pub const ALLOWED: &[Command] = &[
    ("document.inspect", &[]),
    ("sheet.read", &["range", "sheet", "formulas", "formatted"]),
    ("cell.get", &["cell", "sheet"]),
    ("selection.stats", &[]),
    ("edit.find", &["what", "matchCase", "wholeCell", "lookIn", "byColumns", "all", "within"]),
    ("formulas.functions", &["category", "search"]),
    ("formulas.evaluate", &["formula", "cell"]),
    ("formulas.nameManager", &[]),
    ("formulas.errorChecking", &[]),
    ("formulas.tracePrecedents", &["cell"]),
    ("formulas.traceDependents", &["cell"]),
    ("selection.set", &["sheet", "range", "cell", "active"]),
    ("selection.currentRegion", &[]),
    ("sheet.activate", &["sheet"]),
    ("cell.set", &["cell", "sheet", "input"]),
    ("range.setValues", &["range", "sheet", "values", "parse"]),
    ("range.fill", &["range", "sheet", "input"]),
    ("range.move", &["range", "sheet", "to", "overwrite"]),
    ("edit.clearAll", &["range", "sheet"]),
    ("edit.clearFormats", &["range", "sheet"]),
    ("edit.clearContents", &["range", "sheet"]),
    ("edit.copy", &["range", "sheet"]),
    ("edit.paste", &["at"]),
    ("edit.pasteSpecial", &["what", "operation", "skipBlanks", "transpose", "link", "at", "sheet"]),
    ("edit.fillDown", &["range", "sheet"]),
    ("edit.fillRight", &["range", "sheet"]),
    ("edit.fillUp", &["range", "sheet"]),
    ("edit.fillLeft", &["range", "sheet"]),
    ("edit.autoFill", &["source", "to", "mode", "sheet"]),
    ("edit.fillSeries", &["range", "sheet", "direction", "type", "step", "stop", "dateUnit"]),
    ("edit.replace", &["what", "with", "matchCase", "wholeCell", "all", "within"]),
    ("home.bold", &["range", "sheet", "on"]),
    ("home.italic", &["range", "sheet", "on"]),
    ("home.strikethrough", &["range", "sheet", "on"]),
    ("home.superscript", &["range", "sheet", "on"]),
    ("home.subscript", &["range", "sheet", "on"]),
    ("home.wrapText", &["range", "sheet", "on"]),
    ("home.shrinkToFit", &["range", "sheet", "on"]),
    ("home.underline", &["range", "sheet", "style", "on"]),
    ("home.doubleUnderline", &["range", "sheet"]),
    ("home.fontName", &["range", "sheet", "name"]),
    ("home.fontSize", &["range", "sheet", "size"]),
    ("home.increaseFontSize", &["range", "sheet"]),
    ("home.decreaseFontSize", &["range", "sheet"]),
    ("home.fontColor", &["range", "sheet", "color"]),
    ("home.fillColor", &["range", "sheet", "color"]),
    ("home.borders", &["range", "sheet", "preset", "style", "color"]),
    ("home.formatCells", &["range", "sheet", "style"]),
    ("home.alignLeft", &["range", "sheet", "on"]),
    ("home.alignCenter", &["range", "sheet", "on"]),
    ("home.alignRight", &["range", "sheet", "on"]),
    ("home.justify", &["range", "sheet", "on"]),
    ("home.alignTop", &["range", "sheet"]),
    ("home.alignMiddle", &["range", "sheet"]),
    ("home.alignBottom", &["range", "sheet"]),
    ("home.increaseIndent", &["range", "sheet"]),
    ("home.decreaseIndent", &["range", "sheet"]),
    ("home.orientation", &["range", "sheet", "angle"]),
    ("home.mergeCenter", &["range", "sheet"]),
    ("home.mergeAcross", &["range", "sheet"]),
    ("home.mergeCells", &["range", "sheet"]),
    ("home.unmergeCells", &["range", "sheet"]),
    ("home.percent", &["range", "sheet"]),
    ("home.comma", &["range", "sheet"]),
    ("home.increaseDecimal", &["range", "sheet"]),
    ("home.decreaseDecimal", &["range", "sheet"]),
    ("home.numberFormat", &["range", "sheet", "format", "code"]),
    ("home.accounting", &["range", "sheet", "symbol"]),
    ("home.cellStyle", &["range", "sheet", "name"]),
    ("home.rowHeight", &["rows", "sheet", "height", "points"]),
    ("home.columnWidth", &["cols", "sheet", "width", "chars"]),
    ("home.autofitRowHeight", &["rows", "sheet"]),
    ("home.hideRows", &["rows", "sheet"]),
    ("home.unhideRows", &["rows", "sheet"]),
    ("home.autofitColumnWidth", &["cols", "sheet"]),
    ("home.hideColumns", &["cols", "sheet"]),
    ("home.unhideColumns", &["cols", "sheet"]),
    ("home.conditionalFormat", &["range", "sheet", "rule"]),
    ("home.clearRules", &["range", "sheet"]),
    ("home.insertRows", &["rows", "count", "sheet"]),
    ("home.insertColumns", &["cols", "count", "sheet"]),
    ("home.deleteRows", &["rows", "sheet"]),
    ("home.deleteColumns", &["cols", "sheet"]),
    ("home.insertCells", &["range", "shift", "sheet"]),
    ("home.deleteCells", &["range", "shift", "sheet"]),
    ("home.insertSheet", &["name", "before"]),
    ("home.deleteSheet", &["sheet"]),
    ("sheet.rename", &["sheet", "name"]),
    ("sheet.move", &["sheet", "to", "copy"]),
    ("sheet.tabColor", &["sheet", "color"]),
    ("data.sort", &["range", "sheet", "header", "keys", "orientation", "matchCase"]),
    ("data.sortAscending", &["range", "sheet", "column"]),
    ("data.sortDescending", &["range", "sheet", "column"]),
    ("data.filter", &["range", "sheet"]),
    ("data.filterBy", &["column", "values", "identities", "blanks", "custom", "top", "aboveAverage", "clear"]),
    ("data.clearFilter", &[]),
    ("data.reapply", &[]),
    ("data.removeDuplicates", &["range", "sheet", "columns", "header"]),
    ("insert.table", &["range", "sheet", "header", "name", "style"]),
    ("home.formatAsTable", &["range", "sheet", "header", "name", "style"]),
    ("table.totalRow", &["table", "on"]),
    ("table.bandedRows", &["table", "on"]),
    ("table.bandedColumns", &["table", "on"]),
    ("table.headerRow", &["table", "on"]),
    ("table.firstColumn", &["table", "on"]),
    ("table.lastColumn", &["table", "on"]),
    ("table.style", &["table", "style"]),
    ("table.rename", &["table", "name"]),
    ("table.convertToRange", &["table"]),
    ("table.totalFunction", &["table", "column", "function"]),
    ("table.resize", &["table", "range"]),
    ("table.removeDuplicates", &["range", "sheet", "columns", "header"]),
];

const FILE: &str = "Lệnh về file, Nghiên không cho AI chạy. Muốn có bản sao thì dùng save_copy.";
const HISTORY: &str = "Hoàn tác và lịch sử là của người dùng.";
const CODE: &str = "AI không chạy hay sửa script, macro, Python, control.";
const LINK: &str = "AI không được tạo hay mở liên kết.";
const OBJECT: &str = "AI chưa được làm biểu đồ, pivot, slicer hay hình vẽ.";
const REVIEW: &str = "AI không được đụng bảo vệ sheet, ghi chú, bình luận hay chính tả.";
const VIEW: &str = "Cách hiển thị và trang in là của người dùng.";
const UI: &str = "Lệnh di chuyển hay sửa trực tiếp trên giao diện; dùng selection.set, cell.set.";
const NAMES: &str = "AI chưa được sửa tên đã đặt hay chế độ tính.";
const OTHER: &str = "Lệnh này chưa mở cho AI.";

/// Every other engine command, with why. A new command in the engine fails the coverage test until it is
/// put in one of the two tables.
#[rustfmt::skip]
pub const DENIED: &[(&str, &str)] = &[
    ("file.new", FILE),
    ("file.open", FILE),
    ("file.save", FILE),
    ("file.saveAs", FILE),
    ("file.saveBytes", FILE),
    ("file.close", FILE),
    ("file.exportCsv", FILE),
    ("file.exportHtml", FILE),
    ("file.properties", FILE),
    ("file.options", FILE),
    ("window.activate", VIEW),
    ("window.close", VIEW),
    ("window.list", VIEW),
    ("selection.move", UI),
    ("selection.next", UI),
    ("selection.nextCorner", UI),
    ("edit.selectAll", UI),
    ("selection.row", UI),
    ("selection.column", UI),
    ("edit.goTo", UI),
    ("edit.goToSpecial", UI),
    ("edit.undo", HISTORY),
    ("edit.redo", HISTORY),
    ("edit.cut", UI),
    ("edit.clearClipboard", UI),
    ("edit.clearComments", UI),
    ("edit.clearHyperlinks", UI),
    ("edit.flashFill", UI),
    ("edit.formatPainter", UI),
    ("edit.beginEdit", UI),
    ("home.defaultWidth", OTHER),
    ("home.lockCell", REVIEW),
    ("sheet.moveColumns", UI),
    ("home.insertCopiedCells", OTHER),
    ("sheet.hide", UI),
    ("sheet.unhide", UI),
    ("sheet.next", UI),
    ("sheet.previous", UI),
    ("insert.chart", OBJECT),
    ("insert.recommendedCharts", OBJECT),
    ("insert.chartRecommendations", OBJECT),
    ("chart.set", OBJECT),
    ("chart.switchRowColumn", OBJECT),
    ("chart.delete", OBJECT),
    ("insert.sparkline", OBJECT),
    ("insert.picture", FILE),
    ("insert.shape", OBJECT),
    ("insert.icons", OBJECT),
    ("insert.textBox", OBJECT),
    ("shape.setText", OBJECT),
    ("object.delete", OBJECT),
    ("object.move", OBJECT),
    ("object.setAnchorMode", OBJECT),
    ("insert.link", LINK),
    ("link.open", LINK),
    ("review.newNote", REVIEW),
    ("review.newComment", REVIEW),
    ("review.replyComment", REVIEW),
    ("review.resolveComment", REVIEW),
    ("review.deleteComment", REVIEW),
    ("review.showNote", REVIEW),
    ("insert.symbol", OBJECT),
    ("home.manageRules", OTHER),
    ("insert.button", CODE),
    ("insert.slider", CODE),
    ("insert.spinButton", CODE),
    ("control.format", CODE),
    ("control.assign", CODE),
    ("control.setValue", CODE),
    ("control.press", CODE),
    ("control.list", CODE),
    ("insert.equation", OBJECT),
    ("equation.edit", OBJECT),
    ("data.textToColumns", OTHER),
    ("data.validation", OTHER),
    ("data.validate", OTHER),
    ("data.validationList", OTHER),
    ("data.circleInvalid", OTHER),
    ("data.group", OTHER),
    ("data.ungroup", OTHER),
    ("data.hideDetail", OTHER),
    ("data.showDetail", OTHER),
    ("data.showLevels", OTHER),
    ("data.outlineSettings", OTHER),
    ("data.subtotal", OTHER),
    ("data.flashFill", OTHER),
    ("formulas.autoSum", NAMES),
    ("formulas.insertFunction", NAMES),
    ("formulas.defineName", NAMES),
    ("formulas.deleteName", NAMES),
    ("formulas.createFromSelection", NAMES),
    ("formulas.pasteName", NAMES),
    ("formulas.traceError", NAMES),
    ("formulas.selectPrecedents", NAMES),
    ("formulas.selectDependents", NAMES),
    ("formulas.removeArrows", NAMES),
    ("formulas.showFormulas", NAMES),
    ("formulas.convertToNumber", NAMES),
    ("formulas.evaluateFormula", NAMES),
    ("formulas.calculateNow", NAMES),
    ("formulas.calculateSheet", NAMES),
    ("formulas.calculationOptions", NAMES),
    ("review.protectSheet", REVIEW),
    ("review.unprotectSheet", REVIEW),
    ("review.protectWorkbook", REVIEW),
    ("review.workbookStatistics", REVIEW),
    ("review.allowEditRanges", REVIEW),
    ("review.checkAccessibility", REVIEW),
    ("review.previousComment", REVIEW),
    ("review.nextComment", REVIEW),
    ("review.showComments", REVIEW),
    ("review.showAllNotes", REVIEW),
    ("review.convertToComments", REVIEW),
    ("view.freezePanes", VIEW),
    ("view.freezeTopRow", VIEW),
    ("view.freezeFirstColumn", VIEW),
    ("view.unfreezePanes", VIEW),
    ("view.gridlines", VIEW),
    ("view.headings", VIEW),
    ("view.showZeros", VIEW),
    ("view.showOutlineSymbols", VIEW),
    ("view.showObjects", VIEW),
    ("view.showSheetTabs", VIEW),
    ("view.showHorizontalScrollBar", VIEW),
    ("view.showVerticalScrollBar", VIEW),
    ("view.rightToLeft", VIEW),
    ("view.zoom", VIEW),
    ("view.zoom100", VIEW),
    ("view.formulaBar", VIEW),
    ("view.statusBar", VIEW),
    ("view.zoomToSelection", VIEW),
    ("pageLayout.orientation", VIEW),
    ("pageLayout.size", VIEW),
    ("pageLayout.margins", VIEW),
    ("pageLayout.printArea", VIEW),
    ("pageLayout.printTitles", VIEW),
    ("pageLayout.scaleToFit", VIEW),
    ("pageLayout.printGridlines", VIEW),
    ("pageLayout.printHeadings", VIEW),
    ("pageLayout.breaks", VIEW),
    ("pageLayout.headerFooter", VIEW),
    ("pageLayout.theme", VIEW),
    ("history.list", HISTORY),
    ("app.commands", VIEW),
    ("chart.addElement", OBJECT),
    ("chart.quickLayout", OBJECT),
    ("chart.changeColors", OBJECT),
    ("chart.selectData", OBJECT),
    ("chart.setValuesRange", OBJECT),
    ("chart.changeType", OBJECT),
    ("chart.move", OBJECT),
    ("chart.formatSelection", OBJECT),
    ("chart.shapeFill", OBJECT),
    ("chart.shapeOutline", OBJECT),
    ("arrange.bringForward", OBJECT),
    ("arrange.sendBackward", OBJECT),
    ("arrange.selectionPane", OBJECT),
    ("arrange.align", OBJECT),
    ("arrange.group", OBJECT),
    ("arrange.rotate", OBJECT),
    ("view.normal", VIEW),
    ("view.pageLayout", VIEW),
    ("view.pageBreakPreview", VIEW),
    ("view.customViews", VIEW),
    ("view.split", VIEW),
    ("view.newWindow", VIEW),
    ("view.arrangeAll", VIEW),
    ("view.hideWindow", VIEW),
    ("view.unhideWindow", VIEW),
    ("view.switchWindows", VIEW),
    ("view.ruler", VIEW),
    ("view.macros", CODE),
    ("data.fromTextCsv", FILE),
    ("data.getData", FILE),
    ("data.fromTableRange", OBJECT),
    ("data.queriesConnections", FILE),
    ("automate.recordActions", CODE),
    ("automate.newScript", CODE),
    ("automate.allScripts", CODE),
    ("automate.runScript", CODE),
    ("automate.trustScripts", CODE),
    ("automate.deleteScript", CODE),
    ("automate.stopAction", CODE),
    ("insert.checkbox", CODE),
    ("cell.toggleCheckbox", CODE),
    ("pageLayout.themeColors", VIEW),
    ("pageLayout.themeFonts", VIEW),
    ("pageLayout.themeEffects", VIEW),
    ("pageLayout.background", FILE),
    ("home.drawBorder", UI),
    ("home.newCellStyle", OTHER),
    ("home.addIns", CODE),
    ("formulas.recentlyUsed", NAMES),
    ("formulas.financial", NAMES),
    ("formulas.logical", NAMES),
    ("formulas.text", NAMES),
    ("formulas.dateTime", NAMES),
    ("formulas.lookupReference", NAMES),
    ("formulas.mathTrig", NAMES),
    ("formulas.moreFunctions", NAMES),
    ("formulas.useInFormula", NAMES),
    ("formulas.watchWindow", NAMES),
    ("macro.list", CODE),
    ("macro.get", CODE),
    ("macro.save", CODE),
    ("macro.delete", CODE),
    ("macro.rename", CODE),
    ("macro.run", CODE),
    ("macro.check", CODE),
    ("macro.record", CODE),
    ("macro.debug", CODE),
    ("draw.pen", OBJECT),
    ("draw.eraser", OBJECT),
    ("draw.lasso", OBJECT),
    ("draw.stroke", OBJECT),
    ("draw.inkToShape", OBJECT),
    ("insert.wordArt", OBJECT),
    ("wordArt.set", OBJECT),
    ("review.spelling", REVIEW),
    ("review.addToDictionary", REVIEW),
    ("review.changeSpelling", REVIEW),
    ("review.thesaurus", REVIEW),
    ("data.solver", OTHER),
    ("data.solverReport", OTHER),
    ("data.solverSaveModel", OTHER),
    ("data.solverLoadModel", OTHER),
    ("data.solverReset", OTHER),
    ("insert.pivotTable", OBJECT),
    ("insert.recommendedPivotTables", OBJECT),
    ("table.summarizePivot", OBJECT),
    ("pivot.calculatedField", OBJECT),
    ("insert.pivotChart", OBJECT),
    ("pivot.fields", OBJECT),
    ("pivot.fieldList", OBJECT),
    ("pivot.list", OBJECT),
    ("pivot.addField", OBJECT),
    ("pivot.removeField", OBJECT),
    ("pivot.moveField", OBJECT),
    ("pivot.valueSettings", OBJECT),
    ("pivot.filter", OBJECT),
    ("pivot.sort", OBJECT),
    ("pivot.group", OBJECT),
    ("pivot.collapse", OBJECT),
    ("pivot.layout", OBJECT),
    ("pivot.grandTotals", OBJECT),
    ("pivot.subtotals", OBJECT),
    ("pivot.reportLayout", OBJECT),
    ("pivot.style", OBJECT),
    ("pivot.refresh", OBJECT),
    ("data.refreshAll", FILE),
    ("pivot.changeSource", OBJECT),
    ("pivot.showDetails", OBJECT),
    ("pivot.options", OBJECT),
    ("pivot.delete", OBJECT),
    ("python.set", CODE),
    ("python.output", CODE),
    ("insert.slicer", OBJECT),
    ("table.insertSlicer", OBJECT),
    ("slicer.toggle", OBJECT),
    ("slicer.selectAll", OBJECT),
    ("slicer.clear", OBJECT),
    ("slicer.delete", OBJECT),
    ("data.goalSeek", OTHER),
    ("data.scenarioManager", OTHER),
    ("data.scenarioAdd", OTHER),
    ("data.scenarioShow", OTHER),
    ("data.scenarioDelete", OTHER),
    ("data.scenarioSummary", OTHER),
    ("data.dataTable", OTHER),
    ("data.advancedFilter", OTHER),
    ("data.consolidate", OTHER),
    ("data.forecastSheet", OTHER),
    ("data.analysisToolPak", OTHER),
    ("file.exportPdf", FILE),
    ("file.print", FILE),
    ("file.printPreview", FILE),
    ("pageLayout.pageSetup", VIEW),
    ("analysis.addTotal", OTHER),
    ("analysis.addSparklines", OTHER),
];

pub const SAVE_COPY: &str = "nghien.saveCopy";
pub const TAKE_SELECTION: &str = "nghien.takeUserSelection";

/// The commands of the app itself, with their parameters.
pub const OWN: &[Command] = &[(SAVE_COPY, &["name"]), (TAKE_SELECTION, &[])];

/// A request the gate let through.
pub(crate) enum Call {
    Ping,
    Commands(Option<String>),
    SaveCopy(String),
    TakeSelection,
    Run { id: &'static str, params: Map<String, Json> },
}

/// Refuses everything that is not in the tables. Every method is turned into a command id and its
/// parameters first, so `sheet.read` is checked the same whichever way it arrives.
pub(crate) fn check(method: &str, params: Json) -> Result<Call, String> {
    let params = object(params)?;
    if ["window", "doc"].iter().any(|k| params.contains_key(*k)) {
        return Err("Chỉ có một sổ đang mở: bỏ `window`/`doc`.".into());
    }
    match method {
        "ping" => only(&params, &[], method).map(|()| Call::Ping),
        "engine.commands" => {
            only(&params, &["search"], method)?;
            Ok(Call::Commands(params.get("search").and_then(Json::as_str).map(str::to_string)))
        }
        "document.inspect" | "sheet.read" => command(method, params),
        "engine.execute" => {
            only(&params, &["command", "params"], method)?;
            let id = params.get("command").and_then(Json::as_str).ok_or("Thiếu `command`.")?.to_string();
            let inner = object(params.get("params").cloned().unwrap_or(Json::Null))?;
            command(&id, inner)
        }
        other => Err(format!("Không nhận method `{other}`.")),
    }
}

fn object(v: Json) -> Result<Map<String, Json>, String> {
    match v {
        Json::Null => Ok(Map::new()),
        Json::Object(o) => Ok(o),
        _ => Err("`params` phải là một object.".into()),
    }
}

fn only(params: &Map<String, Json>, allowed: &[&str], what: &str) -> Result<(), String> {
    match params.keys().find(|k| !allowed.contains(&k.as_str())) {
        None => Ok(()),
        Some(k) if allowed.is_empty() => Err(format!("`{what}` không nhận tham số `{k}`.")),
        Some(k) => Err(format!("`{what}` không nhận tham số `{k}`. Chỉ nhận: {}.", allowed.join(", "))),
    }
}

fn command(id: &str, mut params: Map<String, Json>) -> Result<Call, String> {
    let found = ALLOWED.iter().chain(OWN).find(|(c, _)| *c == id);
    let Some(&(id, allowed)) = found else {
        return Err(match DENIED.iter().find(|(c, _)| *c == id) {
            Some((_, why)) => format!("Không cho chạy `{id}`: {why}"),
            None => format!("Không có lệnh `{id}`. Dùng list_commands để xem lệnh được phép."),
        });
    };
    only(&params, allowed, id)?;
    params.retain(|_, v| !v.is_null());
    for (key, value) in &params {
        types(id, key, value)?;
    }
    // Unquoted, a sheet called `cmd|x` would read as a DDE link in another program.
    if ["home.insertSheet", "sheet.rename"].contains(&id) && params.get("name").and_then(Json::as_str).is_some_and(|n| n.contains(['|', '!'])) {
        return Err("Tên sheet không được có `|` hay `!`.".into());
    }
    // Without these the engine asks for a dialog, which nothing shows: it would look done.
    if let Some((_, key)) = NEEDED.iter().find(|(c, key)| *c == id && !params.contains_key(*key)) {
        return Err(format!("`{id}` cần `{key}`."));
    }
    Ok(match id {
        SAVE_COPY => Call::SaveCopy(params.get("name").and_then(Json::as_str).ok_or("Thiếu `name`.")?.to_string()),
        TAKE_SELECTION => Call::TakeSelection,
        _ => Call::Run { id, params },
    })
}

const NEEDED: &[(&str, &str)] = &[("home.formatCells", "style"), ("home.conditionalFormat", "rule"), ("data.sort", "keys")];

/// The keys inside `style` of `home.formatCells`; `protection` (locking, hiding formulas) is not one.
const STYLE: [&str; 6] = ["font", "fill", "borders", "align", "numFmt", "num_fmt"];
/// The keys `home.conditionalFormat` reads inside `rule`, and inside its `style` and its stops.
const RULE: [&str; 21] = [
    "type", "operator", "value", "value2", "formula", "text", "period", "preset", "style", "set", "below", "bottom", "percent", "rank", "stops",
    "colors", "color", "gradient", "min", "max", "reverse",
];
const STOP: [&str; 3] = ["type", "value", "color"];
const RULE_STYLE: [&str; 5] = ["font", "fill", "borders", "align", "num_fmt"];

fn keys_within(value: &Json, allowed: &[&str], what: &str) -> Result<(), String> {
    let object = value.as_object().ok_or_else(|| format!("`{what}` phải là một object."))?;
    match object.keys().find(|k| !allowed.contains(&k.as_str())) {
        None => Ok(()),
        Some(k) => Err(format!("`{what}` không nhận `{k}`. Chỉ nhận: {}.", allowed.join(", "))),
    }
}

fn rule(value: &Json) -> Result<(), String> {
    keys_within(value, &RULE, "rule")?;
    if let Some(style) = value.get("style").filter(|s| !s.is_null()) {
        keys_within(style, &RULE_STYLE, "rule.style")?;
    }
    let ends = ["min", "max"].iter().filter_map(|k| value.get(k));
    value.get("stops").and_then(Json::as_array).into_iter().flatten().chain(ends).try_for_each(|s| keys_within(s, &STOP, "rule.stops"))
}

/// The engine reads a place of the wrong type as absent and falls back to the selection.
fn types(id: &str, key: &str, value: &Json) -> Result<(), String> {
    let ok = match key {
        "range" | "cell" | "rows" | "cols" | "active" | "source" | "at" => value.is_string(),
        "sheet" => value.is_string() || value.is_u64() || (id == "home.clearRules" && value.is_boolean()),
        "to" if id == "sheet.move" => value.is_u64(),
        "to" => value.is_string(),
        "style" if id == "home.formatCells" => return keys_within(value, &STYLE, "style"),
        "rule" => return rule(value),
        _ => true,
    };
    if ok { Ok(()) } else { Err(format!("`{key}` của `{id}` sai kiểu.")) }
}
