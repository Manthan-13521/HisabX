#!/usr/bin/env python3
"""Verify saved full-phase fixture exports without writing workbook contents."""
import argparse
from decimal import Decimal
from pathlib import Path
import pymupdf
import openpyxl

parser=argparse.ArgumentParser()
parser.add_argument('directory',type=Path)
a=parser.parse_args()
def pdf(name,expected):
    with pymupdf.open(a.directory/name) as d:
        assert len(d)==1,(name,'unexpected page count')
        text=' '.join(d[0].get_text().split())
        for token in expected: assert token in text,(name,token)
        for word in d[0].get_text('words'):
            assert d[0].rect.contains(pymupdf.Rect(word[:4])),(name,'text outside page')
pdf('gst-invoice.pdf',['TAX INVOICE','INV-0002','Campaign Electricals','Synthetic GST motor','2.00 Pcs','50.00','100.00','CGST (9.00%) Rs. 9.00','SGST (9.00%) Rs. 9.00','TOTAL AMOUNT Rs. 118.00','ONE HUNDRED AND EIGHTEEN RUPEES ONLY'])
pdf('hisab_invoice_INV-0001.pdf',['BILL OF SUPPLY','INV-0001','Campaign Electricals','Synthetic invoice part','2.00 Pcs','30.25','60.50','SIXTY RUPEES AND FIFTY PAISE ONLY'])
pdf('hisab_customer_ledger_campaign_electricals_20261205.pdf',['Campaign Electricals','Rs. 374.50','Payment Received: Rs. 125.50','2 posted entries','500.00','125.50','UPI','Closing balance (Receivable) 374.50'])
w=openpyxl.load_workbook(a.directory/'hisab_customer_ledger_campaign_electricals_20261205.xlsx',data_only=False)
assert w.sheetnames==['Summary & Profile','Customer Ledger']
summary={r[0]:r[1] for r in w.worksheets[0].iter_rows(values_only=True) if len(r)>1 and r[0]}
for label,value in [('Opening Balance (Period)',0),('Product Sent',0),('Product Received',0),('Payment Received',12550),('Payment Given',0),('Adjustments Net',0),('Closing Period Balance',37450),('All-Time Current Balance',37450)]:
    assert Decimal(str(summary[label]))*100==value,(label,summary[label])
rows=list(w.worksheets[1].iter_rows(values_only=True))
assert len(rows)==5
assert rows[1][1]=='Opening Balance' and rows[1][5:7]==(0,0)
assert rows[2][1]=='Opening Balance' and rows[2][5:7]==(500,500)
assert rows[3][1]=='Payment Received' and rows[3][5:8]==(125.5,374.5,'upi')
assert rows[4][1]=='TOTALS' and rows[4][6]==374.5
for sheet in w:
    for row in sheet:
        assert all(c.data_type!='e' for c in row),'Spreadsheet error cell'
print('PASS: three complete one-page PDF fixture contents and both Excel sheets reconcile')
