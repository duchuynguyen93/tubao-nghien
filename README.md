# Nghiên (bộ Tứ Bảo)

Bảng tính cho macOS, Windows và Linux: mở, sửa, lưu `.xlsx` và `.xlsm`, gõ số và ngày kiểu Việt Nam
(`1.234,5`, `23/12/2026`), và cho AI agent sửa sổ đang mở qua MCP nếu bạn bật công tắc.

Đây là bản 0.1.0 đang thử, chưa phát hành chính thức. Khi thử nên mở bản sao của file.

Phần đọc, ghi và tính là engine của [GridCraft](https://github.com/storytold/gridcraft) 0.20.0, chép trong
`vendor/gridcraft/` và có sửa (xem `vendor/gridcraft/VENDORED.md`). Giao diện viết bằng GPUI.

![Cửa sổ Nghiên](docs/shots/22-so-kieu-viet.png)

## Cài

Gói Windows và Linux lấy ở mục Artifacts của lần chạy workflow `build`. Gói macOS tự tạo bằng
`scripts/package-macos.sh`.

| Hệ | Gói | Cách cài |
| --- | --- | --- |
| macOS 12+, chip Apple | `TuBaoNghien-0.1.0-macos-arm64.dmg` | kéo **Tứ Bảo Nghiên** vào Applications |
| Windows x64 | `TuBaoNghien-0.1.0-windows-x64-setup.exe` | chạy file, không cần quyền quản trị |
| Ubuntu 24.04+ amd64 | `tubao-nghien_0.1.0_amd64.deb` | `sudo apt-get install ./tubao-nghien_0.1.0_amd64.deb` |

**App chưa được ký bằng chứng chỉ**, nên hệ điều hành sẽ cảnh báo:

- macOS chặn lần mở đầu. Mở thử một lần, rồi vào **Cài đặt hệ thống > Quyền riêng tư & Bảo mật** và bấm
  **Vẫn mở**.
- Windows báo "Windows protected your PC". Bấm **More info** rồi **Run anyway**.

Cả ba gói thêm Nghiên vào **Mở bằng** của `.xlsx`, `.xlsm`, `.csv`. Trên macOS và Windows app mặc định giữ
nguyên; Linux có thể tự chọn Nghiên nếu máy chưa có app nào cho kiểu file đó.

## Cho AI điều khiển

Công tắc **Cho AI điều khiển** mặc định tắt, và tắt lại mỗi khi mở app hay đổi sổ. Đăng ký một lần với
ứng dụng AI hỗ trợ MCP, ví dụ Claude Code:

```sh
claude mcp add tubao-nghien -- "<đường dẫn tới tubao-nghien-mcp>"
```

| Hệ | `tubao-nghien-mcp` sau khi cài |
| --- | --- |
| macOS | `/Applications/Tứ Bảo Nghiên.app/Contents/MacOS/tubao-nghien-mcp` |
| Windows | `%LOCALAPPDATA%\Programs\TuBaoNghien\tubao-nghien-mcp.exe` |
| Linux | `/usr/bin/tubao-nghien-mcp` |

Rồi mở app, bật công tắc, và kết nối lại từ ứng dụng AI.

- AI chỉ sửa sổ đang mở. Nó không mở, đóng hay ghi đè file; nó lưu thì chỉ tạo bản sao trong `agent-files`
  của thư mục dữ liệu.
- AI đọc được nội dung sổ, và ứng dụng AI có thể gửi nội dung đó ra ngoài. Đừng bật với sổ bạn không muốn chia sẻ.
- **Dừng AI** cắt kết nối. **Hoàn tác lượt AI** lấy lại những gì AI vừa sửa.

## Dữ liệu của app

Cài đặt, bản khôi phục của sổ chưa lưu và bản sao do AI tạo nằm ở:

| Hệ | Thư mục |
| --- | --- |
| macOS | `~/Library/Application Support/TuBao/Nghien` |
| Windows | `%LOCALAPPDATA%\TuBao\Nghien` |
| Linux | `$XDG_DATA_HOME/TuBao/Nghien`, không có thì `~/.local/share/TuBao/Nghien` |

Biến `TUBAO_NGHIEN_HOME` đổi chỗ thư mục này.

## Giới hạn đang có

- Windows và Linux mới được build và chạy thử tự động; chưa thử bộ gõ (EVKey, UniKey, ibus, fcitx5) trên máy thật.
- Kết quả chưa được đối chiếu đầy đủ với Excel thật.
- Chưa vẽ biểu đồ, ảnh, hình, sparkline, slicer, chữ xoay, thanh dữ liệu, bộ biểu tượng. Sheet có những thứ đó
  thì app báo một dòng.
- Chưa có pivot, macro, in, và chọn ô bằng chuột khi gõ công thức. Mỗi lần chỉ mở một sổ.
- File có mật khẩu chưa mở được.
- `.csv` mở được nhưng Lưu sẽ hỏi chỗ ghi một file `.xlsx` mới.
- Chép sang app khác chỉ đưa chữ, không kèm định dạng.

## Build từ mã nguồn

Cần Rust bản stable. Ubuntu cài trước các gói trong `scripts/linux/apt-build.txt`; Windows cần MSVC Build Tools.

```sh
cargo build --release -p tubao-nghien-app -p tubao-nghien-mcp
cargo build -p tubao-nghien-mcp    # test cửa sổ chạy chương trình này
cargo test -p tubao-nghien-core -p tubao-nghien-mcp -p tubao-nghien-app
```

Test cửa sổ chỉ chạy trên macOS.

## Giấy phép

MIT hoặc Apache-2.0, tuỳ bạn chọn, như GridCraft. Văn bản và ghi công nằm ở `vendor/gridcraft/` và
`packaging/`, và đi kèm trong từng gói cài.
