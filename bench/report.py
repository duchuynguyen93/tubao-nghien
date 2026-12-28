from pathlib import Path
import re,sys
for mode in sys.argv[1:]:
 print('| Ca | Load 1p | Đọc (s) | Mở và tính (s) | Wall (s) | CPU user+sys (s) | RSS MiB |')
 print('|---|---:|---:|---:|---:|---:|---:|')
 for case in 'A B BX BM C D E'.split():
    p=Path('results',mode+'-'+case+'.log')
    if not p.exists():continue
    s=p.read_text()
    def seconds(key):
        x,u=re.search(key+r'=([.0-9]+)(m?s)',s).groups()
        return float(x)/(1000 if u=='ms' else 1)
    if 'maximum resident' not in s or 'open=' not in s:continue
    load=float(s.split('(')[1].split(',')[0])
    wall,user,system=map(float,re.search(r'([.0-9]+) real\s+([.0-9]+) user\s+([.0-9]+) sys',s).groups())
    rss=int(re.search(r'(\d+)\s+maximum resident',s).group(1))/2**20
    print(f'| {case} | {load:.1f} | {seconds("parse"):.3f} | {seconds("open"):.3f} | {wall} | {user+system:.2f} | {rss:.1f} |')
