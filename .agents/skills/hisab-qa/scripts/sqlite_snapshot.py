#!/usr/bin/env python3
"""Capture deterministic read-only SQLite evidence; compare snapshots by table."""
import argparse
import hashlib
import json
import sqlite3
import sys
from pathlib import Path
from urllib.parse import quote


def capture(path):
    resolved = Path(path).resolve(strict=True)
    db = sqlite3.connect('file:' + quote(str(resolved), safe='/') + '?mode=ro', uri=True)
    try:
        db.execute('PRAGMA query_only=ON')
        db.execute('BEGIN')
        integrity = [row[0] for row in db.execute('PRAGMA integrity_check')]
        foreign_keys = [list(row) for row in db.execute('PRAGMA foreign_key_check')]
        names = [r[0] for r in db.execute("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
        tables = {}
        for name in names:
            identifier = '"' + name.replace('"', '""') + '"'
            # Per-row hashes are sorted for deterministic order, including duplicate rows.
            row_hashes = []
            for row in db.execute('SELECT * FROM ' + identifier):
                serial = json.dumps(row, ensure_ascii=True, separators=(',', ':'), default=lambda b: {'blob_hex': b.hex()}).encode()
                row_hashes.append(hashlib.sha256(serial).digest())
            row_hashes.sort()
            digest = hashlib.sha256(b''.join(row_hashes)).hexdigest()
            tables[name] = {'count': len(row_hashes), 'sha256': digest}
        totals = {}
        if 'journal_lines' in names:
            totals['journal_debit_credit_paise'] = list(db.execute('SELECT COALESCE(SUM(debit_paise),0), COALESCE(SUM(credit_paise),0) FROM journal_lines').fetchone())
        if 'customers' in names:
            totals['customer_due_paise'] = db.execute('SELECT COALESCE(SUM(current_due_paise),0) FROM customers').fetchone()[0]
        return {'integrity_check': integrity, 'foreign_key_check': foreign_keys, 'tables': tables, 'totals': totals}
    finally:
        db.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--compare', action='store_true')
    parser.add_argument('first')
    parser.add_argument('second')
    args = parser.parse_args()
    if args.compare:
        a = json.loads(Path(args.first).read_text())
        b = json.loads(Path(args.second).read_text())
        changed = {n: {'before': a['tables'].get(n), 'after': b['tables'].get(n)} for n in sorted(a['tables'].keys() | b['tables'].keys()) if a['tables'].get(n) != b['tables'].get(n)}
        print(json.dumps({'changed_tables': changed, 'before_totals': a['totals'], 'after_totals': b['totals'], 'after_integrity': b['integrity_check'], 'after_foreign_key_violations': b['foreign_key_check']}, indent=2))
        return 0 if b['integrity_check'] == ['ok'] and not b['foreign_key_check'] else 1
    result = capture(args.first)
    output = Path(args.second)
    with output.open('x') as f:
        json.dump(result, f, indent=2)
        f.write('\n')
    print(f"{'PASS' if result['integrity_check'] == ['ok'] and not result['foreign_key_check'] else 'FAIL'}: {len(result['tables'])} tables; {output}")
    return 0 if result['integrity_check'] == ['ok'] and not result['foreign_key_check'] else 1


if __name__ == '__main__':
    sys.exit(main())
