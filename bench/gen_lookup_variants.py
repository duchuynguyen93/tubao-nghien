import xlsxwriter as x
N,M=20000,5000
for name,txt,rng,calc in [('num',0,f'$A$1:$C${M}',0),('txt',1,f'$A$1:$C${M}',0),('numcol',0,'$A:$C',0),('txtcol',1,'$A:$C',0),('calc',0,f'$A$1:$C${M}',1)]:
    w=x.Workbook(f'.work/{name}.xlsx',{'constant_memory':True}); s=w.add_worksheet('Data'); d=w.add_worksheet('DM')
    k=lambda i: f'KH{i:05d}' if txt else i+1
    for r in range(M):
        d.write_row(r,0,[k(r),r*2])
        d.write_formula(r,2,f'=B{r+1}*3') if calc else d.write(r,2,r*6)
    for r in range(N):
        s.write(r,2,k((r*7919)%M))
        for c in (3,4): s.write_formula(r,c,f'=VLOOKUP(C{r+1},DM!{rng},{c-1},FALSE)')
    w.close()
