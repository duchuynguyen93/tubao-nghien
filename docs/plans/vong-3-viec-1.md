# Vòng 3, việc 1: chỉ mục tra cứu và *IFS

Đường dẫn tính từ `vendor/gridcraft/crates/`. Nguyên tắc: kết quả phải GIỐNG HỆT đường quét gốc, kể cả `#CIRC!`, lỗi, bit cuối của tổng.

## Luật an toàn: vùng đã yên (settled)
Trong một lượt tính, vùng (sheet, range) là "yên" khi:
- không `iterate`;
- không ô công thức/Python nào trong vùng còn nằm trong `pending`. `pending` vẫn chứa ô đang tính, ô chờ và ô bị bỏ dở, nên ô chưa xong luôn làm vùng chưa yên;
- không mảng tràn nào của lượt này (`spill_index.meeting`) chạm vùng.

Vùng yên thì đọc lại không tính thêm gì, nên chỉ mục = quét. Hai điều kiện đầu một khi đúng thì đúng tới hết lượt: nhớ kết quả ĐÚNG, còn kết quả SAI phải kiểm lại (dừng sớm ở ô pending đầu tiên). Điều kiện tràn kiểm ở MỖI lần dùng.
Lần đọc đầu của mỗi vùng vẫn quét như gốc; từ lần hai mới xét. Luật này chặt hơn "chỉ tính ô kết quả" trong bản giao việc, để không bỏ sót vòng lặp mà đường quét báo.
Vùng tràn đã lưu trong sheet từ trước (`sh.spill`) không đổi trong lượt, nên không cần cấm; đọc qua `range_values`/`cell_value` là đúng.

## A. `core/src/value.rs`
- `pub fn text_equal_key(s: &str) -> String` = gom `lowercase_chars(s)`, đặt cạnh `compare_text`. Bằng nhau khi và chỉ khi `compare_text` là `Equal` (tầng cuối quyết định, hai tầng đầu là hàm của cùng dãy ký tự).
- `pub fn number_equal_key(n: f64) -> Option<u64>`: bit của `round15` (đưa `round15` ra ngoài thành hàm riêng dùng chung với `compare_numbers`), ±0 thành 0, không hữu hạn thì `None`.
- Re-export như các hàm so sánh khác. Test: khóa bằng nhau <=> hàm so `Equal` trên mọi cặp: Đ/đ, Ư/ư, Ơ/ơ, Ánh/ÁNH, NFC/NFD, İ, ß, dấu bỏ qua (U+200C, U+0640), chữ số Ả Rập, chuỗi rỗng; số 0.1+0.2/0.3, ±0, số sát nhau quanh 15 chữ số (sinh ngẫu nhiên).

## B. `functions/src/index.rs` (mới, `pub`)
`LookupIndex`: dựng từ iterator giá trị theo vị trí; mỗi khóa giữ vị trí đầu và cuối.
- Khóa số: bit chính xác, ±0 gộp (đúng `lookup_equal`: `a == b`), KHÔNG dùng round15. Khóa chữ: `text_equal_key`. Khóa logic: bool. Các loại khác bỏ qua khi dựng.
- `find(&self, needle: &Value, wild: bool, reverse: bool) -> Option<Option<usize>>`; `None` ngoài = "không trả lời được, đi đường gốc": chữ có `has_wildcards` khi `wild`, số không hữu hạn, Error, Array. `Empty` tìm như số 0 (theo `needle()`).

`CriteriaIndex`: dựng từ một `Array` theo vị trí row-major.
- Bảng số: `number_equal_key` của ô số VÀ của ô chữ mà `parse_number_text` đọc được. Bảng chữ: dãy `lower_char` của ô chữ. Mỗi khóa giữ danh sách vị trí tăng dần (`Vec<u32>`).
- Chỉ trả lời cho `Criterion` có `Op::Eq` với `Operand::Number`, hoặc `Operand::Text` mà `tokenize` toàn `Tok::Char` (khóa = dãy ký tự của token, nên `~*` cũng dùng được). Còn lại `None`. Các kiểu trong `criteria.rs` giữ `pub(crate)`.
- Test: tập trả về == lọc bằng `Criterion::matches`, trên tích của nhiều tiêu chí x nhiều ô (số, chữ số " 7 "/"7"/"1/1/2020", có dấu, hoa thường, İ, rỗng, bool, lỗi, "=Ánh", "=7", "~*").

`pub fn ifs_indexed(name, args: &[Arg], index: &mut dyn FnMut(&Arc<Array>) -> Option<Arc<CriteriaIndex>>) -> Option<Value>` cho SUMIFS, COUNTIFS, AVERAGEIFS, MAXIFS, MINIFS, COUNTIF, SUMIF, AVERAGEIF. `None` = đường gốc.
- `None` nếu: số tham số sai; vùng không phải `Value::Array`; tiêu chí là Array; hình dạng lệch; `parse_arg` lỗi; không điều kiện nào dùng được chỉ mục. Một cặp dùng `parse_arg`, từ hai cặp dùng `parse_arg_truncated`, như gốc.
- Lấy danh sách ngắn nhất làm ứng viên, các điều kiện còn lại kiểm bằng `Criterion::matches` trên ô đó. Duyệt vị trí tăng dần.
- Phần gộp cuối (sum/avg/max/min/đếm, lỗi đầu tiên ở dòng khớp, `#DIV/0!`) phải DÙNG CHUNG hàm với `math/criteria.rs`: tách hàm nhận `Vec<f64>`/iterator, không chép lại công thức.

## C. `calc`
Host (trait trong `eval.rs`, mặc định trả `None`/`false`; `PassHost` cài đặt), thay cho `numeric_position`:
- `lookup_index(&mut self, sheet, table: RangeRef, keys: RangeRef) -> Option<Arc<LookupIndex>>`: `table` đã yên và đây là lần xin thứ hai trở đi cho `table`; chỉ mục nhớ theo (sheet, keys) nên nhiều bảng cùng cột khóa dùng chung. Dựng từ `range_values(keys)`. Trần tổng số ô khóa 4.194.304 mỗi lượt, tách khỏi trần khối.
- `criteria_index(&mut self, array: &Arc<Array>) -> Option<Arc<CriteriaIndex>>`: chỉ cho mảng mà `constant_block` đang giữ (nhận bằng con trỏ, như `indices` hiện nay). Dựng ở lần xin thứ hai.
- `constant_block` đổi tên `settled_block`: nhớ cả vùng có công thức theo luật yên. Kết quả "chưa yên" không được ghi thành cấm vĩnh viễn; quá trần thì cấm vĩnh viễn. Trần khối nâng lên 1.048.576 ô. Bỏ điều kiện cấm `spills` toàn cục, thay bằng luật chạm vùng.

Evaluator:
- Tách `area_value`: phần kiểm `MAX_CELLS` + `spend` riêng, phần đọc khối riêng, để đường hoãn không trừ `work` hai lần.
- Đường hoãn cho đối số 2 của VLOOKUP/MATCH/XMATCH trong `builtin`, và cho `l` trong `xlookup`: đối số là đúng một vùng nhiều ô và `lookup_index` trả `Some` thì trừ `work` như `area_value`, giữ (sheet, range, chỉ mục), chưa dựng mảng. Đánh giá tiếp các đối số sau. Trừ `work` lần hai theo số giá trị y như hiện nay. Rồi hỏi chỉ mục: trả lời được thì xong; không thì mới đọc khối (không trừ thêm) và gọi hàm gốc.
- Tổng `work` và thứ tự đánh giá đối số giống hệt gốc.
- Chế độ nhận: VLOOKUP đối số 4 đúng `FALSE`/số 0, đối số 3 là số nguyên trong 1..=số cột; MATCH đối số 3 đúng số 0; XMATCH 2 đối số, hoặc match_mode đúng 0/2 và search_mode vắng hoặc đúng 1/-1. `wild`: VLOOKUP, MATCH luôn true; XMATCH chỉ khi mode 2. Vùng khóa của MATCH/XMATCH/XLOOKUP là một cột HOẶC một dòng. VLOOKUP: cột đầu.
- Needle Array hoặc Error: đường gốc. Ô kết quả VLOOKUP đọc bằng `host.cell_value`.
- *IFS: gọi `ifs_indexed` ở chỗ `indexed_exact` đang đứng, sau khi đối số đã dựng xong (khối đã nhớ nên chỉ là chép Arc).
- Xóa `indexed_exact`, `numeric_position`, `indices` kiểu cũ.

## D. Test (`calc/src/recalc.rs`, `lookup_differential`)
- `SCAN_ONLY` phải tắt MỌI đường mới (settled_block, lookup_index, criteria_index).
- Bộ đếm `#[cfg(test)]` thread_local: trúng chỉ mục chữ, số, tìm ngược, vùng có công thức, *IFS, vượt trần khối (trần đặt được trong test). Cuối test khẳng định từng loại > 0.
- Mở rộng so ngẫu nhiên từng phần = toàn bộ = quét, so mọi ô: khóa chữ Việt (Đ/đ, Ư/ư, NFC/NFD), số thập phân gồm 0.1+0.2 và 0.3, chữ số "7", wildcard, ô trống; cột khóa là công thức; cột kết quả là công thức; trùng khóa với tìm ngược; vùng ngang; SUMIFS/COUNTIFS/AVERAGEIFS/MAXIFS/COUNTIF/SUMIF một và hai điều kiện, có lỗi trong cột cộng; mảng tràn chạm và không chạm vùng tra, tràn mọc ra hay mất đi giữa chừng.
- Vòng lặp: vùng tra chứa chính ô gọi; công thức trong bảng phụ thuộc kết quả tra. So cả danh sách `circular`. Thêm một lượt bật tính lặp.
- Test ngẫu nhiên phải xong trong khoảng 10 giây ở bản dev.

## Kiểm chứng
`nice -n 10 cargo test -j 4 -p gridcraft-core -p gridcraft-functions -p gridcraft-calc`, rồi `cargo clippy` cho ba crate đó: không thêm cảnh báo so với bd0bf92. Một cargo một lúc. Không thêm phụ thuộc. Không `unsafe`.

## Bổ sung sau khi phiên điều phối soát (2026-12-23)
Trạng thái: đã làm xong, số đo trong thông điệp commit và docs/ket-qua-vong-3.md (khi có).
- Luật "vùng đã yên" ở trên thay cho luật xét theo cột trong `giao-viec-vong-3.md`.
- Thêm ca đo "vùng mãi không yên": bảng tra có một ô công thức ở CUỐI bảng phụ thuộc vào kết quả tra. Không chậm hơn bản vòng 2 (`.work/bin/bench-v2`) quá 10%.
- Ca 100.000 x 10: ghi RAM đỉnh cạnh thời gian, vì trần khối tăng lên 1.048.576 ô.
- Số nghiệm thu đo lại lúc máy nhẹ, xen kẽ với `bench-v2`, ít nhất 3 lượt. Số ở load 350-900 chỉ để tham khảo.
- Xong việc 1: commit rồi nhắn phiên điều phối soát code.
