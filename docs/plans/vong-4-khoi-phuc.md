# Bản khôi phục

Việc giao 28/12/2026. App chết, tắt máy, thoát từ Dock thì lần mở sau lấy lại được phần chưa lưu.

## Trên đĩa
`<data>/recovery/<id>/` (0700), id = `<pid>-<nano giây>-<số đếm>`:
- `lock`: `File::try_lock` (std), cửa sổ sống giữ suốt. Tiến trình chết thì hệ điều hành nhả.
- `book-<n>.xlsx` (0600). Là `book-<n>.xlsm` khi sổ gốc có đuôi xlsm/xltm, vì ghi ra xlsx thì engine bỏ macro VBA.
- `info.json` (0600): `{file, name, original, saved_at}` (giây Unix). Đổi tên `info.json` là lúc bản mới có hiệu lực: ghi
  `book-<n+1>` xong → ghi `info.json.tmp`, sync, rename → xoá `book-<n>`. Chết ở bước nào cũng còn một bản trọn vẹn.

"Bỏ" phải còn hiệu lực dù app thoát giữa lúc đang ghi: trước khi xoá gì, tạo file `dropped`. Thư mục có `dropped` không bao giờ
được mời; lần quét nào khoá được thì dọn. `*.sctmp` (file tạm của engine) không phải bản sao, khoá được thì xoá.

Đọc một thư mục: có `info.json` đọc được → một bản. Không đọc được `info.json` nhưng có `book-*` → vẫn là một bản, tên
"không rõ tên", giờ theo file. Không có `book-*` lẫn `info.json` → không có gì để mất; khoá được thì dọn.

## Core: `recovery.rs`
- `Shelf { dir }`: `Shelf::of(data_dir)`; `offers() -> Vec<Offer>` mới nhất trước, bỏ thư mục đang bị khoá;
  `count()` đếm thư mục có bản, kể cả đang khoá; `holds(path)`: path nằm trong `recovery/` (so cả đường dẫn đã resolve,
  file chưa có thì resolve thư mục cha).
- `Offer { id, info, slot }`: giữ khoá trong lúc đang được mời. `open(&self) -> Result<Book>`.
- `Slot` (Arc bên trong, Clone, Send): một thư mục và khoá của nó.
  - `Slot::new(&Shelf) -> Result<Slot, Refused>`; đủ 16 thư mục có bản → `Refused::Full`.
  - `write(job, seq) -> Result<(), String>`: khoá `writing` suốt lúc ghi sổ; `seq` cũ hơn bản đã ghi thì bỏ qua;
    khoá `state` chỉ quanh bước đổi `info.json`. Slot đã `drop_copy` thì không đổi tên gì nữa và dọn file vừa ghi.
  - `drop_copy()`: không chờ lượt đang ghi. Tạo `dropped` trên đĩa, rồi xoá `info.json`, rồi `book-*`, rồi thư mục nếu xoá được.
- `Book::recovery_job() -> SaveJob`: workbook nhân bản nông với `source_path` chỉ còn tên; `own_path`, `read_only_source` = None.
  `source_dir` của bản nhân đặt thành thư mục đích để engine không viết lại liên kết tương đối; lúc mở lại đặt về thư mục gốc.
  KHÔNG gọi `Book::saved`.
- `Offer::open`: KHÔNG qua `file.open` (nó tính lại với đường dẫn bản khôi phục). Đọc byte, `engine::io::open_bytes(tên cũ, bytes)`, đặt
  `source_path` = tên cũ và `source_dir` = thư mục gốc trên workbook TRƯỚC, rồi `DocState::new(wb, None, tên cũ, Trust::FromFile)`.
  Cảnh báo nhập của engine đưa vào `ui_requests` như `file.open`. `saved` = một `Arc` khác (thành chưa lưu), `book.origin = Some(Origin { id, name, original })`.
  `Book::saved` thành công với file của sổ → `origin = None`.
- `Rhythm`: thuần, nhận giờ từ ngoài. `changed_at`, `ended_at`, `took`. `due() = max(changed_at + 30s, ended_at + 20*took)`.
- `agent.rs::folders`: thêm `wb.source_dir` và thư mục `recovery` (cạnh `agent-files`), vì sổ mở lại không có `path` để suy ra thư mục.

## App: `recovery.rs`
- `Copies { slot, covered: Weak<Workbook>, rhythm, timer, writing, seq, epoch, problem, offers, opening, dropping }`.
- `cx.observe_self` → `watch()`: so con trỏ, không làm gì khi sổ sạch hoặc đúng bản đã ghi. Không dựa vào render vì cửa sổ
  bị che thì không vẽ. Có thay đổi thì hẹn MỘT lần đúng `due()`; không có hẹn giờ quay vòng.
  Bản vừa mở lại coi như đã có trong bản khôi phục (`covered`), không ghi lại vô ích.
  Đồng hồ: `cx.background_executor().now()/timer()`; riêng `took` đo bằng `Instant` thật trong lượt ghi.
- Tới giờ: đang lưu thật thì thôi, `finish_save` gọi lại `watch()`. Xong lượt ghi: `epoch` đổi (đã lưu hay đổi sổ trong lúc ghi) → bỏ bản đó.
- Lưu thật trong lúc đang ghi bản khôi phục: `is_saving` thành true ngay, việc lưu chờ lượt ghi xong rồi mới chạy.
- Xoá bản: `finish_save` thành công với file của sổ (bản khôi phục luôn cũ hơn hoặc bằng bản vừa lưu); `proceed` Close/Quit;
  `should_close` khi Go; `install`. KHÔNG xoá ở `After::Choose`: hộp chọn file có thể bị huỷ, sổ cũ vẫn còn.
- `install`: sổ có `origin` thì slot của bản được mời thành slot của cửa sổ. Bản cũ còn tới khi lưu hoặc bỏ, bản mới thay nó tại chỗ.
- `cx.on_app_quit` (đồng bộ trong closure): không phải đang đóng, sổ chưa lưu, chưa có trong bản, và (`took` < 2 s, hoặc chưa ghi lần
  nào và sổ có dưới 200.000 ô) → ghi.
- Dải mời: dưới thanh công cụ, một bản một lần. "Mở lại" đọc nền rồi `leave(After::Replace)`; huỷ thì lời mời còn nguyên.
  "Bỏ" → `Question::DropCopy`, trả lời xong mới xoá. Đọc lỗi thì báo, dải còn.
- `Full` hay lỗi ghi: một dòng riêng ở thanh trạng thái (như `missing_line`), không dùng `message` vì phím nào cũng xoá nó.
- So file bằng danh tính, không so chuỗi: resolve cả hai khi có trên đĩa (hoa thường, NFC/NFD, symlink).
- Lưu: lần đầu luôn hỏi chỗ. `start_save` từ chối đích nằm trong `recovery/`. Người dùng tự chọn đúng file gốc trong hộp lưu thì cho ghi
  (hệ điều hành đã hỏi thay thế; phiên điều phối chỉnh 28/12). Gợi ý: thư mục gốc, tên cũ; file đó còn thì
  "`<tên> (khôi phục).xlsx`" để Enter vội không đè.

## Test
Core: từng ý của `Slot`, `Shelf`, `Offer`, `Rhythm`; chết giữa chừng (bỏ dở ở từng bước); hai khoá; 16 bản; hỏng; xlsm; liên kết tương đối;
không đổi path/dirty/version/undo/lượt AI; AI không chạm tới và câu trả lời không lộ thư mục.
Cửa sổ (`cases/recovery.rs`): nhịp bằng `advance_clock`; lưu, Không lưu, huỷ; huỷ hộp chọn; dải mời, Bỏ, Mở lại, hỏng; từ chối recovery, cho ghi file gốc; quit.
Bỏ rồi chết giữa lúc ghi: không được mời. Chết trong lượt ghi đầu (chỉ có `.sctmp`): không được mời. `Sổ.xlsx` và `sổ.xlsx`, symlink.
Quit trong test: `cx.shutdown()`. Thoát từ Dock và đăng xuất thật: thử tay.
SIGKILL: test `visual` tự chạy lại chính nó với `--victim <data>`, cửa sổ ngoài màn hình, trong lúc nó sống thì cửa sổ cha không thấy lời mời, `Child::kill`, rồi thấy và mở lại đủ dữ liệu.
Dải mời chiếm chỗ mà `Scene::shot` soi màu (4 px trên lưới, mép phải): để nền mép phải đúng `0xf6f6f7`.
Đo: `examples/recovery.rs`, luồng thật ghi liên tục trong lúc đo gõ và cuộn. Ghi kèm: thời gian ghi, RSS đỉnh lúc
ghi (mốc chặng 1 là 1,1 GB), Cmd+S giữa lúc đang ghi bị chậm bao lâu, phần chạy trên luồng giao diện để bắt đầu một lượt ghi, load.
