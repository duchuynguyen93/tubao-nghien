import pathlib,uuid,subprocess,shutil,sys
for case in sys.argv[1:]:
    p=pathlib.Path('.work',uuid.uuid4().hex+'.xlsx').resolve()
    shutil.copyfile('.work/'+case+'.xlsx',p)
    print(case,p.name,flush=True)
    r=subprocess.run(['osascript','bench/excel.applescript',p,p.name,case])
    if not r.returncode:shutil.copyfile(p,'.work/excel-'+case+'.xlsx')
