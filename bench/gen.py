import xlsxwriter as x
for case in ('A','B','BX','BM','D'):
    w=x.Workbook('.work/'+case+'.xlsx',{'constant_memory':True,'tmpdir':'.work','use_future_functions':True})
    s=w.add_worksheet('Data')
    n,m=(100000,20000) if case.startswith('B') else (20000,2000) if case=='A' else (20000,20000)
    for i in range(n):
        r=i+1
        if i<m:s.write_row(i,0,[r if case!='D' else i%200,3*r])
        s.write(i,2,(i*7919)%m+1 if case!='D' else i%200)
        if case=='D':
            s.write_row(i,3,[f'=SUMIFS($B$1:$B${m},$A$1:$A${m},C{r})',f'=COUNTIFS($A$1:$A${m},C{r})'])
            continue
        q=f'VLOOKUP(C{r},$A$1:$B${m},2,FALSE)'
        if case=='BX':q=f'XLOOKUP(C{r},$A$1:$A${m},$B$1:$B${m})'
        if case=='BM':q=f'INDEX($B$1:$B${m},MATCH(C{r},$A$1:$A${m},0))'
        s.write_row(i,3,['='+q,f'=IF(ISBLANK({q}),0,{q})'])
    w.close()
w=x.Workbook('.work/oracle.xlsx',{'use_future_functions':True})
s=w.add_worksheet('Data')
s.write_column('A1',['Ánh','áNH','Đào','Anh','A*',None,7,'7',9,10])
s.write_column('B1',range(11,21))
for i in range(30):
    r=i+1
    s.write(i,2,['Ánh','Đào','Anh','A~*','A?*',None,7,'7',9,99][i%10])
    a=f'C{r}'
    for j,f in enumerate([f'VLOOKUP({a},$A$1:$B$10,2,FALSE)',f'XLOOKUP({a},$A$1:$A$10,$B$1:$B$10)',f'MATCH({a},$A$1:$A$10,0)',f'SUMIFS(B1:B10,A1:A10,{a})',f'DATE(2024,2,{r})',f'UPPER({a})',f'EXACT({a},A1)',f'ISBLANK({a})',f'1/({r}-10)',f'IFERROR(SEARCH("Á",{a}),-1)']):
        s.write_formula(i,3+j,'='+f)
w.close()
