# Nghiên: kết quả vòng 4

Chặng 1 (lưới chỉ đọc) đã được soát. Chặng 2 (sửa, bộ gõ, lưu) xong phần code và test tự động, chưa thử tay. Ảnh ở `docs/shots/`.

## Chặng 1

Ca C là `.work/large/.work/d.xlsx`, 200.000 dòng x 20 cột. Cửa sổ 1400x900, scale 2, bản release.
"Máy rảnh": load 7–8, không có rustc nào chạy, màn hình đang tắt và khóa. "Máy bận": load 53–57, có build Rust khác ăn khoảng 6 nhân, màn hình sáng.

| Ca | Mốc | Máy rảnh | Máy bận |
|---|---|---|---|
| C cuộn 60 px/khung, p50 / p95 / max (3 lượt x 600 khung) | p95 < 8, max < 16 ms | 1,16–1,22 / 1,34–1,63 / 1,61–1,83 ms | 1,5–1,9 / **9,7–13,0** / **34–47** ms |
| C nhảy một trang/khung | không đặt | 1,48–1,56 / 1,71–2,10 / 2,10–2,47 ms | 2,0–2,7 / 11,4–15,4 / 36–77 ms |
| `txt.xlsx` cuộn 60 px/khung | không đặt | 0,34 / 0,37 / 0,46 ms | 0,42 / 3,5 / 24,8 ms |
| Sổ trống tới khung đầu | < 500 ms | 323 ms (1 lượt) | **1.237**, 426, 492 ms |
| C mở tới khi vẽ xong lưới | bench 2,97–2,99 s + 0,5 s | 2,92–3,05 s (cửa sổ ngoài màn hình) | 3,90–3,92 s (binary thật, tính từ lúc khởi động) |
| C RAM đỉnh (footprint / RSS) | < 1,1 GB | 571 / 613 MiB | 601–603 / 483–486 MiB |

- Đo cuộn là trọn `window.draw` trên luồng giao diện: dựng, bố trí, đưa vào scene. KHÔNG gồm GPU và hiển thị.
- Đạt mốc khi máy rảnh, không đạt khi máy bận.
- Chưa đo binary thật mở ca C lúc máy rảnh mà màn hình sáng: màn hình tắt thì macOS không cho cửa sổ vẽ, nên không có giờ hiện lưới.
- Không cần bộ nhớ đệm chữ riêng.

### Giới hạn đã biết
- Chưa vẽ, có dòng báo: biểu đồ, ảnh, hình, sparkline, slicer, control, chữ xoay, thu nhỏ cho vừa, căn giữa qua nhiều ô, viền chéo, thanh dữ liệu, bộ biểu tượng, sheet phải-sang-trái.
- Dòng báo về kiểu chữ và viền chéo soi ô của chính sheet; sheet trên 200.000 ô thì đoán theo bảng kiểu chung nên có thể báo thừa.
- Ctrl+mũi tên có thể dừng khác Excel quanh ô gộp; đi xuống qua ô gộp không nhớ cột.
- File có mật khẩu chỉ báo lỗi, chưa có chỗ nhập.
- Mới chạy trên macOS; Windows và Linux chưa build.

## Chặng 2

Sửa ô trong lưới và ở thanh công thức, bộ gõ, hoàn tác, B/I/U, chép/cắt/dán, kéo độ rộng cột, lưu ở luồng nền, hỏi khi chưa lưu. Ảnh 10 tới 13.

### Gõ
Ca C, bản release, từ khi phím vào tới khi `window.draw` xong, KHÔNG gồm GPU và hiển thị. Hai lượt: load 1 phút 6,5 và 119 (không có rustc nào chạy ở cả hai).

| Ca | Lần | p50 | p95 | max (ms) |
|---|---|---|---|---|
| Gõ một chữ trong ô đang soạn | 200 | 1,11 / 1,11 | 1,46 / 1,24 | 1,61 / 1,50 |
| Enter ở ô thường | 100 | 1,41 / 1,48 | 1,52 / 1,92 | 2,87 / 3,72 |
| Enter ở A1 (kéo theo tính lại) | 20 | 135 / 144 | 169 / 163 | 169 / 163 |
| Đang tính tổng cả bảng, gõ + Enter ở ô thường | 20 | 2,79 / 2,48 | 3,36 / 3,17 | 3,36 / 3,17 |
| Đang tính tổng cả bảng, gõ + Enter ở A1 | 20 | 136 / 135 | 149 / 152 | 149 / 152 |
| Chép cả bảng | 1 | 103 / 107 | | |

- Enter ở A1 làm cửa sổ khựng 135-170 ms vì tính lại chạy trên luồng giao diện.
- Ở hai ca đang tính tổng, 20/20 lần việc tính còn dở lúc ghi, và tổng cuối bằng tổng tính lại từ đầu. Trong bộ đo, việc nền không chạy song song với giao diện nên số này không gồm tranh CPU.
- Cuộn ca C đo lại: p95 1,43-1,55, max 1,80-3,96 ms. `txt.xlsx`: p95 0,54-0,60 ms (chặng 1 là 0,37).

### Bộ nhớ đệm của lưới
- Đo ở lõi: `SheetLines::of` ca C p95 0,014 ms, sheet 200.000 dòng cao riêng p95 0,53 ms (max 1,5). Dựng `Looks` và đọc một màn p95 0,14 và 0,19 ms.
- p95 dưới 1 ms nên để nguyên, không tối ưu.

### Bốn điểm phải xử lý
1. Chỗ cuộn nhớ theo `uid` của sheet; có test chèn, xoá, hoàn tác sheet.
2. Hai bộ nhớ đệm: số ở trên.
3. Ghi trong lúc đang tính tổng: tổng cũ bị huỷ và tính lại, có test khẳng định giá trị.
4. Mở, đóng, thoát đều hỏi khi chưa lưu; file đọc xong mà sổ cũ đã bị sửa thì hỏi. Có test cho từng câu trả lời.

### Chưa kiểm
- Màn hình máy đang khoá nên CHƯA chạy tay: bộ gõ thật (Telex của macOS, EVKey, UniKey), hộp hỏi lưu và hộp chọn file thật, nút đóng cửa sổ, Cmd+Q. Test gọi thẳng `EntityInputHandler` và hàm trả lời câu hỏi.
- Thoát từ Dock hoặc đăng xuất có thể không qua câu hỏi lưu; phần chưa lưu nằm trong bản khôi phục (xem mục cuối).
- Windows và Linux chưa build.

### Giới hạn đã biết
- Gõ `1,5`, `1.000.000`, `23/12/2026` ở ô General đều thành CHỮ, không tính được.
- Nặng hơn: `5/12/2026` thành ngày 12 tháng 5 (kiểu Mỹ) mà không báo gì.
- Chép vùng trên 2 triệu ô: dán trong Nghiên đủ, dán sang app khác chỉ có 2.000 dòng, 1.000 cột đầu (giới hạn của engine). App có báo.
- Chép chỉ đưa chữ ra ngoài, không kèm định dạng.
- Thanh công thức hiện một dòng, chỗ xuống dòng thành khoảng trắng.
- Sửa trong lúc lưu ra tên mới rồi hoàn tác về đúng bản đã lưu thì vẫn bị coi là chưa lưu: hỏi thừa, không mất dữ liệu.
- Không sửa được ô Python và ô thuộc mảng nhiều ô; app báo lý do.

## Chặng 3

AI sửa sổ đang mở qua MCP: binary `tubao-nghien-mcp` nối vào socket trong thư mục dữ liệu, chỉ có khi công tắc bật. Ảnh 14, 15.

### Giam quyền
- Công tắc mặc định tắt, không nhớ qua lần mở. Tắt, "Dừng AI", đổi sổ, đóng cửa sổ: xoá socket, cắt kết nối, lệnh đang xếp hàng không chạy. Tối đa 8 kết nối.
- `core/src/gate.rs` là danh sách CHO PHÉP theo lệnh và theo tên tham số (cả khoá lồng của `style`, `rule`); còn lại từ chối. Test duyệt đủ `Session::commands()`: lệnh mới của engine làm test đỏ cho tới khi được xếp vào một trong hai bảng.
- Chốt thứ hai: `ScriptSandbox` chặn mọi đọc/ghi file của engine trong lúc chạy lệnh AI. Test gọi thẳng bên trong cổng, không file nào sinh ra. Nó tính theo luồng nên không chặn lượt lưu nền; có test khi lệnh lỗi, khi panic, và khi chạy song song.
- `core/src/external.rs` so cây công thức trước và sau mỗi lệnh. Có thêm tham chiếu sổ khác, DDE, hàm gọi ra ngoài (`WEBSERVICE`, `IMAGE`, `RTD`, `CALL`, `HYPERLINK`, `CUBE*`…), hàm hay tên lạ, mã Python thì lấy lại cả lệnh. Có sẵn trong file thì để yên.
- Bản sao: một tên file trong `agent-files`, không ghi đè, không theo symlink; sổ đang mở không đổi đường dẫn, dấu chưa lưu. AI đọc được bản sao nên nó cũng không mang thư mục của sổ: header `&Z` in ra rỗng hoặc chỉ tên file (đã từng lọt ở PDF, có test).
- Hàm được dùng: mọi hàm engine biết, trừ danh sách gọi ra ngoài. Đã rà hết tên trong engine: chỉ `WEBSERVICE`, `HYPERLINK`, `CUBE*` ra ngoài, đều chặn. Tên engine không biết thì từ chối sẵn. Engine nâng cấp thì phải rà lại.
- Tên sheet do AI đặt không có `[ ] : \ / ? * | !`, để không giả dạng liên kết hay DDE.
- Người dùng đang soạn ô nào thì AI không đụng được ô đó. Nháp là công thức thì AI không chèn, xoá, dời ô, đổi tên hay xoá sheet, vì nháp sẽ trỏ sai ô.
- `CELL("filename")` trả `[ten.xlsx]Sheet1`, không có thư mục (KHÁC Excel). Mọi câu trả lời được lọc thư mục.
- Giá trị AI gửi: số `-1234.5`, `1e6`, ngày `2026-12-05`; mơ hồ (`5/12/2026`, `1,5`) thì từ chối kèm cách viết đúng.

### Tốc độ
Bản release, `d.xlsx` 4 triệu ô, load 15-21 (máy không rảnh). Đo trước ba sửa nhỏ cuối của `external.rs`, không đo lại.

| Lệnh AI | Riêng engine | Qua AI |
|---|---|---|
| Chèn một dòng ở đầu | 352 ms | 631 ms |
| Xoá dòng đó | 382 ms | 614 ms |
| Đọc 20.000 ô | 0,47 ms | 1,34 ms |
| Tìm cả sheet, không có | 1.349 ms | 1.363 ms |

- Chạy trên luồng giao diện nên cửa sổ khựng chừng ấy. Bước so công thức chiếm khoảng 244 ms của chèn/xoá; giảm được bằng cách chỉ duyệt ô có công thức, chưa làm.

### Kiểm
- `cargo build -p tubao-nghien-mcp`, rồi `cargo test -p tubao-nghien-core -p tubao-nghien-mcp -p tubao-nghien-app -p gridcraft-mcp`. Test `visual` nối qua binary relay thật nên cần dựng relay trước.
- CHƯA kiểm: nối từ một ứng dụng AI thật (Claude Desktop, Claude Code), bấm tay ba nút, Windows và Linux.

### Giới hạn đã biết
- "Dừng AI" không ngắt được lệnh đang chạy dở; lệnh đó xong rồi mới dừng, và hoàn tác được.
- Engine bản này không đọc `Workbook.region` khi nhập chữ, nên test chạy ở de-DE chưa chứng minh AI ghi đúng khi bật vùng Việt Nam. Có một kiểm tra đối chứng sẽ đỏ khi engine bắt đầu đọc vùng; lúc đó soát lại `range.fill`, `edit.replace`, ngày.
- File có sẵn `WEBSERVICE(A1)`: AI không thêm, chép hay sửa công thức đó nhưng vẫn đổi được A1 mà nó đọc, và sắp xếp có thể đổi dữ liệu nó đọc.
- Chép hoặc điền một ô có sẵn liên kết thì liên kết được nhân theo.
- `INDIRECT("[x.xlsx]S!A1")` là chuỗi nên không bị phát hiện.
- Giá trị `CELL("filename")` cũ do Excel lưu sẵn vẫn chứa đường dẫn tới khi tính lại; bị công thức cắt nhỏ thì lớp lọc không bắt được, và bản sao chép nguyên giá trị đó.
- Bản sao csv không khử ô chữ bắt đầu bằng `= + - @`.
- `formulas.evaluate` và công thức nặng chạy hết rồi mới xét trần, nên AI có thể làm cửa sổ khựng lâu.
- Lệnh AI chờ tối đa 20 giây; bản sao lâu hơn, hoặc bị "Dừng AI" giữa chừng, vẫn được ghi xong.
- Lưu đúng lúc lệnh AI đang chạy: file có thể mở ra ở sheet của AI. Không mất dữ liệu.
- `edit.replace` thay một phần chữ có thể ghép ra dạng mơ hồ (`1x5` thành `1,5`).
- AI viết sai tên trong công thức thì bị từ chối, không ra `#NAME?`.
- Ảnh 01-13 chụp trước khi có ba nút AI.

## Bản khôi phục

Sổ có thay đổi chưa lưu được ghi riêng vào `<thư mục dữ liệu>/recovery/<id>/`; app chết thì lần mở sau có dải mời "Mở lại" / "Bỏ". Thiết kế: `docs/plans/vong-4-khoi-phuc.md`. Ảnh 20, 21.

### Cách chạy
- Ghi sau 30 giây kể từ thay đổi đầu tiên chưa có trong bản, và cách lần trước ít nhất 20 lần thời gian ghi. Không có gì mới thì không có hẹn giờ. Ghi ở luồng nền, không đổi đường dẫn, dấu chưa lưu, lịch sử, lượt AI.
- Bản mới có hiệu lực khi `info.json` được đổi tên vào chỗ; chết ở bước nào cũng còn một bản nguyên. Mỗi bản có khoá file: cửa sổ khác không mời, không xoá bản của cửa sổ đang sống.
- Xoá khi lưu xong hoặc chọn Không lưu, hiệu lực ngay cả khi app thoát giữa lúc đang ghi. Thoát từ Dock, đăng xuất: ghi nốt nếu lần ghi trước dưới 2 giây, hoặc sổ dưới 200.000 ô chưa ghi lần nào.
- Sổ mở lại luôn hỏi chỗ lưu. Gợi ý "tên cũ (khôi phục)" khi file gốc còn; chọn đúng file gốc thì ghi được. Không lưu được vào `recovery`.
- Sổ `.xlsm`, `.xltm` có bản khôi phục `.xlsm` để giữ macro.
- AI không mở, đọc, xoá được bản khôi phục; câu trả lời không mang đường dẫn.

### Kiểm
- Core 162 test đạt (1 bỏ qua sẵn), mcp 7, app 7, `visual: ok`; clippy ba gói sạch.
- Có ca SIGKILL thật: một tiến trình khác sửa sổ, ghi bản rồi bị giết; lúc nó sống không được mời, chết rồi mở lại đủ chữ, công thức, chữ đậm.
- Đo gõ, cuộn, RAM lúc đang ghi: xem mục Đo trong `docs/ket-qua-so-ngay-vi.md`. RAM đỉnh lúc ghi sổ 4 triệu ô từng là 1,8 GB, sau khi sửa bộ ghi còn khoảng 0,8 GB (mốc 1,1 GB).
- CHƯA thử tay thoát từ Dock và đăng xuất thật. Test gọi `App::shutdown`, là hàm macOS gọi tới khi app sắp kết thúc (đã đọc mã GPUI). Windows và Linux chưa chạy.

### Giới hạn đã biết
- Mất những gì sửa sau lần ghi cuối: thường tới 30 giây, sổ lớn thì lâu hơn (20 lần thời gian ghi).
- Chữ đang gõ dở trong ô, chưa Enter, không nằm trong bản khôi phục.
- Lịch sử hoàn tác không được giữ. Sổ gốc định dạng `.json` chỉ giữ phần xlsx chứa được, chưa kiểm mất gì.
- Đủ 16 bản cũ thì sổ mới không được ghi; app báo ở thanh trạng thái, không tự xoá. Nhiều cửa sổ cùng lúc có thể vượt 16 một chút. Lúc này, hoặc khi ghi lỗi, app thử lại theo nhịp, tức là có hẹn giờ quay lại.
- Test "lưu trong lúc đang ghi" chỉ kiểm kết quả cuối, không chứng minh được việc lưu đã chờ.

Kèm theo: bản sao do AI lưu từng lộ tên thư mục của sổ qua liên kết tương đối sang sổ khác (lỗi từ chặng 3), đã vá, có test.
