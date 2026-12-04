// =====================================================================
// tests/security_audit_suite.rs — AquaSync V1.4 Daybreak Security Audit
// Permanent Regression Tests for Financial, Concurrency & Boundary Fixes
// =====================================================================

use aquasync_business_desktop_lib::auth::{
    change_password, login, require_owner_approval_session, DEFAULT_BOOTSTRAP_ARGON2_HASH,
};
use aquasync_business_desktop_lib::backup;
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::error::AppError;
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::proposals::{
    approve_proposal_batch, create_proposal_batch, CreateProposalBatchInput, ProposalItemInput,
};
use aquasync_business_desktop_lib::services::{
    accounting, business, customers, engine, exports, inventory, labour,
};
use aquasync_business_desktop_lib::storage;
use rusqlite::{params, Connection};
use tempfile::TempDir;

fn setup_sec_env() -> (TempDir, DbPaths, Connection, String, String) {
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    let ver = run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    assert_eq!(ver, 9);
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    let owner_sess = login(&conn, "business", "6250".into()).unwrap();
    let owner_acc_id = require_owner_approval_session(&conn, &owner_sess.token).unwrap();
    (dir, paths, conn, owner_acc_id, owner_sess.token)
}

fn assert_gl_and_stock_balanced(conn: &Connection) {
    assert_eq!(accounting::count_unbalanced_journal_entries(conn).unwrap(), 0);
    let tb = accounting::get_trial_balance(conn, None).unwrap();
    assert!(tb.is_balanced, "Trial balance mismatch");
    assert_eq!(customers::count_balance_mismatches(conn).unwrap(), 0);

    let bs = accounting::get_balance_sheet(conn, None).unwrap();
    let gl_inv = bs
        .assets
        .iter()
        .find(|a| a.account_id == accounting::ACC_INVENTORY)
        .map(|a| a.amount_paise)
        .unwrap_or(0);
    let subledger_inv: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(total_stock_value_paise), 0) FROM inventory_items WHERE is_archived = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        gl_inv, subledger_inv,
        "GL Inventory ({gl_inv}) diverged from inventory_items subledger ({subledger_inv})"
    );
}

fn sample_png_bytes() -> Vec<u8> {
    vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x00]
}

#[test]
fn test_sec_negative_stock_deficit_purchase_reconciles_gl_and_subledger() {
    let (_dir, _paths, mut conn, _owner, _tok) = setup_sec_env();

    business::update_business_profile(
        &mut conn,
        UpdateBusinessProfileInput {
            name: None,
            phone: None,
            address: None,
            gst_number: None,
            invoice_prefix: None,
            invoice_description: None,
            cgst_bps: None,
            sgst_bps: None,
            igst_bps: None,
            bank_name: None,
            bank_branch: None,
            bank_account: None,
            bank_ifsc: None,
            theme: None,
            auto_backup_enabled: None,
            backup_dir: None,
            backup_retention_days: None,
            inventory_valuation_method: None,
            gst_registration_type: None,
            gst_price_mode: None,
            allow_negative_stock: Some(true),
            financial_year_start_month: None,
        },
    )
    .unwrap();

    let cust = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Deficit Buyer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let sup = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Replenish Supplier".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Steel Cap".into(),
            sku: "SEC-CAP-1".into(),
            category: None,
            unit: "pcs".into(),
            minimum_stock_milli: 0,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: None,
            default_gst_bps: Some(0),
            default_sell_price_paise: Some(15_000),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();

    // Sell 2 pcs while stock is 0 (negative stock = -2.000)
    engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 2_000,
                price_paise: 15_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-10".into()),
            receipt_attachment_id: None,
            idempotency_key: "sec_neg_sale_1".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    // Purchase 5 pcs @ ₹100 (10_000 paise/pc = 50_000 total):
    // 2 pcs settle the -2 deficit -> COGS = 20_000; 3 pcs remain in stock = 30_000.
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: sup.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: item.id.clone(),
                name: item.name.clone(),
                qty_milli: 5_000,
                unit_cost_paise: 10_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 50_000,
            payment_method: Some("cash".into()),
            date: Some("2026-11-11".into()),
            receipt_attachment_id: None,
            idempotency_key: "sec_neg_purch_1".into(),
            notes: "".into(),
        },
    )
    .unwrap();

    let updated = inventory::get_inventory_item(&conn, &item.id).unwrap();
    assert_eq!(updated.current_stock_milli, 3_000);
    assert_eq!(updated.total_stock_value_paise, 30_000);
    assert_gl_and_stock_balanced(&conn);
}

#[test]
fn test_sec_sales_return_multi_row_reversal_and_custom_invoice_sequence() {
    let (_dir, _paths, mut conn, _owner, _tok) = setup_sec_env();

    let cust = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Multi Line Cust".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Valve Pro".into(),
            sku: "SEC-VAL-1".into(),
            category: None,
            unit: "pcs".into(),
            minimum_stock_milli: 0,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: None,
            default_gst_bps: Some(0),
            default_sell_price_paise: Some(20_000),
            opening_stock_milli: Some(20_000),
            opening_unit_cost_paise: Some(10_000),
        },
    )
    .unwrap();

    // Two rows referencing the same item_id in one sale
    let sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![
                SaleItemV2Input {
                    item_id: Some(item.id.clone()),
                    name: item.name.clone(),
                    qty_milli: 2_000,
                    price_paise: 20_000,
                    discount_paise: 0,
                    hsn_code: "".into(),
                },
                SaleItemV2Input {
                    item_id: Some(item.id.clone()),
                    name: item.name.clone(),
                    qty_milli: 3_000,
                    price_paise: 20_000,
                    discount_paise: 0,
                    hsn_code: "".into(),
                },
            ],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "sec_multi_sale".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    // Return 2 pcs (hits line 1) then 3 pcs (hits line 2), reverse ret1 then reverse ret2:
    // reversing ret2 MUST decrement line 2 even after line 1 has returned_qty_milli == 0!
    let ret1 = engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: sale.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 2_000,
                price_paise: 20_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }.into()],
            is_damaged: false,
            date: None,
            notes: "Partial return line 1".into(),
            idempotency_key: "sec_multi_ret_1".into(),
        },
    )
    .unwrap();
    let ret2 = engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: sale.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 3_000,
                price_paise: 20_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }.into()],
            is_damaged: false,
            date: None,
            notes: "Partial return line 2".into(),
            idempotency_key: "sec_multi_ret_2".into(),
        },
    )
    .unwrap();

    engine::reverse_transaction(
        &mut conn,
        &ret1.tx_id,
        "Undo return 1",
        None,
        "sec_multi_ret_rev_1",
    )
    .unwrap();
    let remaining_by_line = conn
        .prepare("SELECT returned_qty_milli FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order")
        .unwrap()
        .query_map([&sale.tx_id], |row| row.get::<_, i64>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(remaining_by_line, [0, 3_000]);

    engine::reverse_transaction(
        &mut conn,
        &ret2.tx_id,
        "Undo return 2",
        None,
        "sec_multi_ret_rev_2",
    )
    .unwrap();

    let total_returned: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(returned_qty_milli), 0) FROM transaction_items WHERE transaction_id = ?1",
            params![sale.tx_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total_returned, 0);
    assert_gl_and_stock_balanced(&conn);

    let sold = aquasync_business_desktop_lib::services::ledger::get_transaction_by_id(&conn, &sale.tx_id)
        .unwrap();
    let source_ids = sold.item_links.iter().map(|line| line.line_id).collect::<Vec<_>>();
    let input_line = |source_line_id| SalesReturnItemInput {
        source_line_id: Some(source_line_id),
        item: SaleItemV2Input {
            item_id: Some(item.id.clone()),
            name: item.name.clone(),
            qty_milli: 1_000,
            price_paise: 20_000,
            discount_paise: 0,
            hsn_code: String::new(),
        },
    };
    let returns_by_line = |conn: &Connection| {
        conn.prepare("SELECT returned_qty_milli FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order")
            .unwrap()
            .query_map([&sale.tx_id], |row| row.get::<_, i64>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let posted = engine::post_sales_return(&mut conn, CreateSalesReturnInput {
        original_tx_id: sale.tx_id.clone(),
        return_items: vec![input_line(source_ids[1]), input_line(source_ids[0])],
        is_damaged: false,
        date: None,
        notes: String::new(),
        idempotency_key: "return_selected_same_sku_lines".into(),
    }).unwrap();
    assert_eq!(returns_by_line(&conn), [1_000, 1_000]);
    engine::reverse_transaction(&mut conn, &posted.tx_id, "Undo synthetic return", None, "reverse_selected_return").unwrap();
    assert_eq!(returns_by_line(&conn), [0, 0]);
    let selected = engine::post_sales_return(&mut conn, CreateSalesReturnInput {
        original_tx_id: sale.tx_id.clone(),
        return_items: vec![input_line(source_ids[1])],
        is_damaged: false,
        date: None,
        notes: String::new(),
        idempotency_key: "return_second_selected_same_sku_line".into(),
    }).unwrap();
    assert_eq!(returns_by_line(&conn), [0, 1_000]);
    engine::reverse_transaction(&mut conn, &selected.tx_id, "Undo synthetic return", None, "reverse_second_selected_return").unwrap();
    assert_gl_and_stock_balanced(&conn);

    // Custom invoice number must NOT consume business_profile.invoice_next_seq
    let seq_before = business::get_business_profile(&conn).unwrap().invoice_next_seq;
    exports::generate_linked_invoice_pdf(
        &mut conn,
        GenerateLinkedInvoiceInput {
            invoice_number: Some("CUSTOM-999".into()),
            sale_transaction_id: sale.tx_id.clone(),
            dc_number: "".into(),
            order_number: "".into(),
            vehicle_number: "".into(),
            waybill_number: "".into(),
            cgst_bps: 0,
            sgst_bps: 0,
            igst_bps: 0,
        },
    )
    .unwrap();
    let seq_after_custom = business::get_business_profile(&conn).unwrap().invoice_next_seq;
    assert_eq!(seq_before, seq_after_custom);

    // Total GST > 100% rejected
    let tax_err = exports::generate_invoice_pdf(
        &mut conn,
        GenerateInvoiceInput {
            invoice_number: "CUSTOM-BAD-TAX".into(),
            invoice_date: "2026-11-11".into(),
            dc_number: "".into(),
            order_number: "".into(),
            vehicle_number: "".into(),
            waybill_number: "".into(),
            customer_id: None,
            customer_name: "Walkin".into(),
            customer_business_name: "".into(),
            customer_addr1: "".into(),
            customer_addr2: "".into(),
            customer_gst: "".into(),
            bdesc: "".into(),
            cgst_bps: 6_000,
            sgst_bps: 6_000,
            igst_bps: 0,
            bank_name: "".into(),
            bank_branch: "".into(),
            bank_account: "".into(),
            bank_ifsc: "".into(),
            products: vec![InvoiceProductLine {
                desc: "Test".into(),
                hsn: "".into(),
                qty_milli: 1_000,
                rate_paise: 10_000,
                line_net_paise: None,
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(tax_err, AppError::Validation(_)));
}

#[test]
fn test_sec_proposal_tamper_purchase_attachment_and_stale_preconditions() {
    let (dir, _paths, mut conn, owner, _tok) = setup_sec_env();

    let sup = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "AI Supplier".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Gasket Set".into(),
            sku: "SEC-GSK-1".into(),
            category: None,
            unit: "pcs".into(),
            minimum_stock_milli: 0,
            item_type: Some("RAW_MATERIAL".into()),
            hsn_code: None,
            default_gst_bps: Some(0),
            default_sell_price_paise: Some(0),
            opening_stock_milli: Some(5_000),
            opening_unit_cost_paise: Some(1_000),
        },
    )
    .unwrap();

    // Anti-spoof: external caller cannot claim 'desktop-ui'
    let spoof_err = create_proposal_batch(
        &mut conn,
        CreateProposalBatchInput {
            title: Some("Spoofed".into()),
            agent_source: Some("desktop-ui".into()),
            source_document: None,
            idempotency_key: None,
            expires_in_minutes: Some(60),
            items: vec![ProposalItemInput {
                operation: serde_json::json!({
                    "type": "create_customer",
                    "name": "Spoof Cust"
                }),
                uncertain_fields: vec![],
            }],
        },
        "codex",
    )
    .unwrap_err();
    assert!(matches!(spoof_err, AppError::Validation(_)));

    let receipt_file = dir.path().join("bill.png");
    std::fs::write(&receipt_file, sample_png_bytes()).unwrap();

    // CreatePurchase must capture attachmentInspection.sha256 in preview
    let batch = create_proposal_batch(
        &mut conn,
        CreateProposalBatchInput {
            title: Some("Purchase with bill".into()),
            agent_source: Some("codex".into()),
            source_document: None,
            idempotency_key: Some("sec_prop_pur_1".into()),
            expires_in_minutes: Some(60),
            items: vec![ProposalItemInput {
                operation: serde_json::json!({
                    "type": "create_purchase",
                    "supplierId": sup.id,
                    "items": [{
                        "itemId": item.id,
                        "name": item.name,
                        "qtyMilli": 2000,
                        "unitCostPaise": 1000
                    }],
                    "inwardFreightPaise": 0,
                    "paidAmountPaise": 0,
                    "sourceAttachmentPath": receipt_file.to_string_lossy()
                }),
                uncertain_fields: vec![],
            }],
        },
        "codex",
    )
    .unwrap();
    let att_sha = batch.items[0]
        .preview
        .get("attachmentInspection")
        .and_then(|v| v.get("sha256"))
        .and_then(|v| v.as_str());
    assert!(att_sha.is_some(), "CreatePurchase must inspect attachment SHA");

    // Mutate stock BEFORE approval -> stale preconditions must fail on approve_proposal_batch!
    inventory::stock_in(
        &mut conn,
        StockMovementInput {
            item_id: item.id.clone(),
            quantity_milli: 1_000,
            reason: "ADJUSTMENT".into(),
            notes: Some("Mutated".into()),
            expected_version: None,
        },
    )
    .unwrap();
    let stale_err = approve_proposal_batch(&mut conn, &owner, &batch.id, None).unwrap_err();
    assert!(matches!(stale_err, AppError::PreconditionFailed(_)));

    // Create fresh batch, tamper payload_json directly in SQLite -> approve_proposal_batch rejects
    let batch2 = create_proposal_batch(
        &mut conn,
        CreateProposalBatchInput {
            title: Some("Tamper test".into()),
            agent_source: Some("codex".into()),
            source_document: None,
            idempotency_key: Some("sec_prop_tamper_2".into()),
            expires_in_minutes: Some(60),
            items: vec![ProposalItemInput {
                operation: serde_json::json!({
                    "type": "create_customer",
                    "name": "Original Name"
                }),
                uncertain_fields: vec![],
            }],
        },
        "codex",
    )
    .unwrap();
    conn.execute(
        "UPDATE proposal_items SET payload_json = ?1 WHERE id = ?2",
        params![
            serde_json::json!({ "type": "create_customer", "name": "Hacked Name" }).to_string(),
            batch2.items[0].id
        ],
    )
    .unwrap();
    let tamper_err = approve_proposal_batch(&mut conn, &owner, &batch2.id, None).unwrap_err();
    assert!(matches!(tamper_err, AppError::PreconditionFailed(_)));
}

#[test]
fn test_sec_auth_change_password_lockout_and_storage_backup_boundaries() {
    let (dir, paths, conn, _owner, tok) = setup_sec_env();

    // 5 failed change_password attempts must lock out the account even if 6th try uses the right password
    for _ in 0..4 {
        let e = change_password(&conn, &tok, "wrong1".into(), "newpass99".into()).unwrap_err();
        assert!(matches!(e, AppError::Validation(_)));
    }
    let lock_err = change_password(&conn, &tok, "wrong1".into(), "newpass99".into()).unwrap_err();
    assert!(matches!(lock_err, AppError::AccountLocked { .. }));
    let blocked_valid = change_password(&conn, &tok, "6250".into(), "newpass99".into()).unwrap_err();
    assert!(matches!(blocked_valid, AppError::AccountLocked { .. }));

    // Clear lock so we can verify whitespace-padded token works on valid password change
    conn.execute(
        "UPDATE auth_account SET failed_attempts = 0, locked_until = NULL WHERE username = 'business'",
        [],
    )
    .unwrap();
    change_password(&conn, &format!("  {tok}  "), "6250".into(), "newpass99".into()).unwrap();

    // Oversized base64 rejected pre-decode & traversal rejected cleanly
    let huge_b64 = "A".repeat(16 * 1024 * 1024);
    let b64_err =
        storage::store_attachment_from_base64(&conn, &paths, "big.png", &huge_b64).unwrap_err();
    assert!(matches!(b64_err, AppError::Validation(_)));
    assert!(matches!(
        storage::safe_resolve_within(&paths.attachments_dir, "../../etc/passwd"),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        storage::safe_resolve_within(&paths.attachments_dir, "C:\\Windows\\win.ini"),
        Err(AppError::Validation(_))
    ));

    // Pagination overflow fails cleanly with Validation rather than wrapping/panicking
    let page_err = inventory::get_inventory_page(&conn, None, Some(i64::MAX), Some(50)).unwrap_err();
    assert!(matches!(page_err, AppError::Validation(_)));

    // Oversized manifest.json (> 5 MiB) rejected on backup restore
    let bad_bkp = dir.path().join("bad_bkp");
    std::fs::create_dir_all(&bad_bkp).unwrap();
    std::fs::write(bad_bkp.join("manifest.json"), vec![b' '; 6 * 1024 * 1024]).unwrap();
    std::fs::write(bad_bkp.join("aquasync.db"), b"stub").unwrap();
    let man_err = backup::validate_and_restore_backup(&paths, &bad_bkp).unwrap_err();
    assert!(matches!(man_err, AppError::Validation(_)));

    #[cfg(unix)]
    {
        let real_png = dir.path().join("real.png");
        std::fs::write(&real_png, sample_png_bytes()).unwrap();
        let sym_png = dir.path().join("sym.png");
        std::os::unix::fs::symlink(&real_png, &sym_png).unwrap();
        let sym_att_err = storage::store_attachment_from_path(&conn, &paths, &sym_png).unwrap_err();
        assert!(matches!(sym_att_err, AppError::Validation(_)));

        let sym_bkp = dir.path().join("sym_bkp");
        std::os::unix::fs::symlink(&bad_bkp, &sym_bkp).unwrap();
        let sym_bkp_err = backup::validate_and_restore_backup(&paths, &sym_bkp).unwrap_err();
        assert!(matches!(sym_bkp_err, AppError::Validation(_)));
    }
}

#[test]
fn test_sec_reversed_labour_payments_excluded_from_payroll_summaries() {
    let (_dir, _paths, mut conn, _owner, _tok) = setup_sec_env();

    let staff_id = labour::create_labour_staff(
        &conn,
        CreateLabourInput {
            name: "Suresh".into(),
            phone: None,
            role: "Operator".into(),
            salary_paise: 60_000,
        },
    )
    .unwrap();

    labour::mark_attendance(
        &mut conn,
        MarkAttendanceInput {
            date: "2026-11-10".into(),
            records: vec![AttendanceItemInput {
                labour_id: staff_id.clone(),
                status: "present".into(),
            }],
        },
    )
    .unwrap();

    labour::pay_labour(
        &mut conn,
        PayLabourInput {
            labour_id: staff_id.clone(),
            amount_paise: 50_000,
            notes: Some("Wage".into()),
            paid_at: Some("2026-11-10".into()),
        },
    )
    .unwrap();

    // Mark the wage row reversed (e.g. from AI/manual reversal path)
    conn.execute("UPDATE labour_payments SET is_reversed = 1 WHERE labour_id = ?1", params![staff_id])
        .unwrap();

    let list = labour::get_labour_list(
        &conn,
        None,
        Some("2026-11-10"),
        Some("2026-11"),
        Some(1),
        Some(20),
    )
    .unwrap();
    assert_eq!(list.summary.total_paid_paise, 0);
    assert_eq!(list.summary.total_due_paise, 60_000);
}

#[test]
fn test_bundled_sqlite_includes_wal_reset_fix() {
    assert!(
        rusqlite::version_number() >= 3_051_003,
        "{}",
        rusqlite::version()
    );
}

#[test]
fn test_upgrade_existing_v8_preserves_records_and_creates_backup() {
    let (_dir, paths, mut conn, _owner, _token) = setup_sec_env();
    // Recreate the final v8 schema in this disposable fixture. Existing rows precede any return links.
    conn.execute_batch(
        "ALTER TABLE transaction_items DROP COLUMN return_source_item_id;
         DELETE FROM schema_migrations WHERE version = 9;",
    )
    .unwrap();
    let customer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Pre-upgrade customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let before_id = aquasync_business_desktop_lib::db::get_db_instance_id(&conn).unwrap();
    drop(conn);

    let mut conn = open_connection(&paths.db_path).unwrap();
    assert_eq!(
        run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap(),
        9
    );
    assert_eq!(
        run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap(),
        9
    );
    assert_eq!(
        aquasync_business_desktop_lib::db::get_db_instance_id(&conn).unwrap(),
        before_id
    );
    assert_eq!(
        conn.query_row(
            "SELECT name FROM customers WHERE id = ?1",
            [&customer.id],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        customer.name
    );
    aquasync_business_desktop_lib::db::verify_db_integrity(&conn).unwrap();
    assert!(aquasync_business_desktop_lib::db::verify_foreign_keys(&conn).unwrap());

    let backup_paths = std::fs::read_dir(&paths.backups_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(backup_paths.len(), 1);
    let backup =
        Connection::open_with_flags(&backup_paths[0], rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(
        backup
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| row
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        8
    );
    assert_eq!(
        backup
            .query_row(
                "SELECT name FROM customers WHERE id = ?1",
                [&customer.id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        customer.name
    );
}

#[test]
fn test_seeded_sales_return_and_retry_reconciliation() {
    use rand::{rngs::StdRng, SeedableRng};

    const SEED: u64 = 0xa5_14_0901;
    const CASES_PER_DATABASE: usize = 256;
    let cases = match std::env::var("AQUASYNC_RETURN_CASES") {
        Ok(value) => value
            .parse::<usize>()
            .expect("AQUASYNC_RETURN_CASES must be a positive integer"),
        Err(std::env::VarError::NotPresent) => CASES_PER_DATABASE,
        Err(error) => panic!("Could not read AQUASYNC_RETURN_CASES: {error}"),
    };
    assert!(cases > 0, "AQUASYNC_RETURN_CASES must be positive");
    let mut rng = StdRng::seed_from_u64(SEED);
    for first in (0..cases).step_by(CASES_PER_DATABASE) {
        check_return_sequences(
            &mut rng,
            SEED,
            first..first.saturating_add(CASES_PER_DATABASE).min(cases),
        );
    }
    println!("verified {cases} sales and return sequences with seed {SEED:#x}");
}

fn check_return_sequences(rng: &mut rand::rngs::StdRng, seed: u64, cases: std::ops::Range<usize>) {
    use rand::Rng;

    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    assert_eq!(
        run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap(),
        9
    );
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    let customer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Seeded returns customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let stock_unit_cost = 500;
    let initial_units = 20_000;
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Seeded returns item".into(),
            sku: "SEEDED-RETURNS".into(),
            category: None,
            unit: "pcs".into(),
            minimum_stock_milli: 0,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: None,
            default_gst_bps: Some(0),
            default_sell_price_paise: None,
            opening_stock_milli: Some(initial_units * 1_000),
            opening_unit_cost_paise: Some(stock_unit_cost),
        },
    )
    .unwrap();
    let mut expected_units = initial_units;
    let mut expected_receivable = 0;
    let assert_state = |conn: &Connection, units: i64, receivable: i64, case: usize| {
        let stock = inventory::get_inventory_item(conn, &item.id).unwrap();
        let ledger_ar = conn
            .query_row(
                "SELECT COALESCE(SUM(debit_paise - credit_paise), 0) FROM journal_lines
             WHERE account_id = ?1 AND party_id = ?2",
                params![accounting::ACC_AR, customer.id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap();
        assert_eq!(
            (
                stock.current_stock_milli,
                stock.total_stock_value_paise,
                ledger_ar
            ),
            (units * 1_000, units * stock_unit_cost, receivable),
            "seed={seed} case={case}"
        );
    };

    for case in cases {
        let quantities = [rng.gen_range(1..=16), rng.gen_range(1..=16)];
        let rates = [rng.gen_range(501..=5_000), rng.gen_range(5_001..=10_000)];
        let sale_lines: Vec<_> = (0..2)
            .map(|line| SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: quantities[line] * 1_000,
                price_paise: rates[line],
                discount_paise: 0,
                hsn_code: String::new(),
            })
            .collect();
        let sale = engine::post_sale_v2(
            &mut conn,
            PostSaleV2Input {
                customer_id: customer.id.clone(),
                sale_type: "sent".into(),
                items: sale_lines.clone(),
                outward_freight_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                date: None,
                receipt_attachment_id: None,
                idempotency_key: format!("seeded_sale_{case}"),
                notes: String::new(),
                doc_kind: None,
            },
        )
        .unwrap();
        expected_units -= quantities.iter().sum::<i64>();
        expected_receivable += quantities[0] * rates[0] + quantities[1] * rates[1];
        assert_state(&conn, expected_units, expected_receivable, case);
        let mut remaining = [0, 0];
        let mut returns = Vec::new();
        let damage = [rng.gen_bool(0.2), rng.gen_bool(0.2)];
        for line in 0..2 {
            let value = quantities[line] * rates[line];
            let mut return_line = sale_lines[line].clone();
            if rng.gen_bool(0.5) {
                return_line.item_id = None;
            }
            let input = CreateSalesReturnInput {
                original_tx_id: sale.tx_id.clone(),
                return_items: vec![return_line.into()],
                is_damaged: damage[line],
                date: None,
                notes: String::new(),
                idempotency_key: format!("seeded_return_{case}_{line}"),
            };
            let posted = engine::post_sales_return(&mut conn, input.clone()).unwrap();
            let retry = engine::post_sales_return(&mut conn, input).unwrap();
            assert_eq!(posted.tx_id, retry.tx_id, "seed={seed} case={case}");
            if !damage[line] {
                expected_units += quantities[line];
            }
            expected_receivable -= value;
            assert_state(&conn, expected_units, expected_receivable, case);
            remaining[line] = quantities[line] * 1_000;
            returns.push(posted.tx_id);
        }
        let first = usize::from(rng.gen_bool(0.5));
        for line in [first, 1 - first] {
            engine::reverse_transaction(
                &mut conn,
                &returns[line],
                "Correct synthetic return",
                None,
                &format!("seeded_reversal_{case}_{line}"),
            )
            .unwrap();
            if !damage[line] {
                expected_units -= quantities[line];
            }
            expected_receivable += quantities[line] * rates[line];
            remaining[line] = 0;
            let actual = conn
                .prepare(
                    "SELECT returned_qty_milli FROM transaction_items
                                       WHERE transaction_id = ?1 ORDER BY line_order",
                )
                .unwrap()
                .query_map([&sale.tx_id], |row| row.get::<_, i64>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(actual, remaining, "seed={seed} case={case}");
            assert_state(&conn, expected_units, expected_receivable, case);
        }
        if case % 16 == 15 {
            drop(conn);
            conn = open_connection(&paths.db_path).unwrap();
            assert_state(&conn, expected_units, expected_receivable, case);
        }
    }
    assert_gl_and_stock_balanced(&conn);
    aquasync_business_desktop_lib::db::verify_db_integrity(&conn).unwrap();
    assert!(aquasync_business_desktop_lib::db::verify_foreign_keys(&conn).unwrap());
}

#[test]
fn test_uncommitted_sale_is_rolled_back_after_process_exit() {
    const CHILD_DB: &str = "AQUASYNC_AUDIT_CRASH_CHILD_DB";
    const EXIT_AFTER_UNCOMMITTED_WRITE: i32 = 27;
    let sale_input = |customer_id: String, idempotency_key: &str| PostSaleV2Input {
        customer_id,
        sale_type: "sent".into(),
        items: vec![SaleItemV2Input {
            item_id: None,
            name: "Synthetic service".into(),
            qty_milli: 1_000,
            price_paise: 725,
            discount_paise: 0,
            hsn_code: String::new(),
        }],
        outward_freight_paise: 0,
        paid_amount_paise: 0,
        payment_method: None,
        date: None,
        receipt_attachment_id: None,
        idempotency_key: idempotency_key.into(),
        notes: String::new(),
        doc_kind: None,
    };
    if let Some(child_db) = std::env::var_os(CHILD_DB) {
        let child_path = std::path::PathBuf::from(child_db).canonicalize().unwrap();
        assert!(child_path.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        assert!(child_path
            .parent()
            .unwrap()
            .join(".aquasync-crash-fixture")
            .is_file());
        let mut conn = open_connection(&child_path).unwrap();
        let customer_id = conn
            .query_row(
                "SELECT id FROM customers WHERE name = 'Crash fixture customer'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap();
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        engine::post_sale_in_tx(&tx, sale_input(customer_id, "crash_uncommitted_sale")).unwrap();
        std::process::exit(EXIT_AFTER_UNCOMMITTED_WRITE);
    }

    let (_dir, paths, mut conn, _owner, _token) = setup_sec_env();
    let customer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Crash fixture customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let committed = engine::post_sale_v2(
        &mut conn,
        sale_input(customer.id.clone(), "crash_committed_sale"),
    )
    .unwrap();
    drop(conn);
    std::fs::write(paths.db_dir.join(".aquasync-crash-fixture"), []).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "test_uncommitted_sale_is_rolled_back_after_process_exit",
        ])
        .env(CHILD_DB, &paths.db_path)
        .output()
        .unwrap();
    assert_eq!(
        child.status.code(),
        Some(EXIT_AFTER_UNCOMMITTED_WRITE),
        "child stdout={} stderr={}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );

    let conn = open_connection(&paths.db_path).unwrap();
    let kept: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1)",
            [&committed.tx_id],
            |r| r.get(0),
        )
        .unwrap();
    let abandoned: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM transactions WHERE idempotency_key = 'crash_uncommitted_sale')", [], |r| r.get(0)).unwrap();
    let ar = conn.query_row(
        "SELECT COALESCE(SUM(debit_paise - credit_paise), 0) FROM journal_lines WHERE account_id = ?1 AND party_id = ?2",
        params![accounting::ACC_AR, customer.id], |row| row.get::<_, i64>(0),
    ).unwrap();
    assert!(kept);
    assert!(!abandoned);
    assert_eq!(ar, 725);
    aquasync_business_desktop_lib::db::verify_db_integrity(&conn).unwrap();
    assert!(aquasync_business_desktop_lib::db::verify_foreign_keys(&conn).unwrap());
}

#[test]
fn test_invoice_sequence_advances_and_skips_custom_numbers() {
    let (_dir, _paths, mut conn, _owner, _token) = setup_sec_env();
    let customer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Invoice sequence customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let mut generate = |key: &str, number: Option<&str>| {
        let sale = engine::post_sale_v2(
            &mut conn,
            PostSaleV2Input {
                customer_id: customer.id.clone(),
                sale_type: "sent".into(),
                items: vec![SaleItemV2Input {
                    item_id: None,
                    name: "Synthetic invoice line".into(),
                    qty_milli: 1_000,
                    price_paise: 1_000,
                    discount_paise: 0,
                    hsn_code: String::new(),
                }],
                outward_freight_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                date: None,
                receipt_attachment_id: None,
                idempotency_key: key.into(),
                notes: String::new(),
                doc_kind: None,
            },
        )
        .unwrap();
        let (_, record) = exports::generate_linked_invoice_pdf(
            &mut conn,
            GenerateLinkedInvoiceInput {
                invoice_number: number.map(str::to_owned),
                sale_transaction_id: sale.tx_id,
                dc_number: String::new(),
                order_number: String::new(),
                vehicle_number: String::new(),
                waybill_number: String::new(),
                cgst_bps: 0,
                sgst_bps: 0,
                igst_bps: 0,
            },
        )
        .unwrap();
        let next = exports::get_next_invoice_number(&conn).unwrap();
        let next_seq = business::get_business_profile(&conn).unwrap().invoice_next_seq;
        (record.invoice_number, next, next_seq)
    };
    assert_eq!(
        generate("test_seq_custom", Some("INV-0002")),
        ("INV-0002".into(), "INV-0001".into(), 1)
    );
    assert_eq!(
        generate("test_seq_ui_default", Some("INV-0001")),
        ("INV-0001".into(), "INV-0003".into(), 2)
    );
    assert_eq!(
        generate("test_seq_auto", None),
        ("INV-0003".into(), "INV-0004".into(), 4)
    );
}
