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
const report = {appSha256: createHash('sha256').update(fs.readFileSync(executable)).digest('hex'), cases:[], routes:{}, browserErrors:[]};
assert.match(process.env.HISAB_QA_EXPECTED_SHA256 || '', /^[a-f0-9]{64}$/);
assert.equal(report.appSha256,process.env.HISAB_QA_EXPECTED_SHA256,'Application hash mismatch');
const port = Number(process.env.HISAB_QA_PORT || '9564');
assert.ok(Number.isInteger(port)&&port>1024&&port<65536,'Invalid test port');
const phase=process.env.HISAB_QA_PHASE || 'full';
assert.ok(['full','supplier','monitoring','holds','smoke','eligible','payroll','exports','worker-guards','corrections','ipc-negative','recovery-guards','resources'].includes(phase));
const customer = phase==='supplier'?'QA Fan Supplier':phase==='eligible'?'QA Settled Cleanup Party':'Campaign Electricals';
const pin = 'CampaignDemo#42';
const initialPin = 'SyntheticQABootstrap#1';
const initialHash = '$argon2id$v=19$m=19456,t=2,p=1$//nA7tgKaGj/PxCwNjTfYQ$Z8rrG0vLbh037Lut7JVCk7Ge0znVpV2UVb6RHv7n6sk';
const receipt = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO5NMswAAAAASUVORK5CYII=', 'base64');
const receiptSha = createHash('sha256').update(receipt).digest('hex');
let desktop, browser, page;
const ps = script => execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',script],{encoding:'utf8',timeout:15000}).trim();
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

function auditSnapshot() {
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
    const memory=desktop&&desktop.exitCode===null?ps(`Get-Process -Id ${desktop.pid} -ErrorAction Stop | Select-Object WorkingSet64,PrivateMemorySize64,HandleCount | ConvertTo-Json -Compress`):null;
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

async function exportsPhase() {
  assert.ok(fs.existsSync(mainDb));await launch();await login();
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
  if(!process.env.HISAB_QA_ONLY) for(const [route,label] of [['customers','Customers'],['sales','Sales & Product Transactions'],['payments','Payments'],['expenses','Business Expenses'],['labour','Payroll & Attendance']]) {
    await run('export '+route+' PDF and Excel without business changes',async()=>{
      const before=dbSnapshot();await go(route,label);await save(route);assert.deepEqual(dbSnapshot(),before);
    });
  }
  await go('analytics','Business Analysis');
  for(const tab of (process.env.HISAB_QA_ONLY==='fix'?['Expenses','Payroll']:['Business Overview','Profit & Loss','Cash Flow','Customer Balances','Expenses','Payroll','Sales Analysis'])) {
    await run('export analysis '+tab,async()=>{
      const before=dbSnapshot();await page.getByRole('tab',{name:tab,exact:true}).click();await save('analysis-'+tab.replaceAll(/[^a-zA-Z0-9]/g,'_'));assert.deepEqual(dbSnapshot(),before);
    });
  }
  if(!process.env.HISAB_QA_ONLY) await run('worker statement PDF and Excel preserve payroll',async()=>{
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

async function main() {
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
      assert.equal(db.prepare('SELECT max(version) AS version FROM schema_migrations').get().version,7);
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
