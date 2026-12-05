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
const executable = path.join(root, 'release-acceptance', 'hisab-desktop.exe');
const artifactDir = path.join(root, 'hisab-qa-artifacts-'+runId);
const mainDb = path.join(data,'data','hisab.db');
const report = {appSha256: createHash('sha256').update(fs.readFileSync(executable)).digest('hex'), cases:[], routes:{}, browserErrors:[]};
assert.match(process.env.HISAB_QA_EXPECTED_SHA256 || '', /^[a-f0-9]{64}$/);
assert.equal(report.appSha256,process.env.HISAB_QA_EXPECTED_SHA256,'Application hash mismatch');
const port = 9564;
const phase=process.env.HISAB_QA_PHASE || 'full';
assert.ok(['full','supplier'].includes(phase));
const customer = phase==='supplier'?'QA Fan Supplier':'Campaign Electricals';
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
    return {tables,memory};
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
    fs.writeFileSync(path.join(root,'hisab-qa-progress-'+runId+'-'+phase+'.json'),JSON.stringify(report,null,2));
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
  if(browser){await browser.close().catch(()=>{});browser=undefined;page=undefined;}
  if(!kill && desktop && desktop.exitCode===null && desktop.signalCode===null) {
    ps(`$p=Get-Process -Id ${desktop.pid} -ErrorAction SilentlyContinue;if($p){[void]$p.CloseMainWindow()}`);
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

async function main() {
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
  fs.writeFileSync(path.join(root,'hisab-qa-results-'+runId+'-'+phase+'.json'),JSON.stringify(report,null,2));
  process.exitCode=report.fatal||report.cleanupError||report.cases.some(c=>c.status==='FAIL')?1:0;
});
