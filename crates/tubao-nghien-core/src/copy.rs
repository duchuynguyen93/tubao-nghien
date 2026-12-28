//! An agent's copy of the workbook: one file name in the app's agent folder, never over an
//! existing file, and the workbook's own path, dirty flag and version are left alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value as Json, json};
use tubao_nghien_mcp::platform;

use crate::save::SaveJob;

/// Longest file name, in bytes.
const MAX_NAME: usize = 200;

pub struct CopyJob {
    save: SaveJob,
    folder: PathBuf,
    name: String,
}

fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = ["COM", "LPT"]
        .iter()
        .any(|p| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c))));
    numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"].contains(&stem.as_str())
}

/// Why `name` can't be a copy's file name, on any system.
fn check_name(name: &str) -> Result<(), String> {
    let why = if name.contains(['/', '\\', ':']) || name.contains("..") {
        "chỉ là một tên file, không có thư mục, `:` hay `..`"
    } else if name.chars().any(|c| c.is_control() || "<>\"|?*".contains(c)) {
        "không có ký tự điều khiển hay < > \" | ? *"
    } else if name.starts_with('.') || name.ends_with(['.', ' ']) {
        "không bắt đầu bằng `.`, không kết thúc bằng `.` hay dấu cách"
    } else if device_name(name) {
        "không trùng tên thiết bị của Windows"
    } else if name.len() > MAX_NAME {
        "không dài quá 200 byte"
    } else if !Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| ["xlsx", "csv", "pdf"].iter().any(|k| e.eq_ignore_ascii_case(k)))
    {
        "phải có đuôi .xlsx, .csv hoặc .pdf"
    } else {
        return Ok(());
    };
    Err(format!("Tên bản sao {why}."))
}

/// A real folder, made if it isn't there. A link to one is refused.
fn real_folder(folder: &Path) -> Result<(), String> {
    let refused = || "Không lưu được bản sao: thư mục của AI không dùng được.".to_string();
    if std::fs::symlink_metadata(folder).is_err() {
        platform::private_dir(folder).map_err(|_| refused())?;
    }
    if std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) { Ok(()) } else { Err(refused()) }
}

impl CopyJob {
    pub(crate) fn new(save: SaveJob, folder: &Path, name: String) -> Result<CopyJob, String> {
        check_name(&name)?;
        Ok(CopyJob { save, folder: folder.to_path_buf(), name })
    }

    /// Writes the file. Slow for large workbooks: call off the UI thread. No error names a folder.
    pub fn run(self) -> Result<Json, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let CopyJob { save, folder, name } = self;
        real_folder(&folder)?;
        let target = folder.join(&name);
        let taken = || format!("Đã có file `{name}`, không ghi đè: chọn tên khác.");
        // A broken link counts as taken.
        if std::fs::symlink_metadata(&target).is_ok() {
            return Err(taken());
        }
        // Written beside the agent's folder, where the agent can't swap it for a link, then linked into
        // place: a hard link never replaces what is there.
        let aside = folder.parent().unwrap_or(&folder).join(format!(".copy-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&aside).map_err(|e| format!("Không lưu được bản sao: {}", e.kind()))?;
        let written = aside.join(&name);
        let done = save.to(written.clone()).run().map_err(|_| "Không lưu được bản sao: ghi file bị lỗi.".to_string()).and_then(|_| {
            std::fs::hard_link(&written, &target).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists { taken() } else { format!("Không lưu được bản sao: {}", e.kind()) }
            })
        });
        // Only the folder made above. Failing to clear it doesn't undo the copy.
        if let Err(e) = std::fs::remove_dir_all(&aside) {
            log::warn!("temporary copy folder stays: {e}");
        }
        done.map(|()| json!({ "saved": name }))
    }
}
