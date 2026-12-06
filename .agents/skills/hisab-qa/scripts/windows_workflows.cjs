const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {createHash} = require('node:crypto');
const {spawn,execFileSync} = require('node:child_process');
const {setTimeout: delay} = require('node:timers/promises');
const {DatabaseSync} = require('node:sqlite');
const root = process.env.HISAB_QA_ROOT || __dirname;
const {chromium} = require(path.join(root,'playwright-core'));
const runId = process.env.HISAB_QA_RUN_ID;
assert.match(runId || '', /^[a-zA-Z0-9_-]{1,64}$/, 'Set a unique HISAB_QA_RUN_ID');
const data = path.join(root, 'hisab-qa-data-'+runId);
const executable = process.env.HISAB_QA_EXECUTABLE || path.join(root, 'release-acceptance', 'hisab-desktop.exe');
const artifactDir = path.join(root, 'hisab-qa-artifacts-'+runId);
const mainDb = path.join(data,'data','hisab.db');
const report = {harnessSha256:createHash('sha256').update(fs.readFileSync(__filename)).digest('hex'),appSha256: createHash('sha256').update(fs.readFileSync(executable)).digest('hex'), cases:[], routes:{}, browserErrors:[]};
assert.match(process.env.HISAB_QA_EXPECTED_SHA256 || '', /^[a-f0-9]{64}$/);
assert.equal(report.appSha256,process.env.HISAB_QA_EXPECTED_SHA256,'Application hash mismatch');
const port = Number(process.env.HISAB_QA_PORT || '9564');
assert.ok(Number.isInteger(port)&&port>1024&&port<65536,'Invalid test port');
const phase=process.env.HISAB_QA_PHASE || 'full';
assert.ok(['full','supplier','monitoring','holds','smoke','eligible','payroll','exports','worker-guards','corrections','ipc-negative','recovery-guards','resources','response-check','settings','supplier-reset','stale-ui','multi-sale','payment-boundaries','shared-ui','worker-cleanup','payroll-states','auth-settings','party-cutoff'].includes(phase));
const customer = phase==='party-cutoff'?'QA Cutoff Target':['supplier','supplier-reset','stale-ui','multi-sale','payment-boundaries','shared-ui','worker-cleanup','payroll-states','auth-settings'].includes(phase)?'QA Fan Supplier':phase==='eligible'?'QA Settled Cleanup Party':'Campaign Electricals';
const pin = 'CampaignDemo#42';
const initialPin = 'SyntheticQABootstrap#1';
const initialHash = '$argon2id$v=19$m=19456,t=2,p=1$//nA7tgKaGj/PxCwNjTfYQ$Z8rrG0vLbh037Lut7JVCk7Ge0znVpV2UVb6RHv7n6sk';
const receipt = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO5NMswAAAAASUVORK5CYII=', 'base64');
const receiptSha = createHash('sha256').update(receipt).digest('hex');
let desktop, browser, page;
const ps = script => execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',script],{encoding:'utf8',timeout:30000}).trim();
const addresses = () => ps(`@(Get-NetTCPConnection -LocalPort ${port} -State Listen -ErrorAction SilentlyContinue) | ForEach-Object {$_.LocalAddress}`).split(/\s+/).filter(Boolean);
const button = (name, scope = page) => scope.getByRole('button',{name,exact:true});
const title = name => page.getByRole('heading',{name,exact:true});
const toast = text => page.getByText(text,{exact:true}).first().waitFor();
const go = async (route, text) => {
  await page.evaluate(route=>{location.hash='/'+route},route);
  await title(text).waitFor();
};

function dbSnapshot() {
  const db = new DatabaseSync(mainDb,{readOnly:true});
  try {
    const values = (sql,...args) => db.prepare(sql).all(...args).map(row=>({...row}));
    assert.equal(Object.values(values('PRAGMA integrity_check')[0])[0], 'ok');
    assert.deepEqual(values('PRAGMA foreign_key_check'),[]);
    return {
      customers:values('SELECT name,current_due_paise FROM customers ORDER BY name'),
      transactions:values('SELECT id, category, transaction_type, amount_paise, paid_amount_paise FROM transactions ORDER BY id'),
      journal:values('SELECT id, debit_paise, credit_paise FROM journal_lines ORDER BY id'),
      expenses:values('SELECT description,amount_paise FROM expenses ORDER BY id'),
      workers:values('SELECT name,salary_paise FROM labour_staff ORDER BY id'),
      attendance:values('SELECT status FROM labour_attendance ORDER BY id'),
      payroll:values('SELECT net_paid_paise FROM labour_payments ORDER BY id'),
      receipts:values("SELECT sha256,relative_path FROM attachments WHERE status='COMMITTED' ORDER BY id").map(row=>{
        const root=path.resolve(data,'attachments');
        const file=path.resolve(root,row.relative_path);
        assert.ok(file.startsWith(root+path.sep));
        assert.equal(createHash('sha256').update(fs.readFileSync(file)).digest('hex'),row.sha256);
        return row;
      }),
      invoices:values('SELECT invoice_number,total_amount_paise,is_gst_invoice FROM invoices ORDER BY id'),
    };
  } finally {db.close();}
}

function auditSnapshot(includeResources = true) {
  if(!fs.existsSync(mainDb)) return null;
  const db=new DatabaseSync(mainDb,{readOnly:true});
  try {
    db.exec('BEGIN');
    const tables={};
    const encode=(_,v)=>typeof v==='bigint'?v.toString():v instanceof Uint8Array?Buffer.from(v).toString('hex'):v;
    for(const {name} of db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all()) {
      const rows=db.prepare('SELECT * FROM "'+name.replaceAll('"','""')+'"').all();
      const hashes=rows.map(r=>createHash('sha256').update(JSON.stringify(r,encode)).digest('hex')).sort();
      tables[name]={count:rows.length,sha256:createHash('sha256').update(hashes.join('')).digest('hex')};
    }
    assert.equal(Object.values(db.prepare('PRAGMA integrity_check').get())[0],'ok');
    assert.deepEqual(db.prepare('PRAGMA foreign_key_check').all(),[]);
    const memory=includeResources&&desktop&&desktop.exitCode===null?ps(`Get-Process -Id ${desktop.pid} -ErrorAction Stop | Select-Object WorkingSet64,PrivateMemorySize64,HandleCount | ConvertTo-Json -Compress`):null;
    const files={};
    const walk=dir=>{if(!fs.existsSync(dir))return;for(const e of fs.readdirSync(dir,{withFileTypes:true})) {const file=path.join(dir,e.name);assert.ok(!e.isSymbolicLink(),'Unexpected symlink in test files');if(e.isDirectory())walk(file);else if(e.isFile())files[path.relative(data,file)]=createHash('sha256').update(fs.readFileSync(file)).digest('hex')}};
    walk(path.join(data,'attachments'));walk(path.join(data,'backups'));
    return {tables,memory,files};
  } finally {db.close()}
}

async function run(name, action) {
  const start=Date.now();
  const before = auditSnapshot();
  const errorStart = report.browserErrors.length;
  try {
    if(page) await page.context().tracing.start({screenshots:true,snapshots:true}).catch(()=>{});
    const evidence=await action();
    if(page) await page.context().tracing.stop().catch(()=>{});
    assert.equal(report.browserErrors.length,errorStart,'Unexpected browser/console error');
    const after=auditSnapshot();
    report.cases.push({name,status:'PASS',elapsedMs:Date.now()-start,evidence,audit:{before,after}});
    return evidence ?? true;
  } catch (error) {
    report.cases.push({name,status:'FAIL',elapsedMs:Date.now()-start,error:String(error)});
    if(page) await page.context().tracing.stop({path:path.join(root,`hisab-qa-${runId}-failure-${report.cases.length}.zip`)}).catch(()=>{});
    if (page) await page.screenshot({path:path.join(root,`hisab-qa-${runId}-failure-${report.cases.length}.png`),timeout:2000}).catch(()=>{});
    return false;
  } finally {
    fs.writeFileSync(path.join(root,'hisab-qa-progress-'+runId+'-'+phase+(process.env.HISAB_QA_ATTEMPT||'')+'.json'),JSON.stringify(report,null,2));
  }
}

async function launch() {
  assert.equal(addresses().length,0,'debugging port is already in use');
  const t=Date.now();
  desktop=spawn(executable,[],{cwd:path.dirname(executable),stdio:'ignore',env:{
    ...process.env,HISAB_DATA_DIR:data,HISAB_FAIL_CLOSED_ISOLATION:'1',HISAB_SECRET_BACKEND:'memory',WEBVIEW2_USER_DATA_FOLDER:path.join(root,'hisab-qa-profile-'+runId),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`,
  }});
  await new Promise((resolve,reject)=>{desktop.once('spawn',resolve);desktop.once('error',reject)});
  const limit=Date.now()+60000;
  while(Date.now()<limit) {
    if(desktop.exitCode!==null) throw new Error(`Desktop exited ${desktop.exitCode}`);
    const bound=addresses();
    assert.ok(bound.every(a=>a==='127.0.0.1'||a==='::1'), 'Expected localhost-only WebView listener');
    if(bound.length) break;
    await delay(200);
  }
  browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`,{timeout:10000});
  for(let i=0;i<100;i++) {
    page=browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().startsWith('http://tauri.localhost/'));
    if(page) break;
    await delay(200);
  }
  assert.ok(page,'The installed Tauri origin did not appear');
  page.setDefaultTimeout(9000);
  if(process.env.HISAB_QA_ACTION_AUDIT==='1') {
    const prototype=Object.getPrototypeOf(page.locator('body'));
    if(!prototype.__hisabActionAudit) {
      Object.defineProperty(prototype,'__hisabActionAudit',{value:true});
      for(const operation of ['click','dblclick','fill','check','uncheck','selectOption','press','setInputFiles']) {
        const original=prototype[operation];
        prototype[operation]=async function(...args) {
          const entry={index:(report.actions??=[]).length+1,operation,before:auditSnapshot(false)};report.actions.push(entry);
          try {const result=await original.apply(this,args);entry.status='completed';return result}
          catch(error){entry.status='rejected';throw error}
          finally {entry.after=auditSnapshot(false);entry.completedAt=new Date().toISOString()}
        };
      }
    }
  }

  page.on('pageerror',error=>report.browserErrors.push(error.message));
  page.on('console',msg=>{if(msg.type()==='error')report.browserErrors.push(msg.text())});
  page.on('requestfailed',req=>report.browserErrors.push(req.url()+': '+req.failure()?.errorText));
  await button('Unlock Hisab Vault').waitFor();
  return Date.now()-t;
}

async function login() {
  await page.getByPlaceholder('Enter password').fill(pin);
  await button('Unlock Hisab Vault').click();
  await button('Lock / Sign Out').waitFor();
}
async function close(kill = false) {
  if(kill && desktop && desktop.exitCode===null && desktop.signalCode===null) {
    const died=new Promise(resolve=>desktop.once('exit',(code,signal)=>resolve({code,signal})));
    assert.ok(desktop.kill('SIGKILL'));
    const result=await died;
    assert.ok(result.signal==='SIGKILL'||result.code===1, JSON.stringify(result));
  }
  if(page) {try{report.frontendIpc=(report.frontendIpc||[]).concat(await page.evaluate(()=>window.__HISAB_QA_IPC__||[]))}catch(error){report.ipcCollectionError=String(error)}}
  if(browser){await browser.close().catch(()=>{});browser=undefined;page=undefined;}
  if(!kill && desktop && desktop.exitCode===null && desktop.signalCode===null) {
    ps(`Add-Type -MemberDefinition '[DllImport("user32.dll")]public static extern bool EnumWindows(E c,IntPtr l);[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetWindowText(IntPtr h,System.Text.StringBuilder s,int n);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);public delegate bool E(IntPtr h,IntPtr l);' -Name W -Namespace H; $hit=$false; [void][H.W]::EnumWindows([H.W+E]{param($h,$l)[uint32]$q=0;[void][H.W]::GetWindowThreadProcessId($h,[ref]$q);if($q -eq ${desktop.pid} -and [H.W]::IsWindowVisible($h)){$b=New-Object System.Text.StringBuilder 256;[void][H.W]::GetWindowText($h,$b,256);if($b.ToString() -like 'Hisab*'){$script:hit=$true;[void][H.W]::PostMessage($h,0x10,[IntPtr]::Zero,[IntPtr]::Zero)}};$true},[IntPtr]::Zero); if(-not $hit){$p=Get-Process -Id ${desktop.pid} -ErrorAction SilentlyContinue;if($p){[void]$p.CloseMainWindow()}}`);
    for(let n=0;n<32&&desktop.exitCode===null&&desktop.signalCode===null;n++) await delay(250);
    if(desktop.exitCode===null&&desktop.signalCode===null){desktop.kill('SIGKILL');throw new Error('Graceful app close timed out');}
  }
  for(let i=0;i<30&&addresses().length;i++) await delay(250);
  assert.equal(addresses().length,0);
}
async function addCustomer(name,opening) {
  await go('customers','Customers');
  await button('Add Customer').click();
  const dialog=page.getByRole('dialog');
  await dialog.locator('#cust-name').fill(name);
  if(opening) await dialog.getByPlaceholder('0.00').fill(opening);
  await button('Create Customer',dialog).click();
  await toast('Customer added');
  await page.getByText(name,{exact:true}).first().waitFor();
}
async function openCustomer() {
  await go('customers','Customers');
  await page.getByText(customer,{exact:true}).first().click();
  await title(customer).waitFor();
}
async function supplierPhase() {
  assert.ok(fs.existsSync(mainDb),'Requires completed synthetic full phase');
  await launch(); await login();
  await run('supplier creation preserves existing balances',async()=>{
    const before=dbSnapshot(); await addCustomer(customer);
    const after=dbSnapshot();
    assert.deepEqual(after.customers.filter(c=>c.name!==customer),before.customers);
    assert.equal(after.customers.find(c=>c.name===customer).current_due_paise,0);
  });
  await run('goods received creates exact supplier payable',async()=>{
    await openCustomer(); await button('Add Sale').click();
    const d=page.getByRole('dialog');
    await d.locator('#sale-dir').selectOption('received');
    await d.getByPlaceholder('Type or pick product name...').fill('QA supplier fan');
    await d.locator('input[inputmode=decimal]').first().fill('3');
    await d.getByPlaceholder('0.00').first().fill('1250.50');
    await button('Save Transaction',d).click();
    await d.waitFor({state:'hidden'});
    const a=dbSnapshot();
    assert.equal(a.customers.find(c=>c.name===customer).current_due_paise,-375150);
    assert.equal(a.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  await run('partial supplier payment reduces payable exactly',async()=>{
    await openCustomer(); await button('Add Payment').click();
    const d=page.getByRole('dialog');
    await d.locator('#pay-type').selectOption('paid');
    await d.locator('#pay-amt').fill('1500.25');
    await button('Save Payment',d).click(); await d.waitFor({state:'hidden'});
    const a=dbSnapshot();
    assert.equal(a.customers.find(c=>c.name===customer).current_due_paise,-225125);
    assert.equal(a.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
}

async function monitoringPhase() {
  assert.ok(fs.existsSync(mainDb),'Requires completed synthetic full phase');
  await launch();
  report.ipcHook=await page.evaluate(()=>{
    const host=window.__TAURI_INTERNALS__;
    const d=host&&Object.getOwnPropertyDescriptor(host,'invoke');
    if(!d||(!d.writable&&!d.set))return {available:false,reason:'invoke property is not writable'};
    const original=host.invoke;
    window.__hisabQaIpc=[];
    host.invoke=async function(cmd,...args){
      const t=performance.now();
      try {const result=await original.call(this,cmd,...args);window.__hisabQaIpc.push({command:cmd,status:'resolved',elapsedMs:performance.now()-t});return result}
      catch(error){window.__hisabQaIpc.push({command:cmd,status:'rejected',elapsedMs:performance.now()-t});throw error}
    };
    return {available:host.invoke!==original};
  });
  await login();
  const stable=snap=>Object.fromEntries(Object.entries(snap.tables).filter(([name])=>name!=='auth_sessions'));
  report.actions=[];
  const act=async(label,fn)=>{
    const before=auditSnapshot();await fn();const after=auditSnapshot();
    assert.deepEqual(stable(after),stable(before),label+' changed persistent business records');
    report.actions.push({label,before,after});
  };
  await run('partial payment cancellation and empty submission have no business side effects',async()=>{
    await act('open customer',()=>openCustomer());
    await act('open payment',()=>button('Add Payment').click());
    const d=page.getByRole('dialog');
    await act('fill payment',()=>d.locator('#pay-amt').fill('999.99'));
    await act('cancel payment',()=>button('Cancel',d).click());
    await d.waitFor({state:'hidden'});
    await act('reopen payment',()=>button('Add Payment').click());
    await act('submit empty payment',()=>button('Save Payment',page.getByRole('dialog')).click());
    assert.ok(await page.getByRole('dialog').isVisible());
    await act('cancel invalid payment',()=>button('Cancel',page.getByRole('dialog')).click());
  });
  await run('100 dashboard and analysis navigations preserve all business tables',async()=>{
    report.resourceSamples=[];
    for(let i=0;i<100;i++) {
      await act('navigation-'+i,()=>go(i%2?'dashboard':'analytics',i%2?'Dashboard':'Business Analysis'));
      report.resourceSamples.push({iteration:i,memory:auditSnapshot().memory});
    }
    report.resourceLimit='Finite workload samples; not proof of absence of long-term leaks';
  });
  if(report.ipcHook.available) {
    report.ipcEvents=await page.evaluate(()=>window.__hisabQaIpc);
    assert.ok(report.ipcEvents.some(e=>e.command==='cmd_get_analysis'),'IPC hook did not observe real analysis command');
  }
}

async function holdsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  report.fileEvents=[];
  const watcher=fs.watch(data,{recursive:true,persistent:false},(event,name)=>report.fileEvents.push({event,path:String(name)}));
  watcher.on('error',error=>{report.fileMonitorError=String(error)});
  const customerState=()=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return {...db.prepare('SELECT id,legal_hold,current_due_paise FROM customers WHERE name=?').get(customer)}}finally{db.close()}};
  if(process.env.HISAB_QA_ONLY!=='zero') await run('legal hold blocks reset while preserving exact protected record hashes',async()=>{
    await openCustomer(); const before=dbSnapshot();
    await button('Manage Records').click();
    const d=page.getByRole('dialog');
    await d.getByPlaceholder('Hold reason (optional)').fill('Synthetic QA protection');
    await button('Enable Hold',d).click(); await toast('Legal Hold enabled');
    assert.equal(customerState().legal_hold,1);
    await button('Preview Impact',d).click();
    await d.getByText('Blocked',{exact:true}).waitFor();
    assert.deepEqual(dbSnapshot(),before);
    report.protectedTables=auditSnapshot().tables;
    await button('Release Hold',d).click();await toast('Legal Hold removed');
    assert.equal(customerState().legal_hold,0);
    assert.deepEqual(dbSnapshot(),before);
    await page.keyboard.press('Escape');
  });
  await run('fresh-zero reset rejects outstanding party without record changes',async()=>{
    await openCustomer();const before=auditSnapshot();
    await button('Manage Records').click();const d=page.getByRole('dialog');
    await d.getByRole('button',{name:/B\. Fresh Start/}).click();
    await button('Preview Impact',d).click();await d.getByText('Blocked',{exact:true}).waitFor();
    const after=auditSnapshot();for(const [name,value] of Object.entries(before.tables)){if(!['auth_sessions','data_cleanup_previews'].includes(name))assert.deepEqual(after.tables[name],value,name)}
    assert.equal(after.tables.data_cleanup_previews.count,before.tables.data_cleanup_previews.count+1);
    await page.keyboard.press('Escape');
  });
}

async function eligiblePhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const setup=await run('create settled historical party using UI payments',async()=>{
    const existing=dbSnapshot().customers.find(c=>c.name===customer);
    if(!existing)await addCustomer(customer);await openCustomer();
    for(const type of ['received','paid']) {
      const probe=new DatabaseSync(mainDb,{readOnly:true});let prior;
      try{prior=probe.prepare('SELECT t.* FROM transactions t JOIN customers c ON c.id=t.customer_id WHERE c.name=? AND t.transaction_type=?').all(customer,type)}finally{probe.close()}
      if(prior.length){assert.equal(prior.length,1);assert.equal(prior[0].amount_paise,1051);assert.ok(prior[0].tx_date.startsWith('2016-03-31'));continue}

      await button('Add Payment').click();const d=page.getByRole('dialog');
      await d.locator('#pay-type').selectOption(type);
      await d.locator('#pay-amt').fill('10.51');await d.locator('#pay-date').fill('2016-03-31');
      await button('Save Payment',d).click();
      await Promise.race([d.waitFor({state:'hidden'}),button('Confirm Separate Payment',d).waitFor()]);
      if(await d.isVisible())await button('Confirm Separate Payment',d).click();
      await d.waitFor({state:'hidden'});
    }
    assert.equal(dbSnapshot().customers.find(c=>c.name===customer).current_due_paise,0);
  });if(!setup)return;
  await run('settled reset removes exactly eligible IDs and preserves unrelated rows',async()=>{
    const db=new DatabaseSync(mainDb,{readOnly:true});let rows,id,eligible;
    try {
      id=db.prepare('SELECT id FROM customers WHERE name=?').get(customer).id;
      rows=db.prepare('SELECT * FROM transactions ORDER BY id').all();
      eligible=rows.filter(r=>r.customer_id===id);assert.equal(eligible.length,2);
      assert.ok(eligible.every(r=>r.tx_date.startsWith('2016-03-31')));
      await require('node:sqlite').backup(db,path.join(artifactDir,'eligible-before.db'));
    }finally{db.close()}
    const before=dbSnapshot();await openCustomer();await button('Manage Records').click();
    const d=page.getByRole('dialog');await d.getByRole('button',{name:/B\. Fresh Start/}).click();
    await button('Preview Impact',d).click();const execute=button('Execute Permanent Cleanup',d);await execute.waitFor();
    assert.ok(await execute.isDisabled());await d.getByRole('checkbox').check();
    await d.getByPlaceholder('Owner PIN / Password *',{exact:true}).fill(pin);
    await d.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');
    await execute.click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();assert.deepEqual(after.customers,before.customers);
    const check=new DatabaseSync(mainDb,{readOnly:true});
    try {const actual=check.prepare('SELECT * FROM transactions ORDER BY id').all();assert.deepEqual(actual,rows.filter(r=>r.customer_id!==id));}finally{check.close()}
    const sum=rs=>rs.reduce((a,r)=>[a[0]+r.debit_paise,a[1]+r.credit_paise],[0,0]);
    assert.deepEqual(sum(after.journal),sum(before.journal));
    assert.deepEqual(after.receipts,before.receipts);assert.deepEqual(after.invoices,before.invoices);
    report.deletion={eligibleIds:eligible.map(r=>r.id),protectedIds:rows.filter(r=>r.customer_id!==id).map(r=>r.id)};
  });
}

async function payrollPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const name='QA Correction Worker';
  const query=(sql,...args)=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare(sql).all(...args).map(r=>({...r}))}finally{db.close()}};
  let id;
  if(!process.env.HISAB_QA_ONLY) await run('create worker and advance through UI with exact cash journal',async()=>{
    await go('labour','Payroll & Attendance');await button('Add Worker').click();
    let d=page.getByRole('dialog');await d.locator('#w-name').fill(name);await d.locator('#w-sal').fill('600.25');
    await button('Save Worker',d).click();await d.waitFor({state:'hidden'});
    id=query('SELECT id FROM labour_staff WHERE name=?',name)[0].id;
    const row=page.getByRole('row').filter({hasText:name});await row.getByTitle('Give Advance',{exact:true}).click();
    d=page.getByRole('dialog');await d.locator('#adv-amt').fill('125.25');await button('Record Advance',d).click();await d.waitFor({state:'hidden'});
    const advances=query('SELECT amount_paise,is_reversed FROM labour_advance_entries WHERE staff_id=?',id);
    assert.deepEqual(advances,[{amount_paise:12525,is_reversed:0}]);
    const a=dbSnapshot();assert.equal(a.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  if(!id)id=query('SELECT id FROM labour_staff WHERE name=?',name)[0]?.id;
  if(!id)return;
  await run('advance reversal preserves original and creates exact reversal once',async()=>{
    await go('labour','Payroll & Attendance');
    const row=page.getByRole('row').filter({hasText:name});await row.getByTitle('Worker Details & Statement',{exact:true}).click();
    const d=page.getByRole('dialog');if(await d.getByTitle('Reverse Advance',{exact:true}).count()){await d.getByTitle('Reverse Advance',{exact:true}).click();await toast('Advance entry reversed cleanly');}
    const rows=query('SELECT amount_paise,is_reversed,reversal_of_id FROM labour_advance_entries WHERE staff_id=?',id);
    assert.equal(rows.length,1);assert.equal(rows[0].is_reversed,1);assert.equal(rows[0].amount_paise,12525);
    const journals=query("SELECT source_type FROM journal_entries WHERE source_id IN (SELECT id FROM labour_advance_entries WHERE staff_id=?)",id);assert.ok(journals.some(r=>r.source_type==='LABOUR_ADVANCE_REV'));
    const a=dbSnapshot();assert.equal(a.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
    await d.getByRole('button',{name:'Close modal',exact:true}).click();if(await button('Discard',d).count())await button('Discard',d).click();await d.waitFor({state:'hidden'});
  });
  if(process.env.HISAB_QA_ONLY!=='reverse') await run('effective wage change preserves historical wage rows',async()=>{
    const before=query('SELECT * FROM labour_wage_history WHERE labour_id=? ORDER BY effective_from',id);
    await go('labour','Payroll & Attendance');const row=page.getByRole('row').filter({hasText:name});await row.getByTitle('Change Wage Rate (Effective Date)',{exact:true}).click();
    const d=page.getByRole('dialog');await d.locator('#rate-amt').fill('650.75');await d.locator('#rate-eff').fill('2027-01-01');await button('Save Rate Change',d).click();await d.waitFor({state:'hidden'});
    const after=query('SELECT * FROM labour_wage_history WHERE labour_id=? ORDER BY effective_from',id);assert.equal(after.length,before.length+1);assert.deepEqual(after.slice(0,before.length),before);
  });
}

async function exportsPhase({ ready = false, only = process.env.HISAB_QA_ONLY } = {}) {
  if (!ready) { assert.ok(fs.existsSync(mainDb));await launch();await login(); }
  report.exports=[];
  const save=async(label,scope=page)=>{
    for(const [caption,signature] of [['Export PDF','%PDF-'],['Export Excel','PK']]) {
      const [download]=await Promise.all([page.waitForEvent('download',{timeout:20000}),button(caption,scope).click()]);
      const filename=label+(process.env.HISAB_QA_ATTEMPT||'')+'-'+(caption==='Export PDF'?'pdf.pdf':'xlsx.xlsx');
      await download.saveAs(path.join(artifactDir,filename));
      const bytes=fs.readFileSync(path.join(artifactDir,filename));assert.equal(bytes.subarray(0,signature.length).toString(),signature);
      report.exports.push({label,filename,bytes:bytes.length});
    }
  };
  if(!only) for(const [route,label] of [['customers','Customers'],['sales','Sales & Product Transactions'],['payments','Payments'],['expenses','Business Expenses'],['labour','Payroll & Attendance']]) {
    await run('export '+route+' PDF and Excel without business changes',async()=>{
      const before=dbSnapshot();await go(route,label);await save(route);assert.deepEqual(dbSnapshot(),before);
    });
  }
  await go('analytics','Business Analysis');
  for(const tab of (only==='fix'?['Expenses','Payroll']:['Business Overview','Profit & Loss','Cash Flow','Customer Balances','Expenses','Payroll','Sales Analysis'])) {
    await run('export analysis '+tab,async()=>{
      const before=dbSnapshot();await page.getByRole('tab',{name:tab,exact:true}).click();await save('analysis-'+tab.replaceAll(/[^a-zA-Z0-9]/g,'_'));assert.deepEqual(dbSnapshot(),before);
    });
  }
  if(!only) await run('worker statement PDF and Excel preserve payroll',async()=>{
    const before=dbSnapshot();await go('labour','Payroll & Attendance');const row=page.getByRole('row').filter({hasText:'QA Correction Worker'});await row.getByTitle('Worker Details & Statement',{exact:true}).click();
    const d=page.getByRole('dialog');await save('worker-statement',d);assert.deepEqual(dbSnapshot(),before);await d.getByRole('button',{name:'Close modal',exact:true}).click();if(await button('Discard',d).count())await button('Discard',d).click();await d.waitFor({state:'hidden'});
  });
}

async function workerGuardsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const name='QA Correction Worker';await go('labour','Payroll & Attendance');
  const row=page.getByRole('row').filter({hasText:name});
  const latestPreview=()=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return JSON.parse(db.prepare('SELECT payload_json FROM data_cleanup_previews ORDER BY rowid DESC LIMIT 1').get().payload_json)}finally{db.close()}};
  if(!process.env.HISAB_QA_ONLY) await run('worker legal hold blocks all three cleanup previews',async()=>{
    const before=dbSnapshot();await row.getByTitle('Manage Worker Records & Ledger Reset',{exact:true}).click();const d=page.getByRole('dialog');
    await d.getByPlaceholder('Hold reason',{exact:true}).fill('QA protected worker');await button('Enable Hold',d).click();await toast('Worker Legal Hold enabled');
    report.workerHoldPreviews=[];
    for(const caption of [/^Reset Worker Ledger/,/^Delete Before Date/,/^Delete Worker/]) {
      await d.getByRole('button',{name:caption}).click();
      if(await d.locator('input[type=date]').count())await d.locator('input[type=date]').fill('2027-01-01');
      await button('Preview Impact',d).click();await d.getByText(/^Records to remove:/).waitFor();
      assert.equal(await button('Execute Permanent Cleanup',d).count(),0);
      const preview=latestPreview();report.workerHoldPreviews.push(preview);assert.deepEqual(dbSnapshot(),before);
    }
    await button('Release Hold',d).click();await toast('Worker Legal Hold removed');await d.getByRole('button',{name:'Close modal',exact:true}).click();if(await button('Discard',d).count())await button('Discard',d).click();await d.waitFor({state:'hidden'});
  });
  await run('worker advance prevents permanent deletion and cancellation preserves records',async()=>{
    await row.getByTitle('Give Advance',{exact:true}).click();let d=page.getByRole('dialog');await d.locator('#adv-amt').fill('75.25');await button('Record Advance',d).click();await d.waitFor({state:'hidden'});
    const before=auditSnapshot();await row.getByTitle('Manage Worker Records & Ledger Reset',{exact:true}).click();d=page.getByRole('dialog');await d.getByRole('button',{name:/^Delete Worker/}).click();await button('Preview Impact',d).click();await d.getByText(/^Records to remove:/).waitFor();
    assert.equal(await button('Execute Permanent Cleanup',d).count(),0);
    const after=auditSnapshot();for(const [name,value] of Object.entries(before.tables))if(!['auth_sessions','data_cleanup_previews'].includes(name))assert.deepEqual(after.tables[name],value,name);
    report.workerAdvancePreview=latestPreview();await d.getByRole('button',{name:'Close modal',exact:true}).click();if(await button('Discard',d).count())await button('Discard',d).click();await d.waitFor({state:'hidden'});
  });
}

async function correctionsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  let original,before;
  await run('receivable adjustment changes only intended party and balanced journal',async()=>{
    before=dbSnapshot();await openCustomer();await button('Adjustment').click();const d=page.getByRole('dialog');
    await d.locator('#adj-amt').fill('123.45');await d.locator('#adj-notes').fill('QA exact correction');await button('Post Adjustment',d).click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();original=after.transactions.find(r=>!before.transactions.some(b=>b.id===r.id));assert.ok(original);assert.equal(original.amount_paise,12345);
    assert.equal(after.transactions.length,before.transactions.length+1);
    for(const party of before.customers)assert.equal(after.customers.find(p=>p.name===party.name).current_due_paise,party.current_due_paise+(party.name===customer?12345:0));
    assert.equal(after.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  if(original)await run('transaction reversal restores exact balances and preserves original record',async()=>{
    const row=page.getByRole('row').filter({hasText:'QA exact correction'});await row.getByTitle('Reverse transaction',{exact:true}).click();const d=page.getByRole('dialog');await d.locator('#rev-reason').fill('QA compensate exact adjustment');await button('Confirm Reverse',d).click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();assert.deepEqual(after.customers,before.customers);assert.equal(after.transactions.length,before.transactions.length+2);assert.ok(after.transactions.some(r=>r.id===original.id));
    const db=new DatabaseSync(mainDb,{readOnly:true});try{assert.equal(db.prepare('SELECT is_reversed FROM transactions WHERE id=?').get(original.id).is_reversed,1);assert.equal(db.prepare('SELECT COUNT(*) AS n FROM transactions WHERE reversal_of_tx_id=?').get(original.id).n,1)}finally{db.close()}
    assert.equal(after.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  await run('calculator decimal arithmetic and divide by zero leave business state unchanged',async()=>{
    const before=dbSnapshot();await button('Calculator').click();
    for(const key of ['1','2','.','5','×','3','='])await button(key).click();assert.equal(await page.getByTestId('calc-display').textContent(),'37.5');
    await button('AC').click();for(const key of ['1','÷','0','='])await button(key).click();assert.equal(await page.getByTestId('calc-display').textContent(),'Error');
    await button('Close calculator').click();assert.deepEqual(dbSnapshot(),before);
  });
}

async function ipcNegativePhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const inputs=JSON.parse(fs.readFileSync(path.join(root,'ipc-negative-inputs.json'),'utf8'));
  report.ipcNegative=[];
  await run('invalid-token and malformed protected IPC calls reject without business writes',async()=>{
    const before=auditSnapshot();
    for(const probe of inputs) {
      const result=await page.evaluate(async ({command,args})=>{
        try {await window.__TAURI_INTERNALS__.invoke(command,args);return {status:'resolved'}}
        catch(error){const raw=String(error);let code;try{code=JSON.parse(raw).code}catch{}return {status:'rejected',code:code||'ARGUMENT_OR_TRANSPORT_REJECTION'}}
      },probe);
      report.ipcNegative.push({command:probe.command,...result});assert.equal(result.status,'rejected',probe.command+' unexpectedly accepted invalid token');
      const after=auditSnapshot();for(const [name,value] of Object.entries(before.tables))if(name!=='auth_sessions')assert.deepEqual(after.tables[name],value,probe.command+' changed '+name);
      assert.deepEqual(after.files,before.files,probe.command+' changed managed files');
    }
  });
}

async function recoveryGuardsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();await go('settings','Business Settings');
  const backups=()=>fs.readdirSync(path.join(data,'backups')).filter(n=>n.startsWith('hisab_backup_')&&fs.existsSync(path.join(data,'backups',n,'manifest.json'))).sort();
  await run('four UI backups rotate to three verified generations without changing finances',async()=>{
    const before=dbSnapshot();report.backupGenerations=[];
    for(let i=0;i<4;i++) {
      const old=backups();await button('Create Backup Now').click();
      let newName;for(let n=0;n<100;n++){newName=backups().find(name=>!old.includes(name));if(newName)break;await delay(100)}assert.ok(newName,'New backup manifest did not appear');
      const created=JSON.parse(fs.readFileSync(path.join(data,'backups',newName,'manifest.json'),'utf8'));
      await page.getByText('Backup created: '+(created.backupId||created.backup_id),{exact:true}).waitFor();
      const current=backups();assert.equal(current.length,3);assert.ok(current.some(n=>!old.includes(n)));report.backupGenerations.push(current);
      for(const n of current){const manifest=JSON.parse(fs.readFileSync(path.join(data,'backups',n,'manifest.json'),'utf8'));const bytes=fs.readFileSync(path.join(data,'backups',n,'hisab.db'));assert.equal(createHash('sha256').update(bytes).digest('hex'),manifest.dbSha256||manifest.db_sha256)}
      assert.deepEqual(dbSnapshot(),before);
    }
  });
  if(!process.env.HISAB_QA_ONLY) await run('corrupted backup restore fails and preserves exact financial state',async()=>{
    const before=dbSnapshot();const source=path.join(data,'backups',backups().at(-1));const corrupt=path.join(artifactDir,'corrupt-restore-fixture');assert.equal(fs.existsSync(corrupt),false);fs.cpSync(source,corrupt,{recursive:true});fs.writeFileSync(path.join(corrupt,'hisab.db'),Buffer.from('deliberately invalid synthetic database'));
    const retained=backups();await page.getByPlaceholder('Or paste backup folder path to restore...').fill(corrupt);await button('Restore Path').click();const d=page.getByRole('dialog');await d.locator('#restore-pin-input').fill(pin);await d.locator('#restore-confirm-input').fill('RESTORE');await button('Confirm Restore',d).click();await page.getByText(/Backup database checksum verification failed/).first().waitFor();assert.deepEqual(dbSnapshot(),before);assert.deepEqual(backups(),retained);await button('Cancel',d).click();await d.waitFor({state:'hidden'});
  });
}

async function resourcesPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const sample=()=>JSON.parse(ps(`$all=Get-CimInstance Win32_Process; $ids=@(${desktop.pid}); for($i=0;$i -lt 8;$i++){ $next=@($all | Where-Object {$ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId} | ForEach-Object {$_.ProcessId});if($next.Count -eq 0){break};$ids+= $next }; @($ids | ForEach-Object {Get-Process -Id $_ -ErrorAction SilentlyContinue} | Select-Object Id,ProcessName,WorkingSet64,PrivateMemorySize64,HandleCount,CPU) | ConvertTo-Json -Compress`));
  await run('1000 UI navigation cycles preserve financial state and collect all descendant process resources',async()=>{
    const before=dbSnapshot();report.wholeProcessResources=[];
    const started=Date.now();
    for(let i=0;i<1000;i++) {
      await go(i%2?'dashboard':'analytics',i%2?'Dashboard':'Business Analysis');
      if(i%50===0||i===999) {
        assert.deepEqual(dbSnapshot(),before);
        report.wholeProcessResources.push({iteration:i,elapsedMs:Date.now()-started,processes:sample()});
        fs.writeFileSync(path.join(root,'qa-resource-progress-'+runId+'.json'),JSON.stringify(report,null,2));
      }
    }
    assert.deepEqual(dbSnapshot(),before);
  });
}

async function responseCheckPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  await run('UI invalid adjustment rejects with captured IPC response and zero financial writes',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Adjustment').click();const d=page.getByRole('dialog');await d.locator('#adj-amt').fill('0');await d.locator('#adj-notes').fill('QA validation boundary');await button('Post Adjustment',d).click();await page.getByText(/Adjustment amount must be positive/).first().waitFor();
    const events=await page.evaluate(()=>window.__HISAB_QA_IPC__||[]);assert.ok(events.some(e=>e.command==='cmd_create_adjustment'&&e.status==='rejected'&&e.code==='VALIDATION_ERROR'));
    assert.deepEqual(dbSnapshot(),before);await button('Cancel',d).click();await d.waitFor({state:'hidden'});
    const resolved=events.filter(e=>e.status==='resolved');assert.ok(resolved.length>0);assert.ok(resolved.every(e=>/^[0-9a-f]{64}$/.test(e.responseSha256)));report.responseEvents=events;
  });
}

async function settingsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const query=sql=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare(sql).all().map(r=>({...r}))}finally{db.close()}};
  await run('catalog prices persist exactly and saving settings preserves financial state',async()=>{
    const before=dbSnapshot();await go('settings','Business Settings');await page.getByPlaceholder('Product name *',{exact:true}).fill('QA Catalog Motor');await page.getByPlaceholder('Sell Rate ₹',{exact:true}).fill('222.35');await page.getByPlaceholder('Direct Cost ₹ (opt)',{exact:true}).fill('111.15');await button('Add').click();await toast('Product saved to catalog');
    const row=query("SELECT default_sell_price_paise,default_direct_cost_paise FROM product_catalog WHERE name='QA Catalog Motor'");assert.deepEqual(row,[{default_sell_price_paise:22235,default_direct_cost_paise:11115}]);
    await button('Save Settings').click();await toast('Business settings saved');assert.deepEqual(dbSnapshot(),before);
  });
  await run('JSON summary export reconciles available fields and excludes credentials',async()=>{
    const before=dbSnapshot();const [download]=await Promise.all([page.waitForEvent('download'),button('Export Full JSON').click()]);const filename=path.join(artifactDir,'summary-export.json');await download.saveAs(filename);const j=JSON.parse(fs.readFileSync(filename,'utf8'));
    assert.equal(j.app,'Hisab');assert.equal(j.customersCount,before.customers.length);assert.equal(j.transactionsCount,before.transactions.length);assert.equal(j.invoicesCount,before.invoices.length);assert.equal(j.expensesCount,before.expenses.length);
    assert.deepEqual(j.customers.map(c=>({name:c.name,current_due_paise:c.currentDuePaise})).sort((a,b)=>a.name.localeCompare(b.name)),before.customers.slice().sort((a,b)=>a.name.localeCompare(b.name)));
    assert.ok(!JSON.stringify(j).includes('passwordHash'));assert.ok(!JSON.stringify(j).includes(pin));assert.deepEqual(dbSnapshot(),before);
    report.jsonExportScope='Current implementation contains party/catalog/payroll metadata and record counts, not a full transaction-level backup';
  });
  await run('shortcut reference and keyboard quick navigation preserve business state',async()=>{
    const before=dbSnapshot();await page.keyboard.press('F1');await title('Keyboard Shortcuts Reference').waitFor();let d=page.getByRole('dialog');await d.getByRole('button',{name:'Close modal',exact:true}).click();await d.waitFor({state:'hidden'});
    await page.keyboard.press('Control+k');await title('Quick Navigation (Ctrl+K)').waitFor();await page.getByPlaceholder('Jump to module...').fill('Customers');await page.keyboard.press('Enter');await title('Customers').waitFor();assert.deepEqual(dbSnapshot(),before);
  });
  await run('sign out and reauthentication preserve financial records',async()=>{
    const before=dbSnapshot();await button('Lock / Sign Out').click();await button('Unlock Hisab Vault').waitFor();await login();assert.deepEqual(dbSnapshot(),before);
  });
}

async function supplierResetPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const trial=()=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare('SELECT account_id,SUM(debit_paise) AS debit,SUM(credit_paise) AS credit FROM journal_lines GROUP BY account_id ORDER BY account_id').all().map(r=>({...r}))}finally{db.close()}};
  let historic;
  await run('historical supplier payment updates payable exactly',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Add Payment').click();const d=page.getByRole('dialog');await d.locator('#pay-type').selectOption('paid');await d.locator('#pay-amt').fill('1.23');await d.locator('#pay-date').fill('2010-03-31');await button('Save Payment',d).click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();historic=after.transactions.find(r=>!before.transactions.some(b=>b.id===r.id));assert.ok(historic);assert.equal(historic.amount_paise,123);assert.equal(after.customers.find(c=>c.name===customer).current_due_paise,before.customers.find(c=>c.name===customer).current_due_paise+123);
  });if(!historic)return;
  await run('supplier reset removes eligible history but preserves exact current rows and account totals',async()=>{
    const before=dbSnapshot();const beforeTrial=trial();const db=new DatabaseSync(mainDb,{readOnly:true});try{await require('node:sqlite').backup(db,path.join(artifactDir,'supplier-reset-before.db'))}finally{db.close()}
    await openCustomer();await button('Manage Records').click();const d=page.getByRole('dialog');await button('Preview Impact',d).click();const commit=button('Execute Permanent Cleanup',d);await commit.waitFor();await d.getByRole('checkbox').check();await d.getByPlaceholder('Owner PIN / Password *',{exact:true}).fill(pin);await d.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');await commit.click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();assert.deepEqual(after.customers,before.customers);assert.equal(after.transactions.some(r=>r.id===historic.id),false);for(const tx of before.transactions.filter(r=>r.id!==historic.id))assert.deepEqual(after.transactions.find(r=>r.id===tx.id),tx);assert.deepEqual(trial(),beforeTrial);assert.deepEqual(after.receipts,before.receipts);assert.deepEqual(after.invoices,before.invoices);
    report.supplierDeletedId=historic.id;
  });
  await run('repeated supplier cleanup preview has zero newly eligible details',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Manage Records').click();const d=page.getByRole('dialog');await button('Preview Impact',d).click();await d.getByText('Transactions:',{exact:false}).first().waitFor();assert.match(await d.innerText(),/Transactions:\s*0/);assert.deepEqual(dbSnapshot(),before);await d.getByRole('button',{name:'Close modal',exact:true}).click();await d.waitFor({state:'hidden'});
  });
}

async function staleUiPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  await run('stale cleanup preview rejects after concurrent authenticated metadata update',async()=>{
    await openCustomer();await button('Add Payment').click();let d=page.getByRole('dialog');await d.locator('#pay-type').selectOption('paid');await d.locator('#pay-amt').fill('2.34');await d.locator('#pay-date').fill('2010-03-31');await button('Save Payment',d).click();await d.waitFor({state:'hidden'});
    const before=dbSnapshot();const db=new DatabaseSync(mainDb,{readOnly:true});let party;try{party={...db.prepare('SELECT * FROM customers WHERE name=?').get(customer)};await require('node:sqlite').backup(db,path.join(artifactDir,'stale-preview-before.db'))}finally{db.close()}
    await button('Manage Records').click();d=page.getByRole('dialog');await button('Preview Impact',d).click();const commit=button('Execute Permanent Cleanup',d);await commit.waitFor();
    // A second authenticated IPC client updates only synthetic notes, modelling a competing caller.
    await page.evaluate(async ({party,pin})=>{
      const invoke=window.__TAURI_INTERNALS__.invoke;const session=await invoke('cmd_login',{username:'business',password:pin});
      try {await invoke('cmd_update_customer',{token:session.token,input:{id:party.id,name:party.name,phone:party.phone,businessName:party.business_name,gstNumber:party.gst_number,address:party.address,notes:'QA concurrent preview mutation'}})}
      finally{await invoke('cmd_logout',{token:session.token})}
    },{party,pin});
    await d.getByRole('checkbox').check();await d.getByPlaceholder('Owner PIN / Password *',{exact:true}).fill(pin);await d.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');await commit.click();await page.getByText(/Database state changed since preview was generated/).first().waitFor();assert.deepEqual(dbSnapshot(),before);
    await d.getByRole('button',{name:'Close modal',exact:true}).click();if(await button('Discard',d).count())await button('Discard',d).click();await d.waitFor({state:'hidden'});
  });
}

async function multiSalePhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  if(process.env.HISAB_QA_ONLY==='persisted') {
    await run('persisted multi-line sale exact net subtotal items taxes and journal',async()=>{
      const db=new DatabaseSync(mainDb,{readOnly:true});try {
        const txs=db.prepare("SELECT DISTINCT t.* FROM transactions t JOIN transaction_items i ON i.transaction_id=t.id WHERE i.name IN ('QA Multi Fan A','QA Multi Fan B')").all();assert.equal(txs.length,1);const t=txs[0];assert.equal(t.amount_paise,38677);assert.equal(t.subtotal_paise,31543);assert.equal(t.transportation_cost_paise,1234);assert.equal(t.discount_paise,567);assert.equal(t.cgst_paise,2950);assert.equal(t.sgst_paise,2950);assert.equal(t.igst_paise,0);
        const items=db.prepare('SELECT name,qty_milli,unit,price_paise FROM transaction_items WHERE transaction_id=? ORDER BY line_order').all(t.id).map(r=>({...r}));assert.deepEqual(items,[{name:'QA Multi Fan A',qty_milli:2000,unit:'Pcs',price_paise:10025},{name:'QA Multi Fan B',qty_milli:1500,unit:'Carton',price_paise:8040}]);
        const balance=db.prepare('SELECT SUM(debit_paise-credit_paise) AS n FROM journal_lines').get();assert.equal(balance.n,0);report.multiSaleId=t.id;
      }finally{db.close()}
    });return;
  }

  await run('two-line decimal sale transport discount GST and custom unit reconcile exactly',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Add Sale').click();const d=page.getByRole('dialog');await button('Add Product Line',d).click();await button('Add Product Line',d).click();await d.getByRole('button',{name:'Remove product line',exact:true}).last().click();assert.equal(await d.getByPlaceholder('Type or pick product name...').count(),2);
    await d.getByPlaceholder('Type or pick product name...').nth(0).fill('QA Multi Fan A');await d.getByPlaceholder('Type or pick product name...').nth(1).fill('QA Multi Fan B');
    const decimals=d.locator('input[inputmode=decimal]');await decimals.nth(0).fill('2');await decimals.nth(1).fill('100.25');await decimals.nth(2).fill('1.5');await decimals.nth(3).fill('80.40');
    await d.getByLabel('Unit row 2',{exact:true}).selectOption('__CUSTOM__');await d.getByLabel('Custom unit row 2',{exact:true}).fill('Carton');
    await d.locator('#sale-tr').fill('12.34');await d.locator('#sale-disc').fill('5.67');await d.locator('#sale-cgst').selectOption('9');await d.locator('#sale-sgst').selectOption('9');await d.locator('#sale-igst').selectOption('0');
    assert.match(await d.innerText(),/386\.77/);assert.deepEqual(dbSnapshot(),before);
    await button('Save Transaction',d).click();await d.waitFor({state:'hidden'});const after=dbSnapshot();const posted=after.transactions.find(t=>!before.transactions.some(b=>b.id===t.id));assert.ok(posted);assert.equal(posted.amount_paise,38677);assert.equal(after.transactions.length,before.transactions.length+1);
    for(const party of before.customers)assert.equal(after.customers.find(p=>p.name===party.name).current_due_paise,party.current_due_paise+(party.name===customer?38677:0));
    const db=new DatabaseSync(mainDb,{readOnly:true});try{const tx=db.prepare('SELECT subtotal_paise,transportation_cost_paise,discount_paise,cgst_paise,sgst_paise,igst_paise FROM transactions WHERE id=?').get(posted.id);assert.deepEqual({...tx},{subtotal_paise:31543,transportation_cost_paise:1234,discount_paise:567,cgst_paise:2950,sgst_paise:2950,igst_paise:0});const items=db.prepare('SELECT qty_milli,unit FROM transaction_items WHERE transaction_id=? ORDER BY rowid').all(posted.id);assert.deepEqual(items.map(r=>({...r})),[{qty_milli:2000,unit:'Pcs'},{qty_milli:1500,unit:'Carton'}]);}finally{db.close()}
    assert.equal(after.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);report.multiSaleId=posted.id;
  });
}

async function paymentBoundariesPhase({ ready = false, only = process.env.HISAB_QA_ONLY } = {}) {
  if (!ready) { assert.ok(fs.existsSync(mainDb));await launch();await login(); }
  await run('negative payment and dirty cancellation preserve all financial records',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Add Payment').click();const d=page.getByRole('dialog');await d.locator('#pay-amt').fill('-5');await button('Save Payment',d).click();await page.getByText('Customer and positive amount required',{exact:true}).first().waitFor();assert.deepEqual(dbSnapshot(),before);await d.getByRole('button',{name:'Close modal',exact:true}).click();await d.getByRole('button',{name:'Close modal',exact:true}).click();assert.ok(await d.isVisible());await button('Keep Editing',d).click();assert.ok(await d.isVisible());assert.equal(await d.locator('#pay-amt').inputValue(),'-5');await d.getByRole('button',{name:'Close modal',exact:true}).click();await button('Discard',d).click();await d.waitFor({state:'hidden'});assert.deepEqual(dbSnapshot(),before);
  });
  if(!only) await run('double-click payment save creates exactly one intended posting',async()=>{
    const before=dbSnapshot();await openCustomer();await button('Add Payment').click();const d=page.getByRole('dialog');await d.locator('#pay-amt').fill('100.01');await d.locator('#pay-notes').fill('QA double click payment');await button('Save Payment',d).dblclick();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();const added=after.transactions.filter(t=>!before.transactions.some(b=>b.id===t.id));assert.equal(added.length,1);assert.equal(added[0].amount_paise,10001);for(const party of before.customers)assert.equal(after.customers.find(p=>p.name===party.name).current_due_paise,party.current_due_paise-(party.name===customer?10001:0));assert.equal(after.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
}

async function sharedUiPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const png=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC','base64');const sha=createHash('sha256').update(png).digest('hex');
  const names=['QA Shared UI A','QA Shared UI B'];let attachmentPath;
  const query=(sql,...args)=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare(sql).all(...args).map(r=>({...r}))}finally{db.close()}};
  const open=async name=>{await go('customers','Customers');await page.getByText(name,{exact:true}).first().click();await title(name).waitFor()};
  await run('create two settled UI ledgers referencing exactly one shared receipt',async()=>{
    for(const name of names) {
      await addCustomer(name);await open(name);
      for(const type of ['received','paid']) {
        await button('Add Payment').click();const d=page.getByRole('dialog');await d.locator('#pay-type').selectOption(type);await d.locator('#pay-amt').fill('1.01');await d.locator('#pay-date').fill('2010-03-31');
        if(type==='received') {await d.locator('input[type=file]').setInputFiles({name:'qa-shared-ui.png',mimeType:'image/png',buffer:png});await d.getByText('qa-shared-ui.png',{exact:false}).first().waitFor()}
        await button('Save Payment',d).click();await Promise.race([d.waitFor({state:'hidden'}),button('Confirm Separate Payment',d).waitFor()]);if(await d.isVisible())await button('Confirm Separate Payment',d).click();await d.waitFor({state:'hidden'});
      }
    }
    const attachments=query('SELECT id,relative_path FROM attachments WHERE sha256=?',sha);assert.equal(attachments.length,1);report.sharedAttachmentId=attachments[0].id;attachmentPath=path.resolve(data,'attachments',attachments[0].relative_path);assert.equal(createHash('sha256').update(fs.readFileSync(attachmentPath)).digest('hex'),sha);
    assert.equal(query('SELECT id FROM transactions WHERE receipt_attachment_id=?',attachments[0].id).length,2);
    const db=new DatabaseSync(mainDb,{readOnly:true});try{await require('node:sqlite').backup(db,path.join(artifactDir,'shared-ui-before.db'))}finally{db.close()}
  });if(!attachmentPath)return;
  for(let i=0;i<names.length;i++)await run('shared receipt reset '+(i+1)+' preserves protected rows and correct file lifetime',async()=>{
    const before=dbSnapshot();const ids=query('SELECT t.id FROM transactions t JOIN customers c ON c.id=t.customer_id WHERE c.name=?',names[i]).map(r=>r.id);assert.equal(ids.length,2);
    await open(names[i]);await button('Manage Records').click();const d=page.getByRole('dialog');await d.getByRole('button',{name:/B\. Fresh Start/}).click();await button('Preview Impact',d).click();const commit=button('Execute Permanent Cleanup',d);await commit.waitFor();await d.getByRole('checkbox').check();await d.getByPlaceholder('Owner PIN / Password *',{exact:true}).fill(pin);await d.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');await commit.click();await d.waitFor({state:'hidden'});
    const after=dbSnapshot();assert.deepEqual(after.customers,before.customers);for(const id of ids)assert.equal(after.transactions.some(r=>r.id===id),false);for(const tx of before.transactions.filter(r=>!ids.includes(r.id)))assert.deepEqual(after.transactions.find(r=>r.id===tx.id),tx);
    const totals=rows=>rows.reduce((a,r)=>[a[0]+r.debit_paise,a[1]+r.credit_paise],[0,0]);assert.deepEqual(totals(after.journal),totals(before.journal));
    if(i===0){assert.equal(createHash('sha256').update(fs.readFileSync(attachmentPath)).digest('hex'),sha);assert.equal(query('SELECT id FROM attachments WHERE sha256=?',sha).length,1)}else{assert.equal(fs.existsSync(attachmentPath),false);assert.equal(query('SELECT id FROM attachments WHERE sha256=?',sha).length,0)}
  });
}

async function workerCleanupPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const query=(sql,...args)=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare(sql).all(...args).map(r=>({...r}))}finally{db.close()}};
  const name='QA Carry Cleanup Worker';let id;
  const open=async()=>{await go('labour','Payroll & Attendance');await page.getByRole('row').filter({hasText:name}).getByTitle('Manage Worker Records & Ledger Reset',{exact:true}).click();return page.getByRole('dialog')};
  const execute=async d=>{await d.getByRole('checkbox').check();await d.getByPlaceholder('Owner PIN *',{exact:true}).fill(pin);await d.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');await button('Execute Cleanup',d).click();await d.waitFor({state:'hidden'})};
  await run('worker historical advance creates exact independent liability',async()=>{
    await go('labour','Payroll & Attendance');await button('Add Worker').click();let d=page.getByRole('dialog');await d.locator('#w-name').fill(name);await d.locator('#w-sal').fill('500.25');await button('Save Worker',d).click();await d.waitFor({state:'hidden'});
    id=query('SELECT id FROM labour_staff WHERE name=?',name)[0].id;
    await page.getByRole('row').filter({hasText:name}).getByTitle('Give Advance',{exact:true}).click();d=page.getByRole('dialog');await d.locator('#adv-amt').fill('25.05');await d.locator('#adv-date').fill('2010-03-31');await button('Record Advance',d).click();await d.waitFor({state:'hidden'});assert.deepEqual(query('SELECT amount_paise,is_reversed FROM labour_advance_entries WHERE staff_id=?',id),[{amount_paise:2505,is_reversed:0}]);
  });if(!id)return;
  await run('worker cutoff cleanup deletes only eligible advance and preserves carry and account totals',async()=>{
    const before=dbSnapshot();const protectedRows=query('SELECT * FROM labour_advance_entries WHERE staff_id<>? ORDER BY id',id);const gross=()=>query('SELECT account_id,SUM(debit_paise) debit,SUM(credit_paise) credit FROM journal_lines GROUP BY account_id ORDER BY account_id');const accounts=gross();
    const d=await open();await d.getByRole('button',{name:/^Delete Before Date/}).click();await d.locator('input[type=date]').fill('2011-01-01');await button('Preview Impact',d).click();await button('Execute Cleanup',d).waitFor();await execute(d);
    assert.equal(query('SELECT id FROM labour_advance_entries WHERE staff_id=?',id).length,0);assert.equal(query('SELECT opening_net_balance_paise n FROM labour_staff WHERE id=?',id)[0].n,-2505);assert.deepEqual(query('SELECT * FROM labour_advance_entries WHERE staff_id<>? ORDER BY id',id),protectedRows);assert.deepEqual(gross(),accounts);
    const after=dbSnapshot();for(const key of ['customers','transactions','expenses','attendance','payroll','invoices','receipts','workers'])assert.deepEqual(after[key],before[key],key);
  });
  await run('repeated worker reset preserves advance carry and permanent deletion remains blocked',async()=>{
    const before=dbSnapshot();let d=await open();await button('Preview Impact',d).click();await button('Execute Cleanup',d).waitFor();await execute(d);assert.equal(query('SELECT opening_net_balance_paise n FROM labour_staff WHERE id=?',id)[0].n,-2505);assert.deepEqual(dbSnapshot(),before);
    d=await open();await d.getByRole('button',{name:/^Delete Worker/}).click();await button('Preview Impact',d).click();await d.getByText(/^Records to remove:/).waitFor();assert.equal(await button('Execute Cleanup',d).count(),0);await d.getByRole('button',{name:'Close modal',exact:true}).click();await d.waitFor({state:'hidden'});
  });
  await run('eligible zero-balance worker permanent deletion preserves all unrelated workers and financial records',async()=>{
    const blank='QA Empty Delete Worker';await go('labour','Payroll & Attendance');await button('Add Worker').click();let d=page.getByRole('dialog');await d.locator('#w-name').fill(blank);await d.locator('#w-sal').fill('321.09');await button('Save Worker',d).click();await d.waitFor({state:'hidden'});const wid=query('SELECT id FROM labour_staff WHERE name=?',blank)[0].id;
    const before=dbSnapshot();const protectedRows=query('SELECT * FROM labour_staff WHERE id<>? ORDER BY id',wid);await page.getByRole('row').filter({hasText:blank}).getByTitle('Manage Worker Records & Ledger Reset',{exact:true}).click();d=page.getByRole('dialog');await d.getByRole('button',{name:/^Delete Worker/}).click();await button('Preview Impact',d).click();await button('Execute Cleanup',d).waitFor();await execute(d);
    assert.equal(query('SELECT id FROM labour_staff WHERE id=?',wid).length,0);assert.equal(query('SELECT id FROM labour_wage_history WHERE labour_id=?',wid).length,0);assert.deepEqual(query('SELECT * FROM labour_staff WHERE id<>? ORDER BY id',wid),protectedRows);const after=dbSnapshot();assert.deepEqual(after.workers,before.workers.filter(r=>r.name!==blank));for(const key of Object.keys(before).filter(k=>k!=='workers'))assert.deepEqual(after[key],before[key],key);
  });
}

async function payrollStatesPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const name='QA Half Day Worker';let id;
  const query=(sql,...args)=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return db.prepare(sql).all(...args).map(r=>({...r}))}finally{db.close()}};
  const today=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Kolkata',year:'numeric',month:'2-digit',day:'2-digit'}).format(new Date());
  await run('bulk attendance four states retain a single row and exact half-paise rounding',async()=>{
    await go('labour','Payroll & Attendance');let d;if(!process.env.HISAB_QA_ONLY){await button('Add Worker').click();d=page.getByRole('dialog');await d.locator('#w-name').fill(name);await d.locator('#w-sal').fill('500.25');await button('Save Worker',d).click();await d.waitFor({state:'hidden'})}id=query('SELECT id FROM labour_staff WHERE name=?',name)[0].id;
    const otherAttendance=()=>query('SELECT * FROM labour_attendance WHERE labour_id<>? ORDER BY id',id).map(({updated_at,...row})=>row);const protectedRows=otherAttendance();
    for(const [label,status] of [['Present','present'],['Absent','absent'],['Unmarked','unmarked'],['Half Day','half_day']]) {
      await button("Mark Today's Attendance").click();d=page.getByRole('dialog');await d.locator('#bulk-att-search').fill(name);await d.getByRole('group',{name:'Attendance for '+name,exact:true}).getByRole('button',{name:label,exact:true}).click();await button('Save Attendance',d).click();await d.waitFor({state:'hidden'});
      const rows=query('SELECT status,daily_rate_snapshot_paise rate FROM labour_attendance WHERE labour_id=? AND att_date=?',id,today);if(status==='unmarked')assert.deepEqual(rows,[]);else assert.deepEqual(rows,[{status,rate:50025}]);assert.deepEqual(otherAttendance(),protectedRows);
    }
    const row=page.getByRole('row').filter({hasText:name});assert.match(await row.innerText(),/250\.13/);
  });if(!id)return;
  await run('half-day wage payment and reversal preserve original and exact net liability',async()=>{
    await go('labour','Payroll & Attendance');let row=page.getByRole('row').filter({hasText:name});await row.getByTitle('Pay Wages',{exact:true}).click();let d=page.getByRole('dialog');assert.equal(Number(await d.locator('#p-amt').inputValue()),250.13);await button('Confirm Wage Payment',d).click();await d.waitFor({state:'hidden'});
    const payments=query('SELECT id,net_paid_paise,is_reversed FROM labour_payments WHERE labour_id=?',id);assert.equal(payments.length,1);assert.equal(payments[0].net_paid_paise,25013);assert.equal(payments[0].is_reversed,0);
    await row.getByTitle('Worker Details & Statement',{exact:true}).click();d=page.getByRole('dialog');await d.getByTitle('Reverse Payment',{exact:true}).click();await toast('Wage payment reversed cleanly');assert.deepEqual(query('SELECT id,net_paid_paise,is_reversed FROM labour_payments WHERE labour_id=?',id),[{...payments[0],is_reversed:1}]);assert.ok(query('SELECT source_type FROM journal_entries WHERE source_id=?',payments[0].id).some(r=>r.source_type==='LABOUR_PAYMENT_REV'));assert.equal(await d.getByTitle('Reverse Payment',{exact:true}).count(),0);await d.getByRole('button',{name:'Close modal',exact:true}).click();await d.waitFor({state:'hidden'});assert.match(await row.innerText(),/250\.13/);assert.equal(dbSnapshot().journal.reduce((sum,r)=>sum+r.debit_paise-r.credit_paise,0),0);
  });
  await run('worker profile edit and archive preserve outstanding wages and original history',async()=>{
    await go('labour','Payroll & Attendance');const row=page.getByRole('row').filter({hasText:name});await row.getByTitle('Edit Worker Profile',{exact:true}).click();const d=page.getByRole('dialog');await d.locator('#w-role').fill('QA half-day operator');await button('Save Worker',d).click();await d.waitFor({state:'hidden'});assert.equal(query('SELECT role FROM labour_staff WHERE id=?',id)[0].role,'QA half-day operator');const before=dbSnapshot();const att=query('SELECT * FROM labour_attendance WHERE labour_id=? ORDER BY id',id);const pays=query('SELECT * FROM labour_payments WHERE labour_id=? ORDER BY id',id);await row.getByTitle('Archive Worker',{exact:true}).click();await toast('Worker archived');assert.equal(query('SELECT is_active FROM labour_staff WHERE id=?',id)[0].is_active,0);assert.deepEqual(query('SELECT * FROM labour_attendance WHERE labour_id=? ORDER BY id',id),att);assert.deepEqual(query('SELECT * FROM labour_payments WHERE labour_id=? ORDER BY id',id),pays);assert.deepEqual(dbSnapshot(),before);await row.waitFor({state:'hidden'});
  });
}

async function authSettingsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
  const alternate='QA-Rotated#20261205';
  const account=()=>{const db=new DatabaseSync(mainDb,{readOnly:true});try{return {...db.prepare('SELECT password_hash,failed_attempts FROM auth_account').get()}}finally{db.close()}};
  await run('wrong current password and same-password rejection preserve credential and financial records',async()=>{
    await go('settings','Business Settings');const before=dbSnapshot(),hash=account().password_hash;
    await page.getByPlaceholder('Current PIN',{exact:true}).fill('IncorrectSynthetic#1');await page.getByPlaceholder('New PIN (6+)',{exact:true}).fill(alternate);await button('Update PIN').click();await page.getByText('Current password is incorrect',{exact:false}).first().waitFor();assert.equal(account().password_hash,hash);assert.equal(account().failed_attempts,1);assert.deepEqual(dbSnapshot(),before);
    await page.getByPlaceholder('Current PIN',{exact:true}).fill(pin);await page.getByPlaceholder('New PIN (6+)',{exact:true}).fill(pin);await button('Update PIN').click();await page.getByText('New password must differ from current password',{exact:false}).first().waitFor();assert.equal(account().password_hash,hash);assert.deepEqual(dbSnapshot(),before);
  });
  await run('UI password rotation revokes competing session and restored password reauthenticates',async()=>{
    const before=dbSnapshot();await page.evaluate(async pin=>{const s=await window.__TAURI_INTERNALS__.invoke('cmd_login',{username:'business',password:pin});window.__hisabCompetingToken=s.token},pin);
    const hash=account().password_hash;await page.getByPlaceholder('Current PIN',{exact:true}).fill(pin);await page.getByPlaceholder('New PIN (6+)',{exact:true}).fill(alternate);await button('Update PIN').click();await toast('Password / PIN updated');assert.notEqual(account().password_hash,hash);assert.equal(account().failed_attempts,0);
    const revoked=await page.evaluate(async()=>{try{await window.__TAURI_INTERNALS__.invoke('cmd_get_business_profile',{token:window.__hisabCompetingToken});return false}catch(error){return JSON.parse(String(error)).code==='UNAUTHORIZED'}finally{delete window.__hisabCompetingToken}});assert.equal(revoked,true);
    await button('Lock / Sign Out').click();await button('Unlock Hisab Vault').waitFor();await page.getByPlaceholder('Enter password').fill(alternate);await button('Unlock Hisab Vault').click();await button('Lock / Sign Out').waitFor();await go('settings','Business Settings');
    await page.getByPlaceholder('Current PIN',{exact:true}).fill(alternate);await page.getByPlaceholder('New PIN (6+)',{exact:true}).fill(pin);await button('Update PIN').click();await toast('Password / PIN updated');await button('Lock / Sign Out').click();await button('Unlock Hisab Vault').waitFor();await login();assert.deepEqual(dbSnapshot(),before);
  });
}

// Runs only after the normal bootstrap has created a fresh, isolated dataset.
async function partyCutoffPhase() {
  const target = 'QA Cutoff Target';
  const other = 'QA Cutoff Protected Party';
  const cutoff = '2011-01-01';
  const query = (sql, ...args) => {
    const db = new DatabaseSync(mainDb, { readOnly: true });
    try { return db.prepare(sql).all(...args).map(row => ({ ...row })); }
    finally { db.close(); }
  };
  const openParty = async name => {
    await go('customers', 'Customers');
    await page.getByText(name, { exact: true }).first().click();
    await title(name).waitFor();
  };
  const sale = async (date, price) => {
    await button('Add Sale').click();
    const dialog = page.getByRole('dialog');
    await dialog.getByPlaceholder('Type or pick product name...').fill('QA Cutoff Fan');
    const fields = dialog.locator('input[inputmode=decimal]');
    await fields.nth(0).fill('1');
    await fields.nth(1).fill(price);
    await dialog.locator('#sale-date').fill(date);
    await button('Save Transaction', dialog).click();
    await dialog.waitFor({ state: 'hidden' });
  };
  const payment = async amount => {
    await button('Add Payment').click();
    const dialog = page.getByRole('dialog');
    await dialog.locator('#pay-amt').fill(amount);
    await dialog.locator('#pay-date').fill('2010-07-01');
    await button('Save Payment', dialog).click();
    await dialog.waitFor({ state: 'hidden' });
  };

  const seeded = await run('seed isolated party cutoff fixture through normal UI', async () => {
    await addCustomer(target, '50');
    await addCustomer(other, '17');
    await openParty(target);
    await sale('2010-06-01', '120');
    await sale(cutoff, '30');
    await payment('25');
    await openParty(other);
    await payment('2');
  });
  if (!seeded) return;

  await run('party cutoff deletes exactly eligible IDs and preserves financial state on repeat', async () => {
    const { id } = query('SELECT id FROM customers WHERE name=?', target)[0];
    const rows = () => query("SELECT * FROM transactions WHERE customer_id<>? OR category<>'OPENING' ORDER BY id", id);
    const original = rows();
    const eligible = original.filter(row => row.customer_id === id && row.tx_date < cutoff);
    assert.deepEqual(eligible.map(row => [row.category, row.amount_paise]).sort(), [['PAYMENT', 2500], ['SALE', 12000]]);
    const eligibleIds = new Set(eligible.map(row => row.id));
    const protectedRows = original.filter(row => !eligibleIds.has(row.id));
    assert.equal(protectedRows.length, 3);
    const before = dbSnapshot();
    assert.deepEqual(before.customers, [
      {name: other, current_due_paise: 1700 - 200},
      {name: target, current_due_paise: 5000 + 12000 - 2500 + 3000},
    ]);
    const gross = () => query('SELECT account_id, SUM(debit_paise) debit, SUM(credit_paise) credit FROM journal_lines GROUP BY account_id ORDER BY account_id');
    const accounts = gross();
    assert.equal(accounts.reduce((sum, row) => sum + row.debit - row.credit, 0), 0);
    const items = () => query('SELECT * FROM transaction_items ORDER BY id');
    const protectedItems = items().filter(row => !eligibleIds.has(row.transaction_id));
    assert.equal(protectedItems.length, 1);
    for (const count of [2, 0]) {
      await openParty(target);
      await button('Manage Records').click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('button', { name: /^C\. Delete Before Cutoff Date/ }).click();
      await dialog.locator('input[type=date]').fill(cutoff);
      await button('Preview Impact', dialog).click();
      const execute = button('Execute Permanent Cleanup', dialog);
      await execute.waitFor();
      assert.match(await dialog.innerText(), new RegExp('Transactions:\\s*' + count + '\\b'));
      await dialog.getByRole('checkbox').check();
      await dialog.getByPlaceholder('Owner PIN / Password *', { exact: true }).fill(pin);
      await dialog.getByPlaceholder('Type DELETE PERMANENTLY *', { exact: true }).fill('DELETE PERMANENTLY');
      await execute.click();
      await dialog.waitFor({ state: 'hidden' });
      const after = dbSnapshot();
      assert.deepEqual(rows(), protectedRows);
      assert.deepEqual(items(), protectedItems);
      assert.deepEqual(query("SELECT doc_kind, amount_paise FROM transactions WHERE customer_id=? AND category='OPENING'", id),
        [{doc_kind: 'OPENING_RECEIVABLE', amount_paise: 5000 + 12000 - 2500}]);
      assert.deepEqual(gross(), accounts);
      for (const key of ['customers', 'workers', 'attendance', 'payroll', 'expenses', 'invoices', 'receipts']) {
        assert.deepEqual(after[key], before[key], key);
      }
    }
    return { deletedIds: [...eligibleIds], protectedIds: protectedRows.map(row => row.id), carryPaise: 14500, repeatedDeleted: 0 };
  });
}

async function main() {
  if(phase==='auth-settings') return authSettingsPhase();
  if(phase==='payroll-states') return payrollStatesPhase();
  if(phase==='worker-cleanup') return workerCleanupPhase();
  if(phase==='shared-ui') return sharedUiPhase();
  if(phase==='payment-boundaries') return paymentBoundariesPhase();
  if(phase==='multi-sale') return multiSalePhase();
  if(phase==='stale-ui') return staleUiPhase();
  if(phase==='supplier-reset') return supplierResetPhase();
  if(phase==='settings') return settingsPhase();
  if(phase==='response-check') return responseCheckPhase();
  if(phase==='resources') return resourcesPhase();
  if(phase==='recovery-guards') return recoveryGuardsPhase();
  if(phase==='ipc-negative') return ipcNegativePhase();
  if(phase==='corrections') return correctionsPhase();
  if(phase==='worker-guards') return workerGuardsPhase();
  if(phase==='exports') return exportsPhase();
  if(phase==='payroll') return payrollPhase();
  if(phase==='eligible') return eligiblePhase();
  if(phase==='smoke') {
    assert.ok(fs.existsSync(mainDb));await launch();await login();
    await run('rebuilt payload opens preserved database and all main pages',async()=>{
      const before=dbSnapshot();
      for(const [route,label] of [['customers','Customers'],['sales','Sales & Product Transactions'],['payments','Payments'],['labour','Payroll & Attendance'],['analytics','Business Analysis'],['settings','Business Settings'],['dashboard','Dashboard']])await go(route,label);
      assert.deepEqual(dbSnapshot(),before);
    });return;
  }

  if(phase==='holds') return holdsPhase();
  if(phase==='monitoring') return monitoringPhase();
  if(phase==='supplier') return supplierPhase();
  assert.equal(fs.existsSync(data), false, 'Require a fresh isolated campaign directory');
  fs.mkdirSync(artifactDir);
  const startup=await run('fresh SQLite schema and mandatory PIN replacement',async()=>{
    const startupMs=await launch();
    assert.ok(fs.existsSync(path.join(data,'.hisab-initialized')));
    await close();
    const db=new DatabaseSync(mainDb);
    try {
      assert.equal(db.prepare('SELECT max(version) AS version FROM schema_migrations').get().version,8);
      assert.equal(db.prepare('SELECT must_change_password FROM auth_account').get().must_change_password,1);
      // Configure only the test account, retaining the runtime's initial PIN rotation flag.
      assert.equal(db.prepare('UPDATE auth_account SET password_hash=?').run(initialHash).changes,1);
    } finally { db.close(); }
    assert.equal(dbSnapshot().customers.length,0);
    await launch();
    await page.getByPlaceholder('Enter password').fill(initialPin);
    await button('Unlock Hisab Vault').click();
    await title('Replace the default PIN').waitFor();
    await page.getByLabel('Current PIN',{exact:true}).fill(initialPin);
    await page.getByLabel('New PIN or password',{exact:true}).fill(pin);
    await page.getByLabel('Confirm new PIN or password',{exact:true}).fill(pin);
    await button('Update PIN').click();
    await button('Unlock Hisab Vault').waitFor();
    await login();
    return {startupMs};
  });
  if(!startup) return;
  if(phase==='party-cutoff') {
    await partyCutoffPhase();
    if (report.cases.some(c => c.status === 'FAIL')) return;
    await paymentBoundariesPhase({ ready: true, only: 'negative' });
    await exportsPhase({ ready: true, only: 'fix' });
    return;
  }
  const routes=[['customers','Customers'],['sales','Sales & Product Transactions'],['payments','Payments'],
    ['expenses','Business Expenses'],['labour','Payroll & Attendance'],['invoice','Invoices'],
    ['analytics','Business Analysis'],['settings','Business Settings'],['dashboard','Dashboard']];
  for(const [route,text] of routes) await run(`navigate ${route}`,async()=>{
    await go(route,text);
    const labels=(await page.locator('main button:visible, main input:visible, main select:visible').evaluateAll(elements=>elements.map(e=>
      (e.getAttribute('aria-label') || e.getAttribute('title') || e.innerText || e.placeholder || e.id || '').trim()).filter(Boolean)));
    report.routes[route]=[...new Set(labels)];
    return labels.length;
  });
  await run('sales and payment filters, all analysis tabs',async()=>{
    await go('sales','Sales & Product Transactions');
    const direction=page.getByLabel('Filter by direction',{exact:true});
    assert.ok(await direction.isVisible());
    await direction.selectOption({index:1});
    assert.notEqual(await direction.inputValue(),'');
    await go('payments','Payments');
    const method=page.getByLabel('Filter by payment method',{exact:true});
    await method.selectOption({index:1});
    assert.notEqual(await method.inputValue(),'');
    await go('analytics','Business Analysis');
    for(const tab of await page.getByRole('tab').all()) {
      await tab.click(); assert.equal(await tab.getAttribute('aria-selected'),'true');
      await page.getByRole('tabpanel').waitFor();
    }
  });
  await run('empty customer form and cancellation preserve accounts',async()=>{
    await go('customers','Customers');
    const opening=dbSnapshot();
    await button('Add Customer').click();
    const dialog=page.getByRole('dialog');
    await button('Create Customer',dialog).click();
    assert.ok(await dialog.isVisible());
    assert.equal(await dialog.locator('#cust-name').evaluate(el=>el.validity.valueMissing),true);
    await button('Cancel',dialog).click();
    await dialog.waitFor({state:'hidden'});
    assert.deepEqual(dbSnapshot(),opening);
  });
  const created=await run('create customer with Rs 500 opening receivable',async()=>{
    await addCustomer(customer,'500');
    assert.equal(dbSnapshot().customers.find(c=>c.name===customer).current_due_paise,50000);
  });
  if(!created) return;
  await run('customer find, edit and persisted notes',async()=>{
    await go('customers','Customers');
    const find=page.getByPlaceholder('Search customer by name, business name or mobile...',{exact:true});
    await find.fill('does-not-exist-qa');
    await page.getByText(customer,{exact:true}).waitFor({state:'hidden'});
    await find.fill('Campaign Electricals');
    await button(`Edit ${customer}`).click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('textarea').fill('Synthetic audited customer notes');
    await button('Save Changes',dialog).click();
    await toast('Customer updated');
    const db=new DatabaseSync(mainDb,{readOnly:true});
    try { assert.equal(db.prepare('SELECT notes FROM customers WHERE name=?').get(customer).notes,'Synthetic audited customer notes'); }
    finally { db.close(); }
  });
  await run('enter payment with receipt and independently reconcile due',async()=>{
    await openCustomer();
    await button('Add Payment').click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('#pay-amt').fill('125.50');
    await dialog.locator('input[type=file]').setInputFiles({name:'synthetic-receipt.png',mimeType:'image/png',buffer:receipt});
    await toast('Attached synthetic-receipt.png');
    await button('Save Payment',dialog).click();
    await toast('Payment saved');
    const state=dbSnapshot();
    assert.equal(state.customers.find(c=>c.name===customer).current_due_paise,37450);
    const payments=state.transactions.filter(r=>r.category==='PAYMENT');
    assert.equal(payments.length,1);
    assert.equal(payments[0].amount_paise,12550);
    assert.deepEqual(state.receipts.map(a=>a.sha256),[receiptSha]);
  });
  await run('editable duplicate review requires a fresh confirmation',async()=>{
    const before=dbSnapshot();
    await openCustomer();
    await button('Add Payment').click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('#pay-amt').fill('125.50');
    await button('Save Payment',dialog).click();
    await button('Confirm Separate Payment',dialog).waitFor();
    await dialog.locator('#pay-ref').fill('QA-duplicate-review-edit');
    await button('Save Payment',dialog).waitFor();
    await button('Save Payment',dialog).click();
    await button('Confirm Separate Payment',dialog).waitFor();
    await button('Cancel',dialog).click();
    await dialog.waitFor({state:'hidden'});
    assert.deepEqual(dbSnapshot(),before);
  });
  await run('customer PDF and Excel export',async()=>{
    await openCustomer();
    for(const [caption,sig] of [['Export PDF','%PDF-'],['Export Excel','PK']]){
      const [download]=await Promise.all([page.waitForEvent('download',{timeout:12000}),button(caption).click()]);
      const file=path.join(artifactDir,download.suggestedFilename());
      await download.saveAs(file);
      assert.ok(fs.readFileSync(file).subarray(0,sig.length).equals(Buffer.from(sig)));
    }
  });
  await run('record paid expense and reconcile journal',async()=>{
    await go('expenses','Business Expenses');
    await page.getByRole('button',{name:/Add Expense/}).first().click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('#exp-desc').fill('Synthetic courier cost');
    await dialog.locator('#exp-amt').fill('46.25');
    await button('Save Expense',dialog).click();
    await toast('Expense recorded');
    const s=dbSnapshot();
    assert.ok(s.expenses.some(e=>e.description==='Synthetic courier cost'&&e.amount_paise===4625));
    assert.equal(s.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  await run('product sent, decimal quantity, due and balanced journal',async()=>{
    await openCustomer();
    await button('Add Sale').click();
    const dialog=page.getByRole('dialog');
    await dialog.getByPlaceholder('Type or pick product name...').fill('Synthetic fan filter');
    await dialog.locator('input[inputmode=decimal]').first().fill('2.5');
    await dialog.getByPlaceholder('0.00').first().fill('60.40');
    await button('Save Transaction',dialog).click();
    await toast('Product Sent recorded');
    const snap=dbSnapshot();
    assert.equal(snap.customers.find(c=>c.name===customer).current_due_paise,52550);
    assert.equal(snap.transactions.find(r=>r.category==='SALE'&&r.transaction_type==='sent').amount_paise,15100);
    assert.equal(snap.journal.reduce((t,l)=>t+l.debit_paise-l.credit_paise,0),0);
  });
  await run('add daily worker and persist attendance',async()=>{
    await go('labour','Payroll & Attendance');
    await button('Add Worker').click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('#w-name').fill('Synthetic Floor Worker');
    await dialog.locator('#w-sal').fill('450.50');
    await button('Save Worker',dialog).click();
    await toast('Worker added');
    const row=page.getByRole('row').filter({hasText:'Synthetic Floor Worker'});
    const today = new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Kolkata',year:'numeric',month:'2-digit',day:'2-digit'}).format(new Date());
    await button(`Synthetic Floor Worker ${today} (unmarked)`,row).click();
    await button(`Synthetic Floor Worker ${today} (present)`,row).waitFor();
    const snap=dbSnapshot();
    assert.deepEqual(snap.workers,[{name:'Synthetic Floor Worker',salary_paise:45050}]);
    assert.deepEqual(snap.attendance,[{status:'present'}]);
  });
  await run('pay daily earnings and reconcile payroll journal',async()=>{
    await go('labour','Payroll & Attendance');
    const row=page.getByRole('row').filter({hasText:'Synthetic Floor Worker'});
    await row.getByTitle('Pay Wages').click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('#p-amt').fill('450.50');
    await button('Confirm Wage Payment',dialog).click();
    await toast('Wage payment recorded');
    const snap=dbSnapshot();
    assert.deepEqual(snap.payroll,[{net_paid_paise:45050}]);
    assert.equal(snap.journal.reduce((total,row)=>total+row.debit_paise-row.credit_paise,0),0);
  });
  await run('non-GST invoice and PDF total',async()=>{
    await go('invoice','Invoices');
    await button('Non-GST Bill').click();
    await page.getByText('Search customer by name, business or phone...',{exact:true}).click();
    await page.getByPlaceholder('Type prefix to filter all customers...').fill(customer);
    await page.getByText(customer,{exact:true}).first().click();
    await page.getByPlaceholder('Type or pick product name...').first().fill('Synthetic invoice part');
    await page.getByPlaceholder('Qty',{exact:true}).first().fill('2');
    await page.getByPlaceholder('Rate ₹').first().fill('30.25');
    const [download]=await Promise.all([
      page.waitForEvent('download',{timeout:12000}),
      button('Save & Export Invoice PDF').click(),
    ]);
    const file=path.join(artifactDir,download.suggestedFilename());
    await download.saveAs(file);
    assert.ok(fs.readFileSync(file).subarray(0,5).equals(Buffer.from('%PDF-')));
    const snap=dbSnapshot();
    assert.equal(snap.invoices.length,1);
    assert.equal(snap.invoices[0].total_amount_paise,6050);
    assert.equal(snap.invoices[0].is_gst_invoice,0);
  });
  await run('GST invoice with independent 18 percent tax and non-GST invoice preservation',async()=>{
    await go('invoice','Invoices');
    const saved = dbSnapshot().invoices.find(row=>row.is_gst_invoice===0).invoice_number;
    await page.waitForFunction(previous=>{const field=document.querySelector('#inv-no'); return Boolean(field?.value && field.value!==previous)}, saved);
    await button('GST Tax Invoice').click();
    const noCustomer = page.getByText('Search customer by name, business or phone...',{exact:true});
    if(await noCustomer.isVisible()){
      await noCustomer.click();
      await page.getByPlaceholder('Type prefix to filter all customers...').fill(customer);
      await page.getByText(customer,{exact:true}).first().click();
    } else {
      await page.getByText(customer,{exact:true}).first().waitFor();
    }
    await page.getByPlaceholder('Type or pick product name...').first().fill('Synthetic GST motor');
    await page.getByPlaceholder('Qty',{exact:true}).first().fill('2');
    await page.getByPlaceholder('Rate ₹').first().fill('50.00');
    await page.getByLabel('GST mode',{exact:true}).selectOption('intra');
    await page.getByPlaceholder('CGST %',{exact:true}).fill('9');
    await page.getByPlaceholder('SGST %',{exact:true}).fill('9');
    const get=page.waitForEvent('download',{timeout:12000});
    await button('Save & Export Invoice PDF').click();
    const file=await get;
    await file.saveAs(path.join(artifactDir,'gst-invoice.pdf'));
    assert.equal(fs.readFileSync(path.join(artifactDir,'gst-invoice.pdf')).subarray(0,5).toString(),'%PDF-');
    const invoices=dbSnapshot().invoices;
    assert.equal(invoices.find(row=>row.is_gst_invoice===1).total_amount_paise,11800);
    assert.equal(invoices.find(row=>row.is_gst_invoice===0).total_amount_paise,6050);
  });
  await run('dashboard exact expense payroll and net cash totals',async()=>{
    await go('dashboard','Dashboard');
    await button('All Time').click();
    for (const [label,amount] of [
      ['Business Expenses (Period)','₹46.25'],
      ['Payroll Expenses (Period)','₹450.50'],
      ['Net Cash Movement (Period)','-₹371.25'],
    ]) {
      await page.getByText(label,{exact:true}).locator('..').getByText(amount,{exact:true}).waitFor();
    }
  });
  const restored=await run('manual backup, later write, restore verified earlier ledger',async()=>{
    await go('settings','Business Settings');
    const expected=dbSnapshot();
    const before=new Set(fs.readdirSync(path.join(data,'backups')));
    await button('Create Backup Now').click();
    let id;
    for(let i=0;i<60&&!id;i++){
      id=fs.readdirSync(path.join(data,'backups')).find(v=>!before.has(v)&&v.startsWith('hisab_backup_')&&v.endsWith('_manual')&&fs.existsSync(path.join(data,'backups',v,'manifest.json')));
      if(!id)await delay(250);
    }
    assert.ok(id);
    await addCustomer('Later Synthetic Customer');
    assert.ok(dbSnapshot().customers.some(c=>c.name==='Later Synthetic Customer'));
    await go('settings','Business Settings');
    const row=page.getByText(id,{exact:true}).locator('../..');
    await button('Restore',row).click();
    const dialog=page.getByRole('dialog');
    await dialog.getByPlaceholder('Current PIN / password',{exact:true}).fill(pin);
    await dialog.getByPlaceholder('Type RESTORE',{exact:true}).fill('RESTORE');
    await button('Confirm Restore',dialog).click();
    await button('Unlock Hisab Vault').waitFor();
    await login();
    assert.deepEqual(dbSnapshot(),expected);
    await openCustomer();
    await page.screenshot({path:path.join(artifactDir,'recovered-customer.png')});
    return true;
  });
  await run('abrupt process exit after acknowledged commit and exact reopen',async()=>{
    const exact=dbSnapshot();
    await close(true);
    const startupMs=await launch();
    await login();
    assert.deepEqual(dbSnapshot(),exact);
    return {startupMs,restoreCompleted:restored === true};
  });
  await run('preview and commit eligible historical cleanup while retaining the exact customer due',async()=>{
    await openCustomer();
    await button('Add Payment').click();
    const payment=page.getByRole('dialog');
    await payment.locator('#pay-amt').fill('10.51');
    await payment.locator('#pay-date').fill('2016-03-31');
    await button('Save Payment',payment).click();
    await toast('Payment saved');
    const before=dbSnapshot();
    const historic=before.transactions.find(r=>r.category==='PAYMENT'&&r.amount_paise===1051);
    const current=before.transactions.find(r=>r.category==='PAYMENT'&&r.amount_paise===12550);
    assert.ok(historic&&current);
    await go('settings','Business Settings');
    await button('Delete Records Before Date').click();
    const dialog=page.getByRole('dialog');
    await dialog.locator('input[type=date]').fill('2017-04-01');
    await button('Preview Impact',dialog).click();
    const commit=button('Execute Permanent Cleanup',dialog);
    await commit.waitFor();
    assert.ok(await commit.isDisabled());
    assert.deepEqual(dbSnapshot(),before);
    await dialog.getByRole('checkbox').check();
    await dialog.getByPlaceholder('Owner PIN / Password *',{exact:true}).fill(pin);
    await dialog.getByPlaceholder('Type DELETE PERMANENTLY *',{exact:true}).fill('DELETE PERMANENTLY');
    await commit.click();
    await dialog.waitFor({state:'hidden'});
    const after=dbSnapshot();
    assert.deepEqual(after.customers,before.customers);
    assert.equal(after.transactions.some(r=>r.id===historic.id),false);
    assert.ok(after.transactions.some(r=>r.id===current.id));
    const sum=rows=>rows.reduce((total,row)=>total+row.debit_paise-row.credit_paise,0);
    assert.equal(sum(after.journal),sum(before.journal));
  });

}
main().catch(error=>{report.fatal=String(error)}).finally(async()=>{
  try{await close()}catch(error){report.cleanupError=String(error)}
  fs.writeFileSync(path.join(root,'hisab-qa-results-'+runId+'-'+phase+(process.env.HISAB_QA_ATTEMPT||'')+'.json'),JSON.stringify(report,null,2));
  process.exitCode=report.fatal||report.cleanupError||report.cases.some(c=>c.status==='FAIL')?1:0;
});
