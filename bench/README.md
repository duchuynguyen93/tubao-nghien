# Đo lõi

Chạy từ gốc repo. Dùng Python có xlsxwriter 3.3.7 và formualizer 0.18.0, ví dụ môi trường ảo vòng 1 với python -B. Các lệnh nặng trên Mac chạy qua nice -n 10. Giữ trên 15 GiB trống. Cargo chỉ chạy một tiến trình, 4 job.

1. Tạo .work/large/.work và results. Chép d.xlsx vòng 1 vào .work/large/.work/d.xlsx. Chép e.xlsx, f.xlsx vào .work/. Dành riêng .work/D.xlsx cho SUMIFS vì ổ Mac thường không phân biệt hoa thường. Mẫu [#4083](https://github.com/storytold/gridcraft/issues/4083) để ở .work/issue4083.xlsx và chỉ mở qua ca E.
2. Chạy `python -B bench/gen.py`, `python -B bench/reference.py A B BX BM D`. Dùng thư mục làm việc mới để tránh trộn kết quả cũ.
3. `cargo test -j 4 --workspace --no-fail-fast`, `cargo build --release -j 4 -p nghien-bench`. Muốn đo gốc với cùng harness, dùng bản sao workspace với vendor/gridcraft tại commit 721ae07. Giữ nguyên tệp kết quả đã commit khi chạy lại bằng thư mục riêng.
4. `python bench/run.py base oracle e f A B BX BM C D E`, lặp lại với lõi sửa và nhãn fast. Trên Mac wrapper lấy sample cho bản gốc và time -l cho cả hai. Binary Rust nhận từng mã ca độc lập. `python bench/report.py base fast` đọc log Mac. CPU, RAM là toàn tiến trình. `python bench/compare.py` so từng ô và ghi các dòng lệch. `python bench/audit.py` xem ZIP e/f.
5. Riêng kiểm Excel trên Mac cần thông báo trước khi bật cửa sổ. `python bench/excel.py oracle edited-e edited-f` dùng bản sao tên ngẫu nhiên, kiểm đường dẫn, chỉ tính worksheet mẫu. Nếu lỗi, giữ log và không coi bản chưa tính là đáp án.
6. Vòng 3: `python -B bench/gen_lookup_variants.py`, `python -B bench/gen_round3.py`. Cất từng binary vào `.work/bin/<tên>`, rồi `CAP=60 bench/ab.sh 3 <bản cũ> <bản mới> -- txt calc C` để đo xen kẽ, có ghi load và RAM đỉnh. CAP là trần giây mỗi lượt.
