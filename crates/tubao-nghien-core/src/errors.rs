//! Engine errors in Vietnamese, the engine's own words kept after them.

use gridcraft_engine::EngineError;

/// Fragments of engine messages and what to say for them.
const KNOWN: &[(&str, &str)] = &[
    ("There's a problem with this formula", "Công thức sai cú pháp"),
    ("has too few arguments", "Hàm trong công thức thiếu tham số"),
    ("has too many arguments", "Hàm trong công thức thừa tham số"),
    ("can't change part of an array", "Không sửa được một phần của công thức mảng"),
    ("Multi-cell array formulas aren't allowed in tables", "Bảng không chứa được công thức mảng nhiều ô"),
    ("on a protected sheet", "Ô đang bị khoá trên sheet được bảo vệ"),
    ("needs its password", "Vùng này cần mật khẩu mới sửa được"),
    ("isn't allowed on this protected sheet", "Sheet được bảo vệ không cho làm việc này"),
    ("Python cells are made with", "Nghiên không nhận công thức Python"),
    ("open read-only", "File đang mở ở chế độ chỉ đọc, hãy lưu sang file khác"),
    ("unknown file format", "Không biết định dạng của đuôi file này"),
    ("Nothing to paste", "Không có gì để dán"),
];

/// The Vietnamese for the errors people run into.
fn known(error: &EngineError) -> Option<&'static str> {
    match error {
        EngineError::Disabled(id, _) if id == "edit.undo" => Some("Không còn gì để hoàn tác"),
        EngineError::Disabled(id, _) if id == "edit.redo" => Some("Không còn gì để làm lại"),
        EngineError::Internal(..) => Some("Lỗi bên trong, sổ được giữ nguyên"),
        _ => {
            let text = error.to_string();
            KNOWN.iter().find(|(fragment, _)| text.contains(fragment)).map(|&(_, vietnamese)| vietnamese)
        }
    }
}

/// `prefix` leads the errors that have no translation.
pub(crate) fn explain_as(prefix: &str, error: &EngineError) -> String {
    if let EngineError::AmbiguousNumber { typed, readings } = error {
        let readings = readings.join(" hay ");
        let write = readings.replace(" hay ", " hoặc ");
        return if readings == write {
            format!("Trong công thức không viết dấu nhóm số như {typed}. Hãy viết {write}.")
        } else {
            format!("Trong công thức, {typed} không rõ là {readings}. Hãy viết {write}.")
        };
    }
    match known(error) {
        Some(vietnamese) => format!("{vietnamese} ({error})"),
        None => format!("{prefix}: {error}"),
    }
}

pub(crate) fn explain(error: &EngineError) -> String {
    explain_as("Không làm được", error)
}
