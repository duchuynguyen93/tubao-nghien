"""Round 3 cases next to gen_lookup_variants.py: a wide text-keyed table and text *IFS."""
import xlsxwriter as x
def book(name):
    return x.Workbook(f'.work/{name}.xlsx',{'constant_memory':True,'tmpdir':'.work','use_future_functions':True})
# 100,000 x 10 lookup table, 20,000 text-keyed formulas (two per row).
w=book('big'); s=w.add_worksheet('Data'); d=w.add_worksheet('DM')
for r in range(100000):
    d.write_row(r,0,[f'KH{r:06d}']+[r*c for c in range(1,10)])
for r in range(10000):
    s.write(r,2,f'kh{(r*7919)%100000:06d}')
    s.write_formula(r,3,f'=VLOOKUP(C{r+1},DM!$A$1:$J$100000,10,FALSE)')
    s.write_formula(r,4,f'=XLOOKUP(C{r+1},DM!$A$1:$A$100000,DM!$C$1:$C$100000,"",0,-1)')
w.close()
# *IFS over 20,000 rows: Vietnamese text key, then text key plus a numeric comparison.
names=['Đà Nẵng','Hà Nội','Thừa Thiên Huế','Cần Thơ','Bình Dương','Ứng Hòa','Ở Trọ','Quảng Ngãi']
w=book('ifstxt'); s=w.add_worksheet('Data')
for i in range(20000):
    r=i+1
    s.write_row(i,0,[f'{names[i%8]} {i%200}',3*r,f'{names[(i*7)%8].upper()} {(i*7)%200}'])
    s.write_formula(i,3,f'=SUMIFS($B$1:$B$20000,$A$1:$A$20000,C{r})')
    s.write_formula(i,4,f'=COUNTIFS($A$1:$A$20000,C{r},$B$1:$B$20000,">30000")')
w.close()
# A table that never settles: its last cell adds up every lookup in it, so it is being
# calculated while they run.
w=book('unsettled'); s=w.add_worksheet('Data')
for i in range(20000):
    if i==19999: s.write(i,0,'KHcuoi'); s.write_formula(i,1,'=SUM(D1:E2000)')
    else: s.write_row(i,0,[f'KH{i:06d}',i*3])
    if i<2000:
        s.write(i,2,f'kh{(i*7919)%20000:06d}')
        s.write_formula(i,3,f'=VLOOKUP(C{i+1},$A$1:$B$20000,2,FALSE)')
        s.write_formula(i,4,f'=XLOOKUP(C{i+1},$A$1:$A$20000,$B$1:$B$20000)')
w.close()
