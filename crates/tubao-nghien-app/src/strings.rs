//! Every text the window shows, in Vietnamese.

pub const OPEN: &str = "Mở";
pub const SAVE: &str = "Lưu";
pub const UNDO: &str = "Hoàn tác";
pub const REDO: &str = "Làm lại";
pub const BOLD: &str = "B";
pub const ITALIC: &str = "I";
pub const UNDERLINE: &str = "U";
pub const REGION_VIETNAM: &str = "Số kiểu Việt Nam";
pub const REGION_US: &str = "Số kiểu Mỹ";
pub const AGENT_SWITCH: &str = "Cho AI điều khiển";
pub const STOP_AGENT: &str = "Dừng AI";
pub const UNDO_AGENT: &str = "Hoàn tác lượt AI";
pub const AGENT_TAG: &str = "AI";
pub const AGENT_OFF: &str = "Đã đổi sổ nên tắt \"Cho AI điều khiển\"";
pub const MENU_QUIT: &str = "Thoát";
pub const MENU_FILE: &str = "Tệp";
pub const MENU_CLOSE: &str = "Đóng cửa sổ";
pub const AVERAGE: &str = "Trung bình";
pub const COUNT: &str = "Số ô";
pub const SUM: &str = "Tổng";
pub const COUNTING: &str = "Đang tính tổng…";
pub const ASK_SAVE: &str = "Sổ chưa lưu. Lưu lại chứ?";
pub const ASK_SAVE_DETAIL: &str = "Không lưu thì mất những gì vừa sửa.";
pub const CANCEL: &str = "Huỷ";
pub const DISCARD: &str = "Không lưu";
pub const NEW_NAME: &str = "Sổ mới.xlsx";
pub const WAIT_SAVING: &str = "Đang lưu, đợi xong đã";
pub const OPENED_LAST_ONLY: &str = "Chỉ mở được một sổ mỗi lần: đã mở file cuối";
pub const OPEN_WAITS: &str = "Trả lời xong hộp thoại đang mở thì mở file vừa gửi tới";
pub const COPIED: &str = "Đã chép";
pub const CUT: &str = "Đã cắt, dán để chuyển";
pub const CROPPED: &str = "Vùng quá lớn: dán sang app khác chỉ có 2.000 dòng, 1.000 cột đầu";
pub const NOTHING_TO_PASTE: &str = "Clipboard không có chữ để dán";
pub const RESTORE: &str = "Mở lại";
pub const DROP: &str = "Bỏ";
pub const ASK_DROP: &str = "Bỏ bản chưa lưu này?";
pub const ASK_DROP_DETAIL: &str = "Bỏ rồi thì không lấy lại được.";
pub const SAVE_INTO_COPIES: &str = "Không lưu vào thư mục bản khôi phục được, hãy chọn chỗ khác";

pub fn opening(name: &str) -> String {
    format!("Đang mở {name}…")
}

pub fn saving(name: &str) -> String {
    format!("Đang lưu {name}…")
}

pub fn saved(name: &str) -> String {
    format!("Đã lưu {name}")
}

pub fn exported(name: &str) -> String {
    format!("Đã xuất bản sao {name}; sổ vẫn chưa lưu")
}

pub fn name_taken(name: &str) -> String {
    format!("Đã có file {name}. Muốn ghi đè thì gõ cả đuôi file.")
}

pub fn offer(name: &str, when: &str) -> String {
    format!("Có bản chưa lưu của {name}, lúc {when}")
}

pub fn copies_full(most: usize) -> String {
    format!("Chưa ghi được bản khôi phục: đã có {most} bản cũ, hãy mở lại hoặc bỏ bớt")
}

pub fn recovered_name(stem: &str, extension: &str) -> String {
    format!("{stem} (khôi phục).{extension}")
}

pub fn not_yet(what: &str) -> String {
    format!("Nghiên chưa có chức năng này: {what}")
}

pub fn missing(what: &[&str]) -> String {
    format!("Chưa vẽ: {}", what.join(", "))
}
