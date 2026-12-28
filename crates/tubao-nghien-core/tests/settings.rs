//! The choice of how numbers are written, on disk.

use std::path::Path;

use gridcraft_core::region::EN_US;
use serde_json::{Value as Json, json};
use tubao_nghien_core::settings::{Settings, other, vietnamese};

fn loaded(dir: &Path) -> &'static str {
    Settings::load(dir).region.tag
}

#[test]
fn vietnamese_unless_one_of_the_two_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    assert_eq!(loaded(dir.path()), "vi-VN", "no file");
    assert_eq!(loaded(&dir.path().join("không có")), "vi-VN", "no folder");
    for broken in ["", "{", "[1]", "\"en-US\"", "{\"region\":1}", "{\"region\":\"de-DE\"}", "{\"region\":\"xx\"}", "{}"] {
        std::fs::write(&file, broken).unwrap();
        assert_eq!(loaded(dir.path()), "vi-VN", "{broken}");
    }
    std::fs::write(&file, [0xff, 0xfe]).unwrap();
    assert_eq!(loaded(dir.path()), "vi-VN");
    std::fs::write(&file, "{\"region\":\"en-US\"}").unwrap();
    assert_eq!(loaded(dir.path()), "en-US");
}

#[test]
fn what_is_saved_is_loaded_and_other_keys_stay() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    for region in [&EN_US, vietnamese(), &EN_US] {
        Settings { region }.save(&data).unwrap();
        assert_eq!(loaded(&data), region.tag);
    }
    let file = data.join("settings.json");
    std::fs::write(&file, "{\"region\":\"en-US\",\"sau này\":[1,2]}").unwrap();
    Settings { region: other(&EN_US) }.save(&data).unwrap();
    let kept: Json = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept, json!({"region": "vi-VN", "sau này": [1, 2]}));
    let left: Vec<_> = std::fs::read_dir(&data).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["settings.json"], "nothing written aside stays");
}

#[test]
fn a_choice_that_cannot_be_written_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(data.join("settings.json")).unwrap();
    let why = Settings { region: &EN_US }.save(&data).unwrap_err();
    assert!(why.starts_with("Không lưu được lựa chọn kiểu số"), "{why}");
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn only_the_person_can_read_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    Settings { region: &EN_US }.save(&data).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&data), mode(&data.join("settings.json"))), (0o700, 0o600));
}
