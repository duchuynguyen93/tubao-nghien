# Nghiên · Kết quả vòng 2

Đã ghim GridCraft v0.20.0 (fc9fd456) và craft-libs 8fa4db64. Chỉ làm lõi và bộ đo. Không có egui, eframe, winit trong cargo tree. Chưa build chéo Windows/Linux. Chi tiết nguồn và giấy phép trong [VENDORED.md](../vendor/gridcraft/VENDORED.md).

## Thời gian và bộ nhớ

Số tạm trên M1 Pro 16 GB, release. Không lượt nào có load một phút dưới 8. Hai lượt khác tải, có lúc biên dịch test hoặc lấy mẫu CPU cùng lúc. Không coi tỉ số thời gian là hệ số tăng tốc đảm bảo. Bảng đầu so bản gốc với bản đã sửa #5294 và thêm chỉ mục, trước thử nghiệm riêng về lưu ô. Mỗi ca mở một lần. Chi tiết [đo gốc](do-goc.md), [cách chạy](../bench/README.md), [log](../results/).

| Ca | Load gốc → mới | Mở + tính (giây) | CPU toàn tiến trình (giây) | RSS đỉnh (MiB) |
|---|---|---|---|---|
| A · VLOOKUP 20k | 177,8 → 197,4 | 5,466 → 0,550 | 4,12 → 0,51 | 125 → 127 |
| B · VLOOKUP 100k | 109,9 → 197,4 | 482,625 → 4,156 | 325,79 → 3,37 | 566 → 552 |
| BX · XLOOKUP | 79,7 → 203,8 | 452,681 → 3,067 | 263,77 → 3,01 | 543 → 609 |
| BM · INDEX + MATCH | 371,9 → 197,0 | 835,836 → 3,733 | 332,47 → 3,51 | 656 → 705 |
| C · 4 triệu ô | 125,9 → 178,4 | 7,499 → 9,064 | 23,91 → 34,68 | 1705 → 1445 |
| D · SUMIFS / COUNTIFS | 442,4 → 188,1 | 105,849 → 7,568 | 70,90 → 6,18 | 115 → 113 |
| E · #4083 | 335,5 → 155,6 | 549,889 → 46,885 | 315,53 → 23,77 | 728 → 807 |

## Thay đổi và độ đúng

- Mẫu CPU A/B/BM/D/E đều cho thấy đọc lại vùng là chi phí lớn. PassHost nhớ mảng hằng từ lần đọc thứ hai, tối đa 4.096 vùng và 262.144 ô mỗi lượt. Chỉ mục khóa số dùng cột đầu của đúng mảng thuộc sheet và vùng đó. Giữ vị trí đầu tiên, đồng nhất ±0. Không tái sử dụng vùng chứa công thức, Python, sheet có vùng tràn hoặc khi tính lặp. Tra chữ, wildcard, tìm ngược và chế độ ép kiểu phức tạp vẫn đi qua hàm gốc. Chưa tối ưu riêng khóa chữ.
- [#5294](https://github.com/storytold/gridcraft/issues/5294) tái hiện trên tag. Khi F1 đi từ 1 sang 2, INDIRECT đọc B2 trước khi xóa vùng tràn và A1 còn 3. Dò vùng cũ trước write_back để tính lại tham chiếu động cả khi lượt mới không còn vùng tràn. A1 giờ bằng 1 như Calculate Now.
- 10 bảng 48 dòng, 40 lần sửa mỗi bảng, so 432 ô mỗi bước theo ba đường tính từng phần, toàn bộ, và toàn bộ tắt cache/chỉ mục. 400 bước đạt. Có trùng khóa, lỗi, rỗng, số lưu dạng chữ, dấu tiếng Việt, wildcard, tìm ngược và vùng có công thức.
- Formualizer 0.18.0 làm đối chứng. A 40.000 ô, B/BX/BM mỗi ca 200.000, D 40.000. Không ô lệch trên 680.000 ô, cả với bản gốc lẫn quy luật sinh dữ liệu. Các tệp results/diff-*.tsv chỉ có tiêu đề. Không có bất đồng cần phân xử.
- Excel thật chưa chấm được. Đã thử open với POSIX file và lệnh open của macOS, chờ 60 lần mỗi lần 1 giây. Workbook không xuất hiện trong AppleScript, lỗi -2700 do bộ đo báo sau timeout. 300 kết quả của GridCraft trùng trước và sau theo TSV, không tính là khớp Excel. Chưa có danh sách sai so với Excel. Không dùng kết quả Formualizer thay cho Excel.
- e/f đã sửa B3 từ 10 thành 42 rồi lưu và kiểm ZIP. Không mất phần nào, 8 và 12 phần thay đổi. e giữ thẻ lọc, đóng băng, validation và định dạng có điều kiện. f còn chart, pivot, cache và ảnh. Excel không nhận diện được workbook khi thử mở lại cả hai, chưa biết có báo sửa hay pivot và biểu đồ có cập nhật đúng. Xem results/excel.log và results/roundtrip.txt.

## Bản cuối và mốc nghiệm thu

Sau chỉ mục, khi sửa A1, sample ghi 286 mẫu đỉnh stack ở CellStore::get_mut, 187 ở retained_bytes_against và 141 ở Calc::run. model/src/store.rs bỏ kiểm tra tồn tại hai lần trên band không chia sẻ, bỏ tra cell kế tiếp khi chỉ cần tính chi phí cố định của giá trị vô hướng. Không giảm dung lượng undo hoặc bỏ lưu lịch sử để đạt mốc.

Lượt ngay trước thay đổi kho ô ở load 342,1 cho C p95 A1 4591,58 ms, S12345 2,65 ms, CPU 28,37 s. Lượt sau ở load 60,8 cho 781,86 ms, 1,96 ms, CPU 17,39 s. Tải khác quá nhiều để kết luận. Đo lại nối tiếp binary gốc và cuối ở load gần nhau hơn cho bảng dưới.

| C · 20 lần sửa mỗi ô | Gốc, load 38,5 | Cuối, load 31,4 |
|---|---:|---:|
| A1 p50 / p95 / max (ms) | 959,43 / 1356,58 / 1753,65 | 1003,59 / 1527,20 / 1562,84 |
| S12345 p50 / p95 / max (ms) | 0,197 / 2,777 / 155,84 | 0,207 / 2,597 / 177,90 |
| Mở (s) | 9,443 | 6,392 |
| CPU toàn tiến trình (s) | 22,59 | 21,74 |
| RSS (MiB) | 1917,2 | 1986,7 |

Không chứng minh được sửa A1 nhanh hơn. p95 tăng trong lượt nối tiếp. Cả hai bản vẫn phải cập nhật 200.000 kết quả ở 200.000 hàng. CellStore giữ BTreeMap theo hàng trong 3.125 band 64 hàng dùng Arc. Khi undo còn giữ snapshot, ghi cột T trên mọi hàng làm sao chép cả các band chứa 19 cột hằng số. Ngoài 4 triệu ô còn có AST, đồ thị, kết quả tạm và lịch sử. Đây là phân tích mã và stack CPU, chưa tách số byte từng loại bằng heap profiler.

Lượt chạy lại bản cuối, cùng harness, gồm cả ghi TSV và lượt sửa C trong Wall.
| Ca | Load 1p | Đọc (s) | Mở và tính (s) | Wall (s) | CPU user+sys (s) | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| A | 47.5 | 0.663 | 0.774 | 0.81 | 0.52 | 125.4 |
| B | 47.5 | 2.157 | 3.284 | 3.4 | 3.18 | 574.6 |
| BX | 48.5 | 1.959 | 3.233 | 3.37 | 3.02 | 619.2 |
| BM | 55.0 | 2.323 | 3.597 | 3.75 | 3.48 | 661.5 |
| C | 31.4 | 5.937 | 6.392 | 28.31 | 21.74 | 1986.7 |
| D | 55.0 | 0.261 | 6.266 | 6.31 | 5.91 | 114.8 |
| E | 54.5 | 8.177 | 22.154 | 22.51 | 19.27 | 1229.3 |

| Mốc | Kết quả |
|---|---|
| A dưới 2 giây | Đạt ở lượt đo tạm, 0,774 s |
| C p95 A1 dưới 300 ms | Không đạt, 1527,20 ms |
| C p95 thường dưới 5 ms | Đạt ở lượt đo tạm, 2,597 ms, max 177,90 ms vẫn cao |
| C RAM dưới 1 GB | Không đạt, 1986,7 MiB |
| Không thêm lỗi test | Đạt. Gốc 2619 đạt, cuối 2621 đạt, đều 0 lỗi và 5 ignored sẵn. Hai test thêm là #5294 và so ngẫu nhiên. |

Cần đo lại khi load dưới 8, xử lý chi phí sao chép khi sửa toàn cột, kiểm cấp phát thực tế, hoàn tất oracle Excel và xác nhận hai file sau sửa. Dừng tại lõi, chưa có giao diện hay MCP riêng.
