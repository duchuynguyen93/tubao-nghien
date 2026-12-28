# Nghiên · Kết quả vòng 3

Việc 1 (tra cứu) và việc 2 (kho ô) xong. **Việc 3 (Excel thật) chưa làm**: còn chờ người dùng xác nhận cửa sổ Excel không kẹt hộp thoại. Vẫn chỉ có lõi và bộ đo, chưa có giao diện và MCP.

## Mốc nghiệm thu

M1 Pro 16 GB, bản release, "vòng 2" là binary cuối vòng 2, chạy xen kẽ 3 lượt trừ khi ghi khác. Máy dùng chung nên load không ổn định. Log: [round3-final](../results/round3-final.txt), [đo lại](../results/round3-remeasure.txt), [vòng 2 ca chậm](../results/round3-v2-slow.txt).

| Ca | Vòng 2 | Vòng 3 | Mốc | Load | Kết quả |
|---|---:|---:|---:|---|---|
| Khóa số, vùng cố định (`num`) | 0,33–0,36 s | 0,30–0,32 s | < 1 s | 34–60 | Đạt |
| Khóa số, cả cột (`numcol`) | 0,33 s | 0,29–0,30 s | < 1 s | 34–60 | Đạt |
| Khóa chữ, vùng cố định (`txt`) | 3,8–5,9 s | 0,31–0,42 s | < 1 s | 23–80 | Đạt |
| Khóa chữ, cả cột (`txtcol`) | 3,8–7,0 s | 0,30 · 0,36 · **1,32 s** | < 1 s | 22–94 | Đạt khi đo lại, có một lượt vượt mốc |
| Khóa số, bảng có cột công thức (`calc`) | 10,8–20,7 s | 0,32–0,82 s | < 1 s | 22–188 | Đạt |
| SUMIFS/COUNTIFS (`D`) | 5,0–9,0 s | 0,34–0,51 s | < 1 s | 24–227 | Đạt |
| Bảng 100.000 x 10, 20.000 công thức khóa chữ | 126 s (1 lượt, load 159) | 0,88–0,89 s, 175 MiB | < 3 s | 30–32 | Đạt |
| C sửa A1, p95 | 505–537 ms | 146–160 ms | < 300 ms | 33–56 | Đạt |
| C sửa ô thường, p95 / max | 1,4–1,6 / 129–143 ms | 0,16–0,29 / 0,25–0,33 ms | < 5 / < 30 ms | 33–56 | Đạt |
| C RAM đỉnh | 2.922–3.285 MiB | 698–699 MiB | < 1 GB | 33–56 | Đạt |
| Test toàn workspace | 2.621 đạt | 2.637 đạt, 0 lỗi, 5 bỏ qua có sẵn | không thêm lỗi | | Đạt |

- **`txtcol` 1,32 s:** lượt này rơi đúng lúc load nhảy từ 80 lên 112. Lượt đo lại: 6 lượt ở load 49–57 đều 0,30–0,33 s, nên coi là nhiễu do tải máy. Cả nhóm sáu ca đầu bảng khi đo lại đều dưới 1 s, chậm nhất là một lượt `calc` 0,78 s.
- RAM ca C đo lúc load 143–155 chỉ 575–584 MiB. Bảng ghi số cao hơn, đo lúc máy nhẹ hơn.
- So riêng kho ô, bản sau việc 1 với bản cuối, [3 lượt xen kẽ](../results/round3-store-ab.txt) ở load 217–376: sửa A1 p95 642–846 → 179–210 ms, sửa ô thường max 125–172 → 0,18–0,24 ms, RAM 2.616–2.943 → 699 MiB.
- Không nhắn phiên khác ngừng build trước khi đo. Load dao động từ 22 tới 449 trong lúc đo.
- p95 lấy từ 20 lần sửa mỗi ô, nên thực chất là giá trị lớn thứ nhì.

Ca ngoài mốc:

| Ca | Vòng 2 | Vòng 3 | Load |
|---|---:|---:|---|
| SUMIFS/COUNTIFS khóa chữ, 20.000 dòng | 251 s (1 lượt, load 171) | 0,41–0,42 s | 30–32 |
| Bảng tra không bao giờ "yên" (yêu cầu không chậm hơn quá 10%) | 3,0 s | 1,40 s | 33–60 |
| C mở file | 3,6–3,7 s | 2,97–2,99 s | 33–56 |
| E · #4083 (1 lượt) | 30,2 s, 1.229 MiB | 10,0 s, 824 MiB | 336–426 |

## Việc 1: tra cứu và *IFS

- Chỉ mục băm cho VLOOKUP, MATCH, XMATCH, XLOOKUP khớp chính xác: khóa số, chữ, logic, tìm xuôi và ngược. Khóa băm dùng chung hàm gấp hoa thường với phép so gốc. Wildcard và chế độ gần đúng vẫn đi đường cũ.
- SUMIF(S), COUNTIF(S), AVERAGEIF(S), MAXIFS, MINIFS điều kiện bằng: nhóm một lần rồi tra. Phần cộng gộp dùng chung hàm với đường cũ.
- **Luật "vùng đã yên"** thay cho luật xét theo cột trong bản giao việc (phiên điều phối đã đồng ý): chỉ dùng chỉ mục khi mọi công thức trong cả vùng tra đã tính xong và không mảng tràn nào của lượt chạm vùng. Chặt hơn, để `#CIRC!` vẫn báo đúng như cũ.
- Trần ô nhớ tạm tăng từ 262.144 lên 1.048.576 ô mỗi lượt, cộng tối đa 4.194.304 ô khóa.

## Việc 2: kho ô và RAM

- Ô nằm theo khối 64 dòng x 1 cột, mỗi khối một `Arc`. Sửa cột T chỉ chép khối của cột T. API công khai, thứ tự duyệt và JSON lưu không đổi. Ngân sách undo của engine không đổi; hàm ước lượng giờ chỉ tính khối không còn dùng chung.
- Không nén ô chỉ có số: API trả `&Cell`, và không cần để đạt mốc.
- Tách byte bằng `malloc_history` ở ca C sau khi mở, tổng 417 MB còn sống: kho ô khoảng 230, công thức và AST khoảng 95, còn lại chủ yếu là đồ thị phụ thuộc. Mỗi lần sửa A1, lịch sử undo giữ thêm khoảng 11 MB (ước từ số khối bị chép). AST không phải phần lớn nên **không làm AST dùng chung**.
- Đỉnh 2 GB thật ra do bộ đọc xlsx gom mọi dòng thô trước khi đổi thành ô. Đã sửa ở `xlsx/src/sheet_read.rs` để đổi ngay từng dòng, ngoài phạm vi `store.rs` ban đầu nhưng cần để đạt mốc. Không sửa craft-libs.

### Chỗ khác kho cũ
- `diff` bỏ qua khối dùng chung, nên một ô NaN không đổi trong khối chung không còn bị báo khác. Bản cũ báo nếu dải đã bị chép.
- `iter_range` và `row` với vùng ngược trả rỗng thay vì panic.
- File JSON hỏng có một ô nằm ở hai dải: hai bản gộp thành một ngay lúc đọc, nên `rebuild` đếm một ô ngoài lưới bị lặp là 1 thay vì 2.
- `retained_bytes_against` cho số khác vì cách lưu khác. Sau khi chèn hoặc xoá cột, số này cao hơn thực tế vì so theo vị trí.
- `take_range` gộp hai đường cũ thành một, kết quả không đổi.

## Độ đúng

- Đầu ra giống từng byte với vòng 2 ở 14 ca: num, numcol, txt, txtcol, calc, D, bảng 100.000 x 10, SUMIFS chữ, vùng không yên, A, B, BX, BM, oracle. Hai file e, f sửa B3 rồi lưu cũng giống từng byte.
- Tra cứu: so ngẫu nhiên có chỉ mục với quét, từng phần với toàn bộ, có chữ Việt (Đ/đ, Ư/ư, dấu dựng sẵn và tổ hợp), số thập phân, vùng công thức, mảng tràn, vòng lặp. Mặc định 120 bước, đã chạy [một lượt 400 bước](../results/lookup-differential-400.txt). Đặt `NGHIEN_LOOKUP_CASES`, `NGHIEN_LOOKUP_STEPS` để tăng. Ca vòng lặp chỉ so có chỉ mục với quét.
- Kho ô: 1.200 chuỗi x 40 thao tác trên kho cũ (giữ trong test) và kho mới, có snapshot sống, mép lưới, ngoài lưới, chèn/xoá dòng cột, JSON. Có hơn 1.000 lần quay về snapshot rồi sửa tiếp hoặc làm lại (undo/redo).

## Còn lại

- **Excel thật:** chưa chấm 300 công thức, chưa mở lại e/f sau sửa. Vì vậy "giống vòng 2" chưa có nghĩa là "giống Excel".
- Clippy của `gridcraft-xlsx` và `numfmt` đỏ sẵn từ bản gốc (hàm quá phức tạp). Không thêm lỗi mới.
- Bảng rất rộng mà rất thưa có thể duyệt chậm hơn kho cũ. Chưa đo.
- Chưa build Windows/Linux.
- Chưa có số ở load dưới 8.
