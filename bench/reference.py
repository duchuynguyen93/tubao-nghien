import sys,formualizer as f
for case in sys.argv[1:]:
    print(case,flush=True)
    w=f.Workbook.from_path('.work/'+case+'.xlsx')
    w.evaluate_all()
    with open('.work/ref-'+case+'.tsv','w') as out:
        for r in range(1,1+(100000 if case.startswith('B') else 20000)):
            for c in (4,5):
                v=w.get_value('Data',r,c)
                if isinstance(v,float) and v.is_integer():v=int(v)
                print(chr(64+c)+str(r),v,sep='\t',file=out)
    del w
