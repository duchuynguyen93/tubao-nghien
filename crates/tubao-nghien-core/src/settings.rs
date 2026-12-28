//! What the person chose, kept in `<data>/settings.json`.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use gridcraft_core::region::{EN_US, Region, find};
use serde_json::{Map, Value as Json};
use tubao_nghien_mcp::platform;

const FILE: &str = "settings.json";
const REGION: &str = "region";
const VIETNAMESE: &str = "vi-VN";

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub region: &'static Region,
}

/// How numbers are written in Vietnam.
pub fn vietnamese() -> &'static Region {
    find(VIETNAMESE).unwrap_or(&EN_US)
}

/// The other of the two regions on offer.
pub fn other(region: &Region) -> &'static Region {
    if region.tag == VIETNAMESE { &EN_US } else { vietnamese() }
}

/// The file's keys, `None` when it can't be read as an object.
fn read(data_dir: &Path) -> Option<Map<String, Json>> {
    serde_json::from_slice(&std::fs::read(data_dir.join(FILE)).ok()?).ok()
}

/// Written beside `target` and renamed over it, so a reader never sees half a file.
fn replace(target: &Path, text: &str) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let aside = target.with_extension(format!("tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut out = OpenOptions::new().write(true).create_new(true).open(&aside)?;
    let done = platform::private_file(&aside).and_then(|()| out.write_all(text.as_bytes()));
    // Where the file system can't flush, the rename still happens, as for recovery copies.
    if let Err(e) = out.sync_all() {
        log::warn!("settings not flushed: {e}");
    }
    drop(out);
    let done = done.and_then(|()| std::fs::rename(&aside, target));
    if done.is_err()
        && let Err(e) = std::fs::remove_file(&aside)
    {
        log::warn!("temporary settings file stays: {e}");
    }
    done
}

impl Settings {
    /// Never fails: without a readable choice of one of the two regions it is the Vietnamese one.
    pub fn load(data_dir: &Path) -> Settings {
        let tag = read(data_dir).and_then(|keys| keys.get(REGION).and_then(Json::as_str).map(str::to_string));
        let region = if tag.as_deref() == Some(EN_US.tag) { &EN_US } else { vietnamese() };
        Settings { region }
    }

    /// Keys the file holds that are not known here stay.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let mut keys = read(data_dir).unwrap_or_default();
        keys.insert(REGION.to_string(), Json::from(self.region.tag));
        platform::private_dir(data_dir)
            .and_then(|()| replace(&data_dir.join(FILE), &Json::Object(keys).to_string()))
            .map_err(|e| format!("Không lưu được lựa chọn kiểu số: {}", e.kind()))
    }
}
