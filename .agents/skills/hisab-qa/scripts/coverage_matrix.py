#!/usr/bin/env python3
"""Inventory source entry points; never infer a complete PASS from a name match."""
import argparse,json,re
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('repo',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
repo=a.repo.resolve();s=(repo/'src-tauri/src/lib.rs').read_text()
registered=re.findall(r'\bcmd_\w+',s.split('tauri::generate_handler![',1)[1].split('];',1)[0])
if not registered:raise RuntimeError('No registered commands found')
commands=[]
for name in registered:
    m=re.search(r'\b(?:async\s+)?fn\s+'+name+r'\s*\(',s);
    macro=m is None
    if macro:
        m=re.search(r'report_export_cmd!\('+name+r'\b[^;]*;',s);assert m,name
    start=m.start() if macro else s.index('{',m.end());depth=0 if macro else 1;i=m.end() if macro else start+1
    while depth:
        depth+=(s[i]=='{')-(s[i]=='}');i+=1
    body=s[start:i]
    calls=sorted(set(re.findall(r'\b([a-z_]+::[a-z_]\w*)\s*\(',body)))
    callers=[]
    for f in (repo/'src').rglob('*'):
        if f.suffix not in ['.ts','.tsx']:continue
        for n,line in enumerate(f.read_text().splitlines(),1):
            if name in line:callers.append({'file':str(f.relative_to(repo)),'line':n})
    commands.append({'id':name,'source':{'file':'src-tauri/src/lib.rs','line':s[:m.start()].count('\n')+1},'calls':calls,'frontend_callers':callers,'paths':{},'status':'FAIL','reason':'Coverage requirement has no mapped execution evidence yet; not a product defect claim'})
controls=[]
for f in (repo/'src').rglob('*.tsx'):
    text=f.read_text()
    for m in re.finditer(r'<(button|input|select|textarea)\b',text):
        line=text[:m.start()].count('\n')+1
        controls.append({'id':f'{f.relative_to(repo)}:{line}:{m.group(1)}','element':m.group(1),'status':'FAIL','reason':'Control instance requires mapped evidence, including relevant conditional states'})
previous=json.loads(a.output.read_text()) if a.output.exists() else {}
for key,items in [('commands',commands),('controls',controls)]:
    old={r['id']:r for r in previous.get(key,[])}
    for item in items:
        if item['id'] in old:
            for field in ['status','reason','paths','evidence','frontend_wrappers','ui_call_sites']:
                if field in old[item['id']]:item[field]=old[item['id']][field]
result={**previous,'schema':1,'scope':'FAIL denotes an unmet coverage requirement unless explicitly identified as a product defect. UI discovery must supplement source inventory; command receipt alone does not prove all paths.','commands':commands,'controls':controls,'requirements':previous.get('requirements',[])}
a.output.write_text(json.dumps(result,indent=2)+'\n');print(f'Coverage inventory: {len(commands)} commands, {len(controls)} source control sites')
