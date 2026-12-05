#!/usr/bin/env python3
"""Read-only reconciliation for the saved monitored2 register export fixture."""
import argparse,json,sqlite3
from decimal import Decimal
from pathlib import Path
import openpyxl
import pymupdf
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);p.add_argument('database',type=Path);a=p.parse_args()
c=sqlite3.connect(a.database.resolve().as_uri()+'?mode=ro',uri=True)
assert c.execute('PRAGMA integrity_check').fetchone()==('ok',)
assert not c.execute('PRAGMA foreign_key_check').fetchall()
dues=dict(c.execute('SELECT name,current_due_paise FROM customers'))
assert dues=={'Campaign Electricals':51499,'QA Fan Supplier':-225125,'QA Settled Cleanup Party':0}
assert c.execute("SELECT SUM(amount_paise) FROM transactions WHERE category='SALE' AND transaction_type='sent'").fetchone()[0]==15100
assert c.execute("SELECT SUM(amount_paise) FROM transactions WHERE category='SALE' AND transaction_type='received'").fetchone()[0]==375150
money=lambda v:int(Decimal(str(v))*100)
def rows(file,sheet):
 return list(openpyxl.load_workbook(a.directory/file,data_only=False)[sheet].iter_rows(values_only=True))
def keyed(file,sheet):return {r[0]:r[1] for r in rows(file,sheet) if r[0]}
customers=rows('customers-xlsx.xlsx','Customers')
assert {r[0]:money(r[7]) for r in customers[1:]}==dues
sales=rows('sales-xlsx.xlsx','Sales Register')
assert len(sales)==7
assert {(r[1],r[2],money(r[5]),money(r[6])) for r in sales[4:-1]}=={('QA Fan Supplier','Product Received',125050,375150),('Campaign Electricals','Product Sent',6040,15100)}
payments=rows('payments-xlsx.xlsx','Payments Register')
assert len(payments)==7
assert {(r[1],r[2],money(r[5])) for r in payments[4:-1]}=={('QA Fan Supplier','Payment Given',150025),('Campaign Electricals','Payment Received',12550)}
assert money(payments[-1][-1])==-137475
expenses=rows('expenses-xlsx.xlsx','Expenses')
assert len(expenses)==6 and expenses[4][2]=='Synthetic courier cost' and money(expenses[4][6])==4625 and money(expenses[-1][6])==4625
worker=rows('worker-statement-xlsx.xlsx','Advances');assert worker[4][0]=='No advance entries.'
worker_id=c.execute('SELECT id FROM labour_staff WHERE name=?',('QA Correction Worker',)).fetchone()[0]
assert c.execute('SELECT amount_paise,is_reversed FROM labour_advance_entries WHERE staff_id=?',(worker_id,)).fetchall()==[(12525,1)]
expected_pnl={'Sales Revenue (Product Sent)':15100,'Net Operating Revenue':15100,'Recorded Direct Product Cost':0,'Gross Profit':15100,'Operating Expenses':-4625,'Payroll Expenses':-45050,'Net Profit':-34575}
expected_cash={'Customer Payments Received':12550,'Total Cash In':12550,'Customer Payments Given':-150025,'Business Expense Payments':-4625,'Payroll Cash Paid':-45050,'Payroll Advances Paid':0,'Total Cash Out':-199700,'Net Cash Flow':-187150}
for f in a.directory.glob('analysis-*-xlsx.xlsx'):
 for sheet,expected in [('Profit & Loss',expected_pnl),('Cash Flow',expected_cash)]:
  k=keyed(f.name,sheet)
  for label,value in expected.items():assert money(k[label])==value,(f.name,label,k[label])
 balances=rows(f.name,'Customer Balances')[4:]
 assert {r[0]:money(r[7]) for r in balances}==dues
 assert rows(f.name,'Top Products')[4:]==[('Synthetic fan filter',2.5,151)]
required={'sales-pdf.pdf':['Product Sent (1 entries): Rs. 151.00','Rs. 3,751.50','QA supplier fan','Synthetic fan filter'], 'payments-pdf.pdf':['Rs. 125.50','Rs. 1,500.25','QA Fan Supplier'], 'expenses-pdf.pdf':['Rs. 46.25','Synthetic courier cost'], 'labour-pdf.pdf':['Active Workers: 2','Rs. 450.50','QA Correction Worker'], 'worker-statement-pdf.pdf':['QA Correction Worker','600.25','Available Advance: Rs. 0.00','No advance entries recorded.']}
pages=0
for f in a.directory.glob('*.pdf'):
 with pymupdf.open(f) as d:
  text=' '.join(' '.join(p.get_text().split()) for p in d);pages+=len(d)
  for token in required.get(f.name,[]):assert token in text,(f.name,token)
  if f.name.startswith('analysis-'):
   for token in ['Rs. 151.00','Rs. 46.25','Rs. 450.50','345.75','1,871.50','514.99','2,251.25']:assert token in text,(f.name,token)
  for page in d:
   for w in page.get_text('words'):assert page.rect.contains(pymupdf.Rect(w[:4])),(f.name,'out of page text')
for f in a.directory.glob('*.xlsx'):
 w=openpyxl.load_workbook(f,data_only=False)
 for sheet in w:
  for row in sheet:
   assert all(c.data_type!='e' for c in row),(f.name,'Excel error')
print(json.dumps({'status':'PASS','pdf_pages_checked':pages,'scope':'fixture register rows, seven analysis workbook totals/balances/products, PDF expected content and page bounds; manual layout review separate'}))
