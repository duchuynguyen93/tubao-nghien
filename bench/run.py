"""Run on macOS with nice -n 10. On other OS the Rust binary also runs directly."""
import subprocess as sp,sys,pathlib,time,shutil,os
mode=sys.argv[1]
exe='target/release/nghien-bench'
for case in sys.argv[2:]:
    if shutil.disk_usage('.').free<15*1024**3:sys.exit('disk below 15 GiB')
    label='edited-'+case if case in ('e','f') else case
    name='results/'+mode+'-'+label
    with open(name+'.log','w') as log:
        mac=sys.platform=='darwin'
        print(time.ctime(),getattr(os,'getloadavg',lambda:None)(),file=log,flush=True)
        p=sp.Popen((['/usr/bin/time','-l'] if mac else [])+[exe,case],stdout=log,stderr=log)
        if mac and mode=='base' and case in ('A','B','C','D'):
            time.sleep(0.35 if case=='A' else 2)
            child=sp.run(['pgrep','-P',str(p.pid),'-x','nghien-bench'],capture_output=True,text=True).stdout.strip()
            if child.isdigit() and p.poll() is None:
                sp.run(['sample',child,'5','5','-file','.work/'+case+'.sample'],stdout=log,stderr=log)
        if p.wait():sys.exit(case+' failed')
        path=pathlib.Path('.work/'+case+'.tsv')
        if path.exists():shutil.copy(path,'.work/'+mode+'-'+case+'.tsv')
