# Số và ngày kiểu Việt Nam: kết quả

28/12/2026. Thiết kế: `docs/plans/so-ngay-vi.md`. Ảnh 22 (kiểu Việt), 23 (kiểu Mỹ) trong `docs/shots/`.
Commit: `55e4c82` (đường dẫn cho AI), `7817194` (lõi), `5ddd578` (app).

## Đã có
- Mặc định kiểu Việt, nút đổi ở góc phải thanh trạng thái, nhớ trong `settings.json`. Đổi kiểu không đổi sổ, cờ chưa lưu, undo.
- Gõ, sửa, dán chữ, chép ra ngoài, thanh công thức, thống kê theo vùng. File, csv, bản khôi phục, AI luôn dạng chuẩn.
- Vùng là đối số của hàm và của bốn lệnh `cell.set`, `edit.paste`, `edit.copy`, `edit.cut`; AI không truyền được.
- AI đọc nội dung ô người dùng gõ nguyên văn; thư mục trong kết quả công thức và tham chiếu sổ khác hiện `[đã giấu thư mục]`, ghi lại thì bị từ chối.

## Kiểm
- tubao: core 180 (1 bỏ qua sẵn), mcp 7, app 7, `visual: ok`; clippy core, app sạch.
- vendor: core 66, numfmt 58, formula 51 (1 bỏ qua), engine 1.367 (1 bỏ qua), xlsx 513, mcp 25; 0 hỏng. Không sửa kỳ vọng test có sẵn.
- 6.000 ca ngẫu nhiên mỗi vùng: chữ trong ô sửa gõ lại ra đúng giá trị, mã định dạng, công thức.
- Cùng chuỗi lệnh AI ở hai vùng: câu trả lời và sổ giống nhau.

## Đo (bản release, cửa sổ 1400x900, scale 2)
Cuộn, 600 khung mỗi lượt, p95 của từng lượt:

| Sổ | Kiểu cuộn | vi-VN | en-US | Load 1 phút |
|---|---|---|---|---|
| 4 triệu ô số thường | 60 px/khung | 1,70 / 1,71 / 1,74 ms | 1,73 / 1,70 / 28,77 ms | 5,7-6,4 |
| | một trang/khung | 2,12 / 2,15 / 2,52 ms | 2,18 / 2,11 / 2,48 ms | |
| 1,2 triệu ô ngày, tiền, % | 60 px/khung | 1,69 / 1,71 ms | 1,69 / 1,69 ms | 11-12 |
| | một trang/khung | 3,14 / 3,14 ms | 3,11 / 3,08 ms | |

Hai vùng như nhau. Lượt en-US 28,77 ms có một khung 1,6 giây; hai lượt kia không có, ngay sau đó load lên 54 vì tiến trình khác. Hai lượt đầu ở load 20 không tính.

Bản khôi phục, sổ 4 triệu ô (`examples/recovery.rs`), ba lượt ở load 4,6-6,6. Mỗi loại thao tác rải trong 4 giây, ghi nối tiếp nhau, 5-6 lượt ghi xong trong lúc đo:

| p95 (khung chậm nhất) | Không ghi | Đang ghi |
|---|---|---|
| Gõ một chữ | 2,51-3,03 ms (5,0) | 2,35-2,50 ms (35,9) |
| Enter | 3,49-3,84 ms (6,6) | 2,69-2,87 ms (5,3) |
| Cuộn | 2,43-2,67 ms (27,8) | 2,33-2,36 ms (3,4) |

- Lần đo đầu dồn mẫu vào chưa tới 1 giây đầu của lượt ghi nên đã bỏ, thay bằng bảng trên. Ở load 46-54, lần đo cũ có p95 tới 12 ms, khung chậm nhất 107 ms.
- Bảng trên đo trước khi sửa RAM. Sau khi sửa, load 5,6-14: lúc đang ghi p95 gõ 1,98-3,95, Enter 2,14-4,29, cuộn 2,05-3,01 ms, khung chậm nhất 13,3 ms.
- Phần trên luồng giao diện khi bắt đầu ghi: dưới 0,01 ms. Một lượt ghi 2,5-3,2 giây, file 14,9 MB.
- Lượt ghi lâu hơn 2 giây nên sổ cỡ này không được ghi nốt lúc thoát.

### RAM lúc lưu, sổ 4 triệu ô

Đo bằng `tubao-nghien-core/examples/save_memory.rs`, mỗi kiểu một tiến trình mới, 6 lượt liền nhau. Mốc ca C của vòng 4: dưới 1,1 GB.

| RSS | Trước khi sửa | Sau khi sửa |
|---|---|---|
| Mở xong | 493-532 MB | 531 MB |
| Đỉnh lúc Lưu thật | 1.511-1.679 MB | 580-728 MB |
| Đỉnh lúc ghi bản khôi phục | 1.448-1.690 MB | 574-723 MB |
| Đỉnh lúc ghi, trong cửa sổ thật | 1.790-1.791 MB | 776-789 MB |
| Một giây sau khi ghi | 884-1.471 MB | 499-728 MB |

- Đỉnh footprint sau khi sửa (`/usr/bin/time -l`, một lượt ghi, gồm cả lúc mở file): 758 MB.
- Nguyên nhân: bộ ghi dựng mọi ô thành cấu trúc của `craft-xlsx`, 240 byte mỗi ô, 4 triệu ô là 960 MB, và giữ tới khi sinh XML xong. XML của trang 125 MB; nén thêm 14-16 MB. Phiên tạm và chép sổ không đáng kể. Bản khôi phục và Lưu dùng chung bộ ghi nên cùng bị.
- Đã sửa: sinh XML theo đợt khoảng 16.000 ô rồi bỏ. 25 sổ lưu bằng bản cũ và bản mới giống nhau từng byte (301 phần). Một lượt ghi 2,65-2,9 giây.
- RSS không về hẳn mức cũ ngay sau mỗi lượt vì macOS giữ lại vùng nhớ đã trả, nhưng không tăng dần qua 6 lượt, trước cũng như sau khi sửa.

## Giới hạn
- `TEXT`, `VALUE`, `DATEVALUE`, `"1,5"+0`: theo en-US ở cả hai vùng. Csv đọc và ghi như cũ.
- Chưa có tìm, thay, lọc cho người dùng nên chưa có chỗ áp vùng.
- `={1,2}` ở vi-VN là một số 1,2; hai cột viết `={1\2}`. `=ROUND(1,2)` hiểu kiểu Mỹ vì theo kiểu Việt thì thiếu đối số.
- Trong công thức ở vi-VN, số viết có dấu nhóm (`=B2+1.500`) bị từ chối, không ghi ô, kèm câu "1.500 không rõ là 1500 hay 1,5". Trước đó bị hiểu là 1,5 mà không báo. `+1.500+2.500` và công thức như vậy dán từ ngoài vào thành chữ.
- Ở vi-VN các chữ này giữ là chữ, không thành số: `0.123`, `1.000E+3`, `10:30:15.5`, `(1.000 ₫)`, tên tháng tiếng Anh. Dán số kiểu Mỹ từ ngoài vào thì đổi sang "Số kiểu Mỹ" trước.
- Mã `mmmmm` ra `t`. Vùng khác vi-VN và en-US chưa kiểm.
- `document.inspect` vẫn cắt tiêu đề cột bảng.
- Mã có `[$-409]` vẫn hiện tên tháng tiếng Việt (Excel hiện tiếng Anh).
- `5/12` hiện `5-Thg 12`. Dòng thống kê của ô ngày hiện số sê-ri, như trước.
- Nhiều cửa sổ: đổi kiểu ở một cửa sổ không đổi cửa sổ đang mở khác.
- Giấu thư mục chỉ chống lộ vô ý: AI cố tình vẫn moi được qua công thức, hoặc copy kết quả rồi dán thành giá trị.
- Chưa đối chiếu với Excel thật. Chưa thử tay. Chỉ chạy trên macOS.
