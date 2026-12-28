# GridCraft v0.20.0 trước tối ưu

Commit upstream fc9fd456. 2.619 test gốc đạt, 0 lỗi, 5 test upstream đánh dấu ignored. cargo tree không có egui, eframe hay winit. Test bổ sung #5294 tái hiện được lỗi A1 = 3 sau khi F1 chuyển 1 → 2, Calculate Now cho 1.

## Phương pháp

M1 Pro 16 GB. Bản release thin LTO, nice 10, Cargo 4 job. Mỗi ca một tiến trình, mỗi ca mở một lần. Load một phút tại thời điểm bắt đầu, chưa đạt điều kiện dưới 8. Có lấy mẫu CPU và có lúc build test #5294 cùng lúc. Đọc gồm đọc byte và open_bytes. Mở gồm đọc và DocState::new tính lại toàn bộ, không dùng cache kết quả Excel. Wall và CPU của cả tiến trình gồm cả ghi TSV, giải phóng và các lượt sửa nếu có. RSS đỉnh từ time -l. Số liệu tạm.

- A và B tra khóa số hoán vị bằng bước 7919, bảng trả 3 lần khóa. A 20.000 dòng trên 2.000 khóa, B 100.000 dòng trên 20.000 khóa. Mỗi dòng một VLOOKUP và một IF(ISBLANK(VLOOKUP),0,VLOOKUP), khớp chính xác. BX dùng XLOOKUP, BM dùng INDEX + MATCH.
- C là d.xlsx vòng 1, 200.000 × 20. Sửa A1 bằng số 2 đến 21 rồi S12345 bằng dãy đó, qua Session::execute. Kiểm ô sửa và T1, T100000, T200000 ngoài khoảng đo mỗi lượt. p95 lấy lượt thứ 19 sau sắp tăng. Trung vị / p95 / max (ms) của A1 là 1056,31 / 1608,47 / 2086,41, S12345 là 0,207 / 4,532 / 261,519. Loại lượt nhầm d.xlsx với D.xlsx trên ổ không phân biệt hoa thường, chạy lại trong thư mục riêng.
- D gồm 20.000 SUMIFS và 20.000 COUNTIFS trên 20.000 dòng, lặp 200 khóa. E là [mẫu công khai #4083](https://github.com/storytold/gridcraft/issues/4083), chỉ đọc qua engine với Trust::FromFile.

## Profiler

sample của macOS, 5 giây, chu kỳ 5 ms. A có 457 mẫu đỉnh stack ở PassHost::range_values, 138 ở duyệt cây BTree, 19 ở lookup_equal. B tương ứng 617 và 101 ở hai nhóm đầu. Chi phí lớn là dựng lại mảng mỗi lần, nên chỉ tăng tốc so sánh sau khi đã dựng mảng vẫn phải trả chi phí này. C lấy mẫu lúc mở, read_sheet 110 và CellStore::set 56, chưa suy ra nguyên nhân chậm khi sửa từ mẫu mở.

## Số đo

| Ca | Load 1p | Đọc (s) | Mở và tính (s) | Wall (s) | CPU user+sys (s) | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| A | 177.8 | 0.731 | 5.466 | 5.51 | 4.12 | 125.0 |
| B | 109.9 | 2.187 | 482.625 | 482.89 | 325.79 | 565.6 |
| BX | 79.7 | 2.055 | 452.681 | 452.96 | 263.77 | 543.3 |
| BM | 371.9 | 2.318 | 835.836 | 840.11 | 332.47 | 656.3 |
| C | 125.9 | 6.846 | 7.499 | 31.63 | 23.91 | 1705.0 |
| D | 442.4 | 0.474 | 105.849 | 106.16 | 70.90 | 115.4 |
| E | 335.5 | 8.760 | 549.889 | 551.43 | 315.53 | 727.9 |

BM có 367 mẫu đỉnh stack range_values, D có 549, Criterion::matches chỉ 59. E có 326 ở range_values. Lần ghi ban đầu E đã chạy hơn 300 giây, sau đó cập nhật số cuối từ cùng tiến trình gốc. Mẫu E không chạy macro hay chuyển sang công cụ khác.
