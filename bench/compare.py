from pathlib import Path
import sys,csv,zipfile,xml.etree.ElementTree as ET
def load(name):
    with open('.work/'+name+'.tsv') as f:return dict(csv.reader(f,delimiter='\t'))
def excel():
    with zipfile.ZipFile('.work/excel-oracle.xlsx') as z:
        for c in ET.fromstring(z.read('xl/worksheets/sheet1.xml')).iterfind('.//{*}c'):
            if c.find('{*}f') is None:continue
            v=c.findtext('{*}v')
            assert v is not None
            if c.get('t')=='b':v=['false','true'][int(v)]
            yield c.get('r'),v
for case in sys.argv[1:] or ('A','B','BM','BX','D','oracle'):
    if case=='oracle' and not Path('.work/excel-oracle.xlsx').exists():
        assert len(load(case))==300 and load(case)==load('base-'+case)
        print(case,'300 stable, Excel unavailable')
        continue
    ref=dict(excel()) if case=='oracle' else load('ref-'+case)
    got=load(case)
    assert len(ref)==(300 if case=='oracle' else 200000 if case.startswith('B') else 40000)
    assert got.keys()==ref.keys()
    assert got==load('base-'+case),case
    bad=0
    with open('results/diff-'+case+'.tsv','w') as out:
        print('cell','GridCraft','reference','expected',sep='\t',file=out)
        for a,v in got.items():
            r=int(a[1:])-1
            want=ref[a] if case=='oracle' else str((100 if a[0]=='E' else 300*(9901+r%200)) if case=='D' else 3*(1+r*7919%(2000 if case=='A' else 20000)))
            if v!=ref[a] or v!=want:
                bad+=1
                print(a,v,ref[a],want,sep='\t',file=out)
    print(case,len(ref),bad)
