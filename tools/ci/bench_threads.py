import os,sys,time,collections,re
def snap():
    out={}
    for p in os.listdir('/proc'):
        if not p.isdigit(): continue
        try:
            exe=os.path.basename(os.readlink(f'/proc/{p}/exe'))
            if not exe.startswith(('sunrise-client', 'steel-linux', 'java')): continue
            for t in os.listdir(f'/proc/{p}/task'):
                s=open(f'/proc/{p}/task/{t}/stat').read(); name=s[s.index('(')+1:s.rindex(')')]; f=s[s.rindex(')')+2:].split()
                out[(exe,p,t,name)]=(int(f[11]),int(f[12]))
        except OSError: pass
    return out
time.sleep(int(sys.argv[1])); a=snap(); t0=time.time(); time.sleep(int(sys.argv[2])); b=snap(); dt=time.time()-t0
agg=collections.defaultdict(lambda:[0,0,0])
for k,(u,s) in b.items():
    pu,ps=a.get(k,(0,0)); g=agg[(k[0],k[1],re.sub(r'\d+','N',k[3]))]; g[0]+=u-pu; g[1]+=s-ps; g[2]+=1
for k,(u,s,n) in sorted(agg.items(),key=lambda x:(x[0][1],-sum(x[1][:2]))):
    if u+s>dt*0.5: print(k[0],k[2],'threads',n,'user %.1f%% sys %.1f%%'%(u/dt,s/dt))
