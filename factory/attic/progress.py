#!/usr/bin/env python3
# Size-weighted build progress (MB of source done / total) for the monitor
import re,os
size={}
for st in open(os.path.expanduser('~/raspbian-lite/rb-main.srcs'),encoding='utf-8',errors='replace').read().split('\n\n'):
    m=re.search(r'^Package: (\S+)',st,re.M)
    if not m: continue
    s=0;inb=False
    for l in st.split('\n'):
        if l.startswith('Checksums-Sha256:'): inb=True; continue
        if inb and l.startswith(' '): s+=int(l.split()[1])
        elif inb: inb=False
    size[m.group(1)]=max(size.get(m.group(1),0),s)
allp=open('/srv/build/all-sources.txt').read().split()
last={}
for l in open('/srv/build/logs/times.tsv'):
    f=l.rstrip('\n').split('\t'); last[f[0]]=f[1]
tot=sum(size.get(p,0) for p in allp); done=sum(size.get(p,0) for p in allp if last.get(p)=='OK')
print(f"{100*done//tot} {done//2**20} {tot//2**20}")
