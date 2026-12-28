# Số và ngày kiểu Việt Nam

Giao 28/12/2026. Các quyết định 1-9 của bản giao giữ nguyên; đây là cách làm.

## Nguyên tắc: vùng là đối số, không phải trạng thái
- KHÔNG đặt `Workbook.region`, không thêm vùng vào `Session`. Phiên bản sổ là con trỏ `Arc<Workbook>` (cờ chưa lưu, undo, lượt AI, bản khôi phục), và
  `display::cell_text`, `input_to_cell` dùng chung cho AI, csv, lọc, sắp xếp. Vùng nằm trong đó là hỏng quyết định 2, 7, 8, 9.
- Thêm hàm `…_in(…, region)` cạnh hàm cũ. Hàm cũ giữ nguyên kết quả (gọi bản `_in` với `EN_US`, hoặc không đổi thân). Test vendor không sửa kỳ vọng.
- Lệnh engine chỉ nhận vùng qua tham số `region` của `cell.set`, `edit.paste`, `edit.copy`, `edit.cut`; tag lạ thì báo lỗi, vắng thì en-US.
  `gate.rs` không liệt kê tham số này nên AI không truyền được; có test không lệnh nào trong `ALLOWED` nhận `region`.

## Vendor
- `core/region.rs`: `VI_VN`, `lookup("vi")`. Tháng "tháng 1", tắt "Thg 1"; Chủ Nhật, Thứ Hai…; CN, T2…T7; SA/CH; `short_time` "hh:mm"; `#,##0 "₫"`.
- `core/parse/region.rs` (mới): `parse_input_in`, `starts_formula_in`. en-US chuyển thẳng hàm cũ. Vùng khác: kiểm chặt theo vùng, đổi sang chuỗi chuẩn rồi dùng lại
  hàm cũ cho số, phân số, giờ. Chỉ kiểm vi-VN.
  - Số trước, ngày sau. Nhóm: nhóm đầu 1-3 chữ số và không bắt đầu bằng 0, các nhóm sau đúng 3. `0.123`, `1.5`, `1.00`, `1.5%` là chữ.
  - Tiền: hậu tố `₫`, `đ`, có hay không dấu cách; tiền tố `$` như cũ. Tiền kèm % là chữ.
  - Ngày d/m/y với `/` hoặc `-`; dấu `.` chỉ khi đủ ba phần và năm bốn chữ số. `5/12` là năm nay, `12/2026` là tháng. Hai dấu khác nhau là chữ.
    Ngày không có thật (`1/13/2026`) là chữ, KHÔNG thử lại kiểu Mỹ. ISO vẫn nhận. Giờ 24h, SA/CH, AM/PM.
  - Mã định dạng trả về là mã chuẩn: ngày `m/d/yyyy`, ngày giờ `m/d/yyyy h:mm`, ISO `yyyy-mm-dd`, `#,##0`, `#,##0.00`, `0%`, `0.00%`.
- `numfmt`: `format_value_in`, `format_general_fit_in`. Truyền vùng qua từng token (dấu thập phân, nhóm, phần giây lẻ, tên tháng/thứ, SA/CH), không thay ký tự trên
  chuỗi kết quả vì sẽ đổi cả chữ trong ngoặc kép. Mã đúng bằng `m/d/yyyy` (14) và `m/d/yyyy h:mm` (22) hiện theo `short_date`, `datetime`; mã khác giữ thứ tự.
- `formula`: `FormulaLocale` thêm biến thể chỉ khác dấu (`;`, `,`, mảng `\` và `;`), tên hàm và TRUE/FALSE tiếng Anh. Soát mọi `== Es` và `Es` viết cứng.
- `display`: `format_in`, `cell_text_in`, `range_text_in`, `edit_text_in`.
- Nhập công thức: đọc kiểu vùng và kiểm số đối số; hỏng thì đọc kiểu Mỹ; cả hai hỏng thì báo lỗi của kiểu vùng.
  Bảng ghim: `=SUM(A1,B1)`, `=ROUND(A1,2)`, `=ROUND(1.5,2)`, `=ROUND(1,2)`, `=IF(A1>1,5,0)`, `=SUM(1,5,2)`, `=MAX(1,5)`=1,5, `=MAX(1;5)`=5, `={1\2;3\4}`.
- `edit_text_in`: chọn trong các ứng viên cái ĐẦU TIÊN đọc lại ra đúng giá trị, đọc bằng chính hàm mà `input_to_cell` dùng (kể cả luật ô %):
  ngày: chữ đang hiện, `short_date` + giờ, ISO, số sê-ri; ô %: `12,5%` rồi số thường (150% hiện `1.5` gõ lại thành 1,5% là lỗi có sẵn, hàm mới tránh);
  công thức: kiểu vùng, rồi kiểu chuẩn. Chữ giống số trong vùng thì thêm `'`.
- Copy: chuỗi trả cho hệ điều hành và `Clipboard.text` là một, nếu không copy rồi paste trong app thành dán chữ, mất công thức và định dạng.
- Ghi vào `VENDORED.md`.

## Core và app
- `Book.region` (của app, ngoài sổ), `set_region`; `Draft` giữ vùng lúc mở và ghi bằng vùng đó, nên đổi vùng giữa chừng không đổi nghĩa chữ dở.
- `settings.rs`: `<data>/settings.json`, `{"region":"vi-VN"}`, ghi tạm rồi rename, 0600; thiếu, hỏng, tag lạ thì vi-VN. `Config.region` do `main` đọc; test truyền rõ.
- Lưới, thanh công thức, dòng thống kê, hiện công thức: theo vùng. Đổi vùng phải bỏ mọi bộ nhớ đệm chữ đã vẽ.
- Nút ở thanh trạng thái, chữ là vùng đang dùng: "Số kiểu Việt Nam" / "Số kiểu Mỹ".
- Sổ, file, bản khôi phục, csv: không biết vùng.

## AI (quyết định 8)
| Lệnh | Chữ vào / ra | Vì sao luôn chuẩn |
|---|---|---|
| cell.set, range.setValues, range.fill, edit.replace | vào | `values::read` nhận dạng chuẩn, từ chối chữ mơ hồ; lệnh không có `region` |
| sheet.read, cell.get, edit.find | ra, so chữ | `cell_text`, `input_text` không nhận vùng |
| formulas.evaluate, home.conditionalFormat | công thức, ngưỡng vào | bộ đọc công thức chuẩn |
| data.filterBy, data.removeDuplicates, data.sort | so và trả chữ | `display` không nhận vùng |
| edit.copy, edit.paste, edit.pasteSpecial | clipboard riêng của AI | không có `region`; chữ copy không trả cho AI |
| edit.autoFill, edit.fillSeries | số vào | không đọc chữ theo vùng |
| data.validation, goal seek | | `DENIED` |

Test: chạy cùng một loạt lệnh AI ở hai vùng, câu trả lời và sổ phải giống nhau.

## Giấu đường dẫn (commit riêng, làm trước)
- Ô là hằng: trả nguyên văn. Công thức không có tham chiếu ngoài: chữ công thức trả nguyên văn.
- Công thức có tham chiếu ngoài, và mọi kết quả công thức: thư mục bị che bằng `[đã giấu thư mục]`, không xoá lặng lẽ. Tham số nào của AI chứa dấu này thì từ chối.
- Lỗi, metadata (tên, liên kết, chú thích…): lọc như cũ.

## Kiểm
Bảng ca gõ hai vùng; sinh ngẫu nhiên có hạt cố định cho đọc lại chữ sửa (gọi thẳng bộ đọc, vì `commit` bỏ qua chữ không đổi); lưu xlsx hai vùng rồi so nội dung; copy rồi paste
ô công thức đậm hiện `1,5`; năm nay lấy từ `current_year()`; đổi vùng không đổi con trỏ sổ, cờ, undo; ảnh hai kiểu có cột hẹp. `examples/scroll.rs` nhận vùng, chưa đo.

## Khác bản giao, giới hạn
- App chưa có tìm kiếm, lọc, thay thế cho người dùng nên quyết định 9 phần đó chưa có chỗ áp. Khi làm thì truyền `region`.
- TEXT, VALUE, DATEVALUE, `"1,5"+0` theo en-US. Csv như cũ.
- `=ROUND(1,2)` thiếu đối số theo kiểu Việt nên hiểu kiểu Mỹ.
- Bổ sung sau khi soát: không đọc kiểu Mỹ khi công thức có số viết nhóm như `1.500`; từ chối và chỉ cách viết.
- Giấu thư mục là chống lộ do vô ý. AI cố tình vẫn moi được từng mẩu qua công thức (`MID` của `FORMULATEXT`), hoặc copy kết quả rồi dán thành giá trị. Có từ trước.
- Tiêu đề cột bảng trong `document.inspect` chứa thư mục thì vẫn bị cắt như metadata.
