# CLI & Operation Reference (`aquasync-agent`)

Every command outputs structured JSON (`{ ok, command, appVersion, schemaVersion, dbInstanceId, dataDir, timestamp, data | error }`) and uses existing Rust business services over SQLite WAL (`busy_timeout = 5000ms`).

## Discovery & Auth
- `aquasync-agent help [--json]`
- `aquasync-agent capabilities --json`
- `aquasync-agent schema --json` — authoritative machine-readable schema generated from Rust.
- `aquasync-agent status [--json]` — checks DB path, `dbInstanceId`, `schemaVersion`, integrity & balance mismatches.
- `aquasync-agent auth login --username business --password-stdin --scope read|propose --agent-source codex`
- `aquasync-agent auth status` / `aquasync-agent auth logout`

## Read-Only Bounded Queries
- `aquasync-agent dashboard`
- `aquasync-agent profit summary [--timeframe 7d|30d|yearly|fy]`
- `aquasync-agent accounts trial-balance [--as-of YYYY-MM-DD]`
- `aquasync-agent accounts pnl [--start YYYY-MM-DD --end YYYY-MM-DD]`
- `aquasync-agent accounts balance-sheet [--as-of YYYY-MM-DD]`
- `aquasync-agent orders list [--status <STATUS>] [--customer-id <ID>] [--limit 25]`
- `aquasync-agent production list [--status <STATUS>] [--limit 25]`
- `aquasync-agent production boms`
- `aquasync-agent health scan`
- `aquasync-agent cost-analysis --item-id <ID> [--start YYYY-MM-DD --end YYYY-MM-DD]`
- `aquasync-agent planning generate [--customer-id <ID>] [--product-id <ID>] [--no-min-stock]`
- `aquasync-agent planning incoming list`
- `aquasync-agent planning drafts list`
- `aquasync-agent price-context --item-id <ID> [--customer-id <ID>]`
- `aquasync-agent customers search --name "<q>" [--phone "<p>"] [--has-due] [--page 1 --limit 20]`
- `aquasync-agent customers get --id <CUSTOMER_ID>`
- `aquasync-agent customers ledger --id <CUSTOMER_ID> [--page 1 --limit 25]`
- `aquasync-agent suppliers search --name "<q>" [--has-due] [--page 1 --limit 20]`
- `aquasync-agent products search --name "<q>" [--page 1 --limit 25]`
- `aquasync-agent stock movements [--item-id <ID>] [--page 1 --limit 25]`
- `aquasync-agent sales list [--customer-id <ID>] [--page 1 --limit 25]`
- `aquasync-agent purchases list [--supplier-id <ID>] [--page 1 --limit 25]`
- `aquasync-agent payments list [--customer-id <ID>] [--page 1 --limit 25]`
- `aquasync-agent expenses list [--category <CAT>] [--page 1 --limit 25]`
- `aquasync-agent labour list [--search "<q>"] [--page 1 --limit 25]`
- `aquasync-agent vehicles list`
- `aquasync-agent attachments inspect --file <PATH>` — verifies regular file, magic bytes (`PNG/JPEG/WebP/GIF/PDF`), size `<= 10 MB`, SHA-256 & duplicate match **without copying or modifying DB**.
- `aquasync-agent audit list [--batch-id <ID>] [--page 1 --limit 25]`

## Proposal Lifecycle (Permitted Operations)
Allowed `operation.type` tags:
`create_customer`, `update_customer`, `create_sale`, `create_payment`, `create_purchase`,
`create_sales_return`, `create_purchase_return`, `create_expense`, `create_order`,
`create_production_batch`, `attach_receipt`,
`create_inventory_item`, `update_inventory_item`, `stock_in`, `stock_out`, `archive_inventory_item`,
`create_labour_staff`, `update_labour_staff`, `archive_labour_staff`, `mark_attendance`,
`pay_labour`, `update_advance`, `create_vehicle`, `compensating_reversal`.

Commands:
- `aquasync-agent proposals create --file batch.json`
- `aquasync-agent proposals list [--status PENDING_APPROVAL] [--page 1 --limit 20]`
- `aquasync-agent proposals preview --id <PROPOSAL_ID>`
- `aquasync-agent proposals status --id <PROPOSAL_ID>`
- `aquasync-agent proposals apply --id <PROPOSAL_ID> [--approval-id <APPROVAL_ID>]` *(succeeds ONLY after owner approval in AquaSync UI)*
- `aquasync-agent proposals receipt --id <PROPOSAL_ID>`
