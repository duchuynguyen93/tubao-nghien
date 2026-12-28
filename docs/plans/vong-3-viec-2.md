# Vòng 3, việc 2: kho ô theo khối (64 dòng x 1 cột)

Chỉ thay ruột `vendor/gridcraft/crates/model/src/store.rs`. Mọi hàm `pub` của `CellStore` giữ nguyên chữ ký, thứ tự trả về và ngữ nghĩa. Phải đổi chữ ký thì dừng, hỏi.

## Cấu trúc
```
CellStore { bands: BTreeMap<u32, Arc<Band>>, len: usize }   // khóa = row / 64
Band      { cols: Vec<(u32, Arc<Block>)> }                   // tăng dần theo cột, tìm nhị phân
Block     { mask: u64, cells: Vec<Cell> }                    // ô của dòng bit b ở cells[popcount(mask & (1<<b)-1)]
```
Bất biến: không Block rỗng, không Band rỗng, `cells.len() == mask.count_ones()`. `len` = tổng số ô. So bằng nhau theo nội dung (derive).
Sửa một ô của snapshot đang chung: chép danh sách con trỏ của Band và đúng một Block. Các cột khác vẫn chung.

## Từng hàm
- `get`, `row`, `contiguous_value_run`: tra Block rồi thử bit. `get_mut`, `remove`: trượt thì KHÔNG được chép gì, kể cả khi Band hay Block đang chung.
- `set`: ô trống thì `remove`. Ô trống do `get_mut` để lại vẫn được lưu như cũ.
- `iter`, `iter_range`: đúng thứ tự dòng trước, cột sau, lười (không gom Vec trước). Trong một Band: lấy OR mặt nạ các Block trong khoảng cột, chỉ duyệt dòng có bit. Vùng một cột phải nhanh ngang duyệt thẳng Block.
- `used_range`: dòng từ OR mặt nạ của Band đầu/cuối, cột từ phần tử đầu/cuối mỗi Band. Ô ngoài lưới vẫn tính như cũ.
- `diff`: giữ đúng thứ tự cũ (theo Band: ô của `self` khác `other` theo dòng-cột, rồi ô chỉ `other` có). Bỏ qua Band chung và Block chung.
- `retained_bytes_against`: chỉ tính Band và Block mà `newer` không còn chung. Band không chung: `size_of::<Band>()` cộng 16 byte mỗi cột. Block không chung: 2 usize của Arc + `size_of::<Block>()` + `cells.capacity() * size_of::<Cell>()`, rồi phần Formula/Text/Array như cũ (chỉ khi Arc khác ô tương ứng ở `newer`). Không đổi ngân sách undo trong engine.
- Dời khối, dùng chung hai hàm nội bộ:
  - `take_block(rows, cols) -> Vec<Piece>`, `Piece { band, col, block: Arc<Block> }`: khối nằm trọn thì lấy nguyên `Arc`, khối nằm một phần thì tách theo mặt nạ. Band và Block không có ô nào trong vùng phải còn chung với snapshot.
  - `put_piece`: đích trống và không có ô trống trong mảnh thì đặt nguyên `Arc`; ngược lại ghi từng ô như `set` (ô trống xóa đích).
  - Dời cột = đổi khóa cột, không chép ô. Dời dòng = chia lại mảnh theo Band đích, `Vec::with_capacity` đúng số ô.
  - Phải lấy xong mọi mảnh rồi mới đặt, như bản cũ. Ô rơi ngoài lưới thì bỏ. Giới hạn vùng của từng hàm (tới u32::MAX hay chỉ tới mép lưới) giữ như bản cũ.
  - `delete_rows`/`delete_cols` dùng cùng cách. `take_range` trả về theo dòng-cột.

## Serde
JSON/định dạng lưu phải GIỐNG HỆT bản cũ: `{"bands":{k:{"rows":{r:{c:cell}}}},"len":n}`. Serialize viết tay, không dựng bản sao toàn kho. Deserialize qua kiểu phụ có hình dạng cũ rồi xếp ô theo dòng thật; ô trống và ô ngoài lưới giữ lại để `rebuild` xử lý và đếm như cũ. Không tin `len` và khóa band trong file.

## Test
- Chuyển nguyên kho cũ vào `model/src/store/old.rs`, `#[cfg(test)]`, làm đối chứng.
- So ngẫu nhiên kho cũ và mới: set/get/get_mut/remove/has/len/iter/iter_range/row/used_range/contiguous_value_run/diff/take_range/mọi shift/delete/rebuild/serde (chuỗi JSON bằng nhau, đọc chéo được), giữ vài snapshot sống và kiểm snapshot không đổi. Có tọa độ sát mép band (63/64/65), mép lưới, ngoài lưới, ô trống do get_mut để lại, cột thưa và dày.
- Test chung nhớ: sửa một cột thì mọi Block cột khác vẫn `ptr_eq`; get_mut/remove trượt không chép gì; dời cột giữ nguyên Arc của Block.
- Các test cũ giữ lại. Chỉ sửa chỗ đọc thẳng trường `bands`/`rows`, không nới điều kiện.

## Kiểm chứng
`cargo test -p gridcraft-model -p gridcraft-calc -p gridcraft-engine -p gridcraft-xlsx`, clippy cho gridcraft-model. Sau đó đo ca C, B; rồi mới xét phần RAM còn lại (AST, đồ thị, đọc file).

## Việc nhỏ kèm theo (phiên điều phối yêu cầu khi duyệt việc 1)
Trong `lookup_differential` (`calc/src/recalc.rs`):
1. Biến môi trường tăng số ca và số bước; chạy ít nhất một lượt 400 bước, ghi vào `results/`.
2. Ca có mảng tràn: thêm so từng phần với toàn bộ. Nếu lệch, kiểm bản gốc `721ae07` có lệch sẵn không trước khi kết luận.

## Bổ sung: đọc xlsx theo dòng (RAM đỉnh)
Đo bằng `malloc_history` ở ca C với kho mới: sau khi mở chỉ còn 417 MB sống (ô 224, AST khoảng 70, còn lại chủ yếu là đồ thị phụ thuộc). Đỉnh 2,0 GB là do
`read_sheet` (`xlsx/src/sheet_read.rs`) gom mọi `craft_xlsx::Row` vào `Vec` trước khi đổi thành ô. Vì vậy không làm AST tương đối.
- Gọi `read_craft_row` ngay trong hàm nhận dòng của `craft_xlsx::Package::sheet`, không giữ dòng nào. Muốn vậy phải tách quyền mượn:
  `craft_xlsx::Package` ra khỏi `cx.pkg`, truyền làm tham số riêng `craft: &mut craft_xlsx::Package<'_>` cho `read_sheet` và các hàm con cần nó. Không sửa craft-libs.
- Giữ nguyên hành vi: kiểm trần ô trước khi nhận dòng, thông báo lỗi, thứ tự cảnh báo.
- Đường "damaged: more than MAX_XML_NODES" và đường lỗi giữa chừng trước đây KHÔNG đụng vào `cx`. Nay phải trả `cx` về như trước khi đọc dòng
  (`cells`, `legacy_formulas`, `shared_formula_bytes`, `python`, cảnh báo mới, và mọi trường khác mà `read_craft_row` ghi). Có test cho cả hai đường.
