//! V1.1 Proposal, Owner-Approval, Transaction Execution & Audit History Engine.
//!
//! Enforces strict human-in-the-loop authorization:
//! - AI / CLI sessions can inspect records (`read`) and submit structured proposals (`propose`).
//! - Only authenticated desktop owner sessions (`auth_sessions`) may verify uncertain fields,
//!   approve rows/batches, or reject proposals.
//! - Every approval is cryptographically bound to exact proposal rows (`row_sha256`),
//!   target `db_instance_id`, captured entity preconditions, expiration time, and single-use ID.
//! - Execution runs atomically inside SQLite `BEGIN IMMEDIATE` via shared `*_in_tx` services.

use crate::db::{get_db_instance_id, DbPaths};
use crate::error::{AppError, AppResult};
use crate::models::{
    AttachmentInfo, CreateLabourInput, CreatePartyInput, CreatePaymentInput,
    CreatePurchaseInput, CreatePurchaseReturnInput, CreateSalesReturnInput, CreateStockItemInput,
    CreateVehicleInput, MarkAttendanceInput, PaginatedResponse, PayLabourInput, PostSaleV2Input,
    PurchaseItemInputDto, SaleItemV2Input, StockMovementInput,
    UpdateAdvanceInput, UpdateCustomerInput, UpdateLabourInput,
};
use crate::services::{
    calc_line_amount_paise, costing, customers, engine, expenses, inventory, labour, ledger,
    parse_tx_date,
};
use crate::storage;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

const PROHIBITED_OP_PREFIXES: &[&str] = &[
    "delete",
    "wipe",
    "drop",
    "truncate",
    "raw_sql",
    "sql",
    "exec",
    "shell",
    "backup",
    "restore",
    "migrate",
    "change_password",
    "reset_password",
    "update_business_profile",
    "settings",
    "merge_customers",
    "disable_",
];

pub const PERMITTED_OPERATION_TYPES: &[&str] = &[
    "create_customer",
    "update_customer",
    "create_sale",
    "create_purchase",
    "create_sales_return",
    "create_purchase_return",
    "create_expense",
    "create_payment",
    "create_order",
    "create_production_batch",
    "attach_receipt",
    "create_inventory_item",
    "update_inventory_item",
    "stock_in",
    "stock_out",
    "archive_inventory_item",
    "create_labour_staff",
    "update_labour_staff",
    "archive_labour_staff",
    "mark_attendance",
    "pay_labour",
    "update_advance",
    "create_vehicle",
    "compensating_reversal",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalSaleItemDto {
    pub name: String,
    pub qty_milli: i64,
    pub price_paise: i64,
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub hsn_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UncertainFieldInput {
    pub field: String,
    pub extracted_text: String,
    #[serde(default)]
    pub alternatives: Vec<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceDocumentMeta {
    pub source_path: Option<String>,
    pub document_type: Option<String>,
    pub extracted_text: Option<String>,
    pub sha256: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProposalOperation {
    CreateCustomer {
        #[serde(rename = "tempCustomerRef")]
        temp_customer_ref: Option<String>,
        name: String,
        phone: Option<String>,
        #[serde(rename = "businessName")]
        business_name: Option<String>,
        #[serde(rename = "gstNumber")]
        gst_number: Option<String>,
        address: Option<String>,
        #[serde(rename = "partyRole")]
        party_role: Option<String>,
    },
    UpdateCustomer {
        id: String,
        name: String,
        phone: Option<String>,
        #[serde(rename = "businessName")]
        business_name: Option<String>,
        #[serde(rename = "gstNumber")]
        gst_number: Option<String>,
        address: Option<String>,
    },
    CreateSale {
        #[serde(rename = "customerId")]
        customer_id: Option<String>,
        #[serde(rename = "tempCustomerRef")]
        temp_customer_ref: Option<String>,
        #[serde(rename = "saleType")]
        sale_type: String,
        items: Vec<ProposalSaleItemDto>,
        #[serde(rename = "transportationCostPaise", default)]
        transportation_cost_paise: i64,
        #[serde(rename = "paidAmountPaise", default)]
        paid_amount_paise: i64,
        #[serde(rename = "paymentMethod")]
        payment_method: Option<String>,
        date: Option<String>,
        notes: Option<String>,
        #[serde(rename = "sourceAttachmentPath")]
        source_attachment_path: Option<String>,
        #[serde(rename = "aiReportedTotalPaise")]
        ai_reported_total_paise: Option<i64>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreatePurchase {
        #[serde(rename = "supplierId")]
        supplier_id: Option<String>,
        #[serde(rename = "tempCustomerRef")]
        temp_customer_ref: Option<String>,
        items: Vec<PurchaseItemInputDto>,
        #[serde(rename = "inwardFreightPaise", default)]
        inward_freight_paise: i64,
        #[serde(rename = "paidAmountPaise", default)]
        paid_amount_paise: i64,
        #[serde(rename = "paymentMethod")]
        payment_method: Option<String>,
        date: Option<String>,
        notes: Option<String>,
        #[serde(rename = "sourceAttachmentPath")]
        source_attachment_path: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreateSalesReturn {
        #[serde(rename = "originalTransactionId")]
        original_transaction_id: String,
        #[serde(rename = "returnItems")]
        return_items: Vec<ProposalSaleItemDto>,
        #[serde(rename = "isDamaged", default)]
        is_damaged: bool,
        date: Option<String>,
        notes: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreatePurchaseReturn {
        #[serde(rename = "supplierId")]
        supplier_id: String,
        items: Vec<PurchaseItemInputDto>,
        #[serde(rename = "originalPurchaseTxId")]
        original_purchase_tx_id: Option<String>,
        date: Option<String>,
        notes: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreateExpense {
        #[serde(rename = "expenseDate")]
        expense_date: String,
        category: String,
        description: String,
        #[serde(rename = "amountPaise")]
        amount_paise: i64,
        #[serde(rename = "paymentMethod")]
        payment_method: String,
        #[serde(rename = "vendorName")]
        vendor_name: Option<String>,
        notes: Option<String>,
    },
    CreatePayment {
        #[serde(rename = "customerId")]
        customer_id: Option<String>,
        #[serde(rename = "tempCustomerRef")]
        temp_customer_ref: Option<String>,
        #[serde(rename = "paymentType")]
        payment_type: String,
        #[serde(rename = "paymentMethod")]
        payment_method: String,
        #[serde(rename = "amountPaise")]
        amount_paise: i64,
        date: Option<String>,
        notes: Option<String>,
        #[serde(rename = "sourceAttachmentPath")]
        source_attachment_path: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreateOrder {
        #[serde(rename = "customerId")]
        customer_id: Option<String>,
        #[serde(rename = "tempCustomerRef")]
        temp_customer_ref: Option<String>,
        #[serde(rename = "orderDate")]
        order_date: Option<String>,
        #[serde(rename = "expectedDeliveryDate")]
        expected_delivery_date: Option<String>,
        #[serde(rename = "reserveStock")]
        reserve_stock: Option<bool>,
        #[serde(rename = "advancePaidPaise")]
        advance_paid_paise: Option<i64>,
        #[serde(rename = "advancePaymentMethod")]
        advance_payment_method: Option<String>,
        items: Vec<crate::services::orders::OrderItemInput>,
        notes: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    CreateProductionBatch {
        #[serde(rename = "bomId")]
        bom_id: Option<String>,
        #[serde(rename = "finishedItemId")]
        finished_item_id: String,
        #[serde(rename = "batchDate")]
        batch_date: Option<String>,
        mode: Option<String>,
        #[serde(rename = "plannedQtyMilli")]
        planned_qty_milli: i64,
        #[serde(rename = "goodQtyMilli")]
        good_qty_milli: Option<i64>,
        #[serde(rename = "labourCostPaise")]
        labour_cost_paise: Option<i64>,
        #[serde(rename = "overheadCostPaise")]
        overhead_cost_paise: Option<i64>,
        #[serde(rename = "labourSource")]
        labour_source: Option<String>,
        consumptions: Vec<crate::services::manufacturing::ProductionConsumptionInput>,
        notes: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
    AttachReceipt {
        #[serde(rename = "transactionId")]
        transaction_id: String,
        #[serde(rename = "sourceAttachmentPath")]
        source_attachment_path: String,
    },
    CreateInventoryItem {
        name: String,
        sku: String,
        category: Option<String>,
        unit: String,
        #[serde(rename = "minimumStockMilli", default)]
        minimum_stock_milli: i64,
    },
    UpdateInventoryItem {
        id: String,
        name: Option<String>,
        category: Option<String>,
        unit: Option<String>,
        #[serde(rename = "minimumStockMilli")]
        minimum_stock_milli: Option<i64>,
    },
    StockIn {
        #[serde(rename = "itemId")]
        item_id: String,
        reason: String,
        #[serde(rename = "quantityMilli")]
        quantity_milli: i64,
        notes: Option<String>,
        #[serde(rename = "expectedVersion")]
        expected_version: Option<i64>,
    },
    StockOut {
        #[serde(rename = "itemId")]
        item_id: String,
        reason: String,
        #[serde(rename = "quantityMilli")]
        quantity_milli: i64,
        notes: Option<String>,
        #[serde(rename = "expectedVersion")]
        expected_version: Option<i64>,
    },
    ArchiveInventoryItem {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    CreateLabourStaff {
        name: String,
        role: String,
        #[serde(rename = "salaryPaise")]
        salary_paise: i64,
        phone: Option<String>,
    },
    UpdateLabourStaff {
        id: String,
        name: Option<String>,
        role: Option<String>,
        #[serde(rename = "salaryPaise")]
        salary_paise: Option<i64>,
        phone: Option<String>,
    },
    ArchiveLabourStaff {
        #[serde(rename = "labourId")]
        labour_id: String,
    },
    MarkAttendance {
        date: String,
        records: Vec<crate::models::AttendanceItemInput>,
    },
    PayLabour {
        #[serde(rename = "labourId")]
        labour_id: String,
        #[serde(rename = "amountPaise")]
        amount_paise: i64,
        notes: Option<String>,
        #[serde(rename = "paidAt")]
        paid_at: Option<String>,
    },
    UpdateAdvance {
        #[serde(rename = "labourId")]
        labour_id: String,
        month: String,
        #[serde(rename = "amountPaise")]
        amount_paise: i64,
    },
    CreateVehicle {
        #[serde(rename = "ownerName")]
        owner_name: String,
        #[serde(rename = "vehicleNumber")]
        vehicle_number: String,
    },
    CompensatingReversal {
        #[serde(rename = "originalTransactionId")]
        original_transaction_id: String,
        reason: String,
        date: Option<String>,
        #[serde(rename = "idempotencyKey")]
        idempotency_key: Option<String>,
    },
}

impl ProposalOperation {
    pub fn operation_type(&self) -> &'static str {
        match self {
            ProposalOperation::CreateCustomer { .. } => "create_customer",
            ProposalOperation::UpdateCustomer { .. } => "update_customer",
            ProposalOperation::CreateSale { .. } => "create_sale",
            ProposalOperation::CreatePurchase { .. } => "create_purchase",
            ProposalOperation::CreateSalesReturn { .. } => "create_sales_return",
            ProposalOperation::CreatePurchaseReturn { .. } => "create_purchase_return",
            ProposalOperation::CreateExpense { .. } => "create_expense",
            ProposalOperation::CreatePayment { .. } => "create_payment",
            ProposalOperation::CreateOrder { .. } => "create_order",
            ProposalOperation::CreateProductionBatch { .. } => "create_production_batch",
            ProposalOperation::AttachReceipt { .. } => "attach_receipt",
            ProposalOperation::CreateInventoryItem { .. } => "create_inventory_item",
            ProposalOperation::UpdateInventoryItem { .. } => "update_inventory_item",
            ProposalOperation::StockIn { .. } => "stock_in",
            ProposalOperation::StockOut { .. } => "stock_out",
            ProposalOperation::ArchiveInventoryItem { .. } => "archive_inventory_item",
            ProposalOperation::CreateLabourStaff { .. } => "create_labour_staff",
            ProposalOperation::UpdateLabourStaff { .. } => "update_labour_staff",
            ProposalOperation::ArchiveLabourStaff { .. } => "archive_labour_staff",
            ProposalOperation::MarkAttendance { .. } => "mark_attendance",
            ProposalOperation::PayLabour { .. } => "pay_labour",
            ProposalOperation::UpdateAdvance { .. } => "update_advance",
            ProposalOperation::CreateVehicle { .. } => "create_vehicle",
            ProposalOperation::CompensatingReversal { .. } => "compensating_reversal",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProposalItemInput {
    pub operation: serde_json::Value,
    #[serde(default)]
    pub uncertain_fields: Vec<UncertainFieldInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateProposalBatchInput {
    pub title: Option<String>,
    pub agent_source: Option<String>,
    pub idempotency_key: Option<String>,
    pub expires_in_minutes: Option<i64>,
    pub source_document: Option<SourceDocumentMeta>,
    pub items: Vec<ProposalItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedAttachmentInspection {
    pub source_path: String,
    pub original_filename: String,
    pub mime_type: String,
    pub size_bytes: usize,
    pub sha256: String,
    pub duplicate_attachment_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerPrecondition {
    pub customer_id: String,
    pub current_due_paise: i64,
    pub total_purchase_paise: i64,
    pub total_paid_paise: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryPrecondition {
    pub item_id: String,
    pub version: i64,
    pub current_stock_milli: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPreconditions {
    pub customers: BTreeMap<String, CustomerPrecondition>,
    pub inventory: BTreeMap<String, InventoryPrecondition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalItemRecord {
    pub id: String,
    pub batch_id: String,
    pub item_index: i64,
    pub operation_type: String,
    pub target_entity_type: Option<String>,
    pub target_entity_id: Option<String>,
    pub payload_json: serde_json::Value,
    pub uncertain_fields: Vec<UncertainFieldInput>,
    pub verified_by_owner: bool,
    pub row_status: String,
    pub warnings: Vec<String>,
    pub preview: serde_json::Value,
    pub row_sha256: String,
    pub result_entity_id: Option<String>,
    pub result_json: Option<serde_json::Value>,
    pub error_message: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalApprovalRecord {
    pub id: String,
    pub batch_id: String,
    pub approved_item_ids: Vec<String>,
    pub bound_content_sha256: String,
    pub bound_db_instance_id: String,
    pub approved_by_account_id: String,
    pub approved_at: String,
    pub expires_at: String,
    pub consumed_at: Option<String>,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalBatchDetail {
    pub id: String,
    pub db_instance_id: String,
    pub title: String,
    pub agent_source: String,
    pub status: String,
    pub content_sha256: String,
    pub preconditions: BatchPreconditions,
    pub summary: serde_json::Value,
    pub source_document: Option<SourceDocumentMeta>,
    pub idempotency_key: Option<String>,
    pub expires_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub items: Vec<ProposalItemRecord>,
    pub approvals: Vec<ProposalApprovalRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalBatchSummary {
    pub id: String,
    pub db_instance_id: String,
    pub title: String,
    pub agent_source: String,
    pub status: String,
    pub content_sha256: String,
    pub item_count: i64,
    pub pending_verification_count: i64,
    pub approved_count: i64,
    pub applied_count: i64,
    pub summary: serde_json::Value,
    pub expires_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalReceipt {
    pub batch_id: String,
    pub approval_id: String,
    pub db_instance_id: String,
    pub executed_at: String,
    pub applied_item_ids: Vec<String>,
    pub created_entity_ids: Vec<String>,
    pub balance_mismatches: i64,
    pub status: String,
    pub items: Vec<ProposalItemRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAuditEventRecord {
    pub id: i64,
    pub batch_id: Option<String>,
    pub proposal_item_id: Option<String>,
    pub approval_id: Option<String>,
    pub agent_source: String,
    pub event_type: String,
    pub operation_type: Option<String>,
    pub affected_entity_type: Option<String>,
    pub affected_entity_id: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
    pub proposal_snapshot_sha256: Option<String>,
    pub attachment_refs: Vec<serde_json::Value>,
    pub reversal_of_id: Option<String>,
    pub status: String,
    pub reason: String,
    pub approved_at: Option<String>,
    pub executed_at: Option<String>,
    pub created_at: String,
}

fn sha256_str(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex::encode(h.finalize())
}

fn parse_and_guard_operation(val: &serde_json::Value) -> AppResult<ProposalOperation> {
    let raw_type = val
        .get("type")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();

    if raw_type.is_empty() {
        return Err(AppError::Validation(
            "Operation payload must include a valid 'type' field".into(),
        ));
    }
    if PROHIBITED_OP_PREFIXES
        .iter()
        .any(|p| raw_type == *p || raw_type.starts_with(p))
    {
        return Err(AppError::Prohibited(format!(
            "Operation '{}' is prohibited by AquaSync AI safety policy (destructive, raw SQL, backup, settings, and customer-merge operations cannot be proposed or automated).",
            raw_type
        )));
    }
    if !PERMITTED_OPERATION_TYPES.contains(&raw_type.as_str()) {
        return Err(AppError::Validation(format!(
            "Unknown or unsupported operation type '{}'",
            raw_type
        )));
    }
    serde_json::from_value::<ProposalOperation>(val.clone())
        .map_err(|e| AppError::Validation(format!("Invalid payload for '{}': {}", raw_type, e)))
}

/// Safely inspects a user-supplied attachment path without writing or mutating storage.
pub fn inspect_local_attachment(
    conn: &Connection,
    raw_path: &str,
) -> AppResult<StagedAttachmentInspection> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return Err(AppError::Validation("Invalid attachment file path".into()));
    }
    let path = Path::new(trimmed);
    let meta = fs::symlink_metadata(path).map_err(|e| {
        AppError::Validation(format!("Attachment file unreadable '{}': {}", trimmed, e))
    })?;
    if meta.file_type().is_symlink() {
        return Err(AppError::Forbidden(
            "Symbolic links are rejected for attachment inspection and ingestion".into(),
        ));
    }
    if !meta.is_file() {
        return Err(AppError::Validation(
            "Attachment path must refer to a regular file".into(),
        ));
    }
    if meta.len() == 0 {
        return Err(AppError::Validation("Attachment file is empty".into()));
    }
    if meta.len() > storage::MAX_ATTACHMENT_BYTES as u64 {
        return Err(AppError::Validation(
            "Attachment exceeds 10 MB maximum size limit".into(),
        ));
    }

    let bytes = fs::read(path)?;
    let (mime_type, _) = storage::detect_allowed_magic(&bytes)?;
    let sha256 = storage::sha256_bytes(&bytes);
    let orig_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment");
    let safe_name = storage::sanitize_filename(orig_name)?;

    let dup_id: Option<String> = conn
        .query_row(
            "SELECT id FROM attachments WHERE sha256 = ?1 AND status = 'COMMITTED' LIMIT 1",
            [&sha256],
            |r| r.get(0),
        )
        .optional()?;

    Ok(StagedAttachmentInspection {
        source_path: trimmed.to_string(),
        original_filename: safe_name,
        mime_type: mime_type.to_string(),
        size_bytes: bytes.len(),
        sha256,
        duplicate_attachment_id: dup_id,
    })
}

fn record_audit_event(
    conn: &Connection,
    batch_id: Option<&str>,
    proposal_item_id: Option<&str>,
    approval_id: Option<&str>,
    agent_source: &str,
    event_type: &str,
    operation_type: Option<&str>,
    affected_entity_type: Option<&str>,
    affected_entity_id: Option<&str>,
    before_json: Option<&serde_json::Value>,
    after_json: Option<&serde_json::Value>,
    proposal_snapshot_sha256: Option<&str>,
    attachment_refs: &[serde_json::Value],
    reversal_of_id: Option<&str>,
    status: &str,
    reason: &str,
    approved_at: Option<&str>,
    executed_at: Option<&str>,
) -> AppResult<()> {
    let now_str = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO ai_audit_events (
            batch_id, proposal_item_id, approval_id, agent_source, event_type,
            operation_type, affected_entity_type, affected_entity_id,
            before_json, after_json, proposal_snapshot_sha256,
            attachment_refs_json, reversal_of_id, status, reason,
            approved_at, executed_at, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            batch_id,
            proposal_item_id,
            approval_id,
            agent_source,
            event_type,
            operation_type,
            affected_entity_type,
            affected_entity_id,
            before_json.map(|v| v.to_string()),
            after_json.map(|v| v.to_string()),
            proposal_snapshot_sha256,
            serde_json::Value::Array(attachment_refs.to_vec()).to_string(),
            reversal_of_id,
            status,
            reason,
            approved_at,
            executed_at,
            now_str,
        ],
    )?;
    Ok(())
}

struct EvaluatedItem {
    operation_type: String,
    target_entity_type: Option<String>,
    target_entity_id: Option<String>,
    payload_json: serde_json::Value,
    uncertain_fields: Vec<UncertainFieldInput>,
    verified_by_owner: bool,
    warnings: Vec<String>,
    preview: serde_json::Value,
    row_sha256: String,
}

fn evaluate_batch_items(
    conn: &Connection,
    db_instance_id: &str,
    items: &[ProposalItemInput],
    prior_verified: Option<&[bool]>,
) -> AppResult<(Vec<EvaluatedItem>, BatchPreconditions, serde_json::Value)> {
    let mut preconditions = BatchPreconditions::default();
    let mut running_cust_balances: HashMap<String, (String, i64)> = HashMap::new();
    let mut temp_cust_balances: HashMap<String, (String, i64)> = HashMap::new();
    let mut running_stock: HashMap<String, (String, i64, String)> = HashMap::new();
    let mut seen_att_hashes: HashSet<String> = HashSet::new();
    let mut evaluated = Vec::with_capacity(items.len());
    let mut affected_customers_summary: Vec<serde_json::Value> = Vec::new();
    let mut total_warnings = 0usize;
    let mut blocked_count = 0usize;

    for (idx, item) in items.iter().enumerate() {
        let op = parse_and_guard_operation(&item.operation)?;
        let op_type = op.operation_type().to_string();
        let mut uncertain = item.uncertain_fields.clone();
        let mut warnings: Vec<String> = Vec::new();
        let verified_by_owner = prior_verified.and_then(|v| v.get(idx).copied()).unwrap_or(false)
            && uncertain.is_empty();

        let target_type: Option<String>;
        let mut target_id: Option<String> = None;

        let load_cust = |cid: &str,
                         running: &mut HashMap<String, (String, i64)>,
                         pre: &mut BatchPreconditions|
         -> AppResult<(String, i64)> {
            if let Some(cached) = running.get(cid) {
                return Ok(cached.clone());
            }
            let detail = customers::get_customer_detail(conn, cid)?;
            let bal = detail.financials.current_balance_paise;
            pre.customers.entry(cid.to_string()).or_insert_with(|| CustomerPrecondition {
                customer_id: cid.to_string(),
                current_due_paise: detail.customer.current_due_paise,
                total_purchase_paise: detail.customer.total_purchase_paise,
                total_paid_paise: detail.customer.total_paid_paise,
                updated_at: detail.customer.updated_at.clone(),
            });
            let pair = (detail.customer.name.clone(), bal);
            running.insert(cid.to_string(), pair.clone());
            Ok(pair)
        };

        let preview = match &op {
            ProposalOperation::CreateCustomer {
                temp_customer_ref,
                name,
                phone,
                gst_number,
                party_role,
                ..
            } => {
                let clean_name = name.trim();
                if clean_name.is_empty() || clean_name.len() > 100 {
                    return Err(AppError::Validation("Customer name must be 1-100 chars".into()));
                }
                if let Some(ref gst) = gst_number {
                    if !gst.trim().is_empty() {
                        crate::services::validate_gst_number(gst)?;
                    }
                }
                // Duplicate customer candidate check
                let dup_count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM customers WHERE name_lower LIKE ?1 OR (?2 != '' AND phone = ?2)",
                    params![format!("{}%", clean_name.to_lowercase()), phone.as_deref().unwrap_or("").trim()],
                    |r| r.get(0),
                )?;
                if dup_count > 0 {
                    warnings.push(format!(
                        "POSSIBLE_DUPLICATE_CUSTOMER: {} existing customer(s) match name/phone prefix; confirm before creating duplicate",
                        dup_count
                    ));
                }
                if let Some(ref tref) = temp_customer_ref {
                    temp_cust_balances.insert(tref.clone(), (clean_name.to_string(), 0));
                }
                let role_label = party_role.as_deref().unwrap_or("CUSTOMER");
                target_type = Some("customers".into());
                serde_json::json!({
                    "summary": format!("Create new {} '{}'", role_label.to_lowercase(), clean_name),
                    "customerName": clean_name,
                    "partyRole": role_label,
                    "tempCustomerRef": temp_customer_ref,
                    "beforeBalancePaise": 0,
                    "afterBalancePaise": 0,
                })
            }
            ProposalOperation::UpdateCustomer { id, name, gst_number, .. } => {
                let (cur_name, cur_bal) = load_cust(id, &mut running_cust_balances, &mut preconditions)?;
                if let Some(ref gst) = gst_number {
                    if !gst.trim().is_empty() {
                        crate::services::validate_gst_number(gst)?;
                    }
                }
                target_type = Some("customers".into());
                target_id = Some(id.clone());
                serde_json::json!({
                    "summary": format!("Update customer '{}' ({}) -> '{}'", cur_name, id, name.trim()),
                    "customerId": id,
                    "customerName": cur_name,
                    "beforeBalancePaise": cur_bal,
                    "afterBalancePaise": cur_bal,
                })
            }
            ProposalOperation::CreateSale {
                customer_id,
                temp_customer_ref,
                sale_type,
                items: line_items,
                transportation_cost_paise,
                paid_amount_paise,
                date,
                source_attachment_path,
                ai_reported_total_paise,
                ..
            } => {
                if !matches!(sale_type.as_str(), "sent" | "received") {
                    return Err(AppError::Validation("saleType must be 'sent' or 'received'".into()));
                }
                if line_items.is_empty() || line_items.len() > 100 {
                    return Err(AppError::Validation("1-100 line items required".into()));
                }
                if *transportation_cost_paise < 0 || *paid_amount_paise < 0 {
                    return Err(AppError::Validation("Transport/paid amount cannot be negative".into()));
                }
                let mut subtotal = 0i64;
                let mut total_discount = 0i64;
                let mut stock_impacts: Vec<serde_json::Value> = Vec::new();
                let mut est_cogs = 0i64;
                let mut linked_items = 0usize;
                for li in line_items {
                    if li.name.trim().is_empty() || li.qty_milli <= 0 || li.price_paise <= 0 || li.discount_paise < 0 {
                        return Err(AppError::Validation("Each item needs non-empty name and positive qty/price".into()));
                    }
                    let line_val = calc_line_amount_paise(li.qty_milli, li.price_paise)?;
                    subtotal = subtotal
                        .checked_add(line_val - li.discount_paise)
                        .ok_or_else(|| AppError::Validation("Sale total overflow".into()))?;
                    total_discount += li.discount_paise;
                    if let Some(ref iid) = li.item_id {
                        linked_items += 1;
                        let item_rec = inventory::get_inventory_item(conn, iid)?;
                        let cur_stock = running_stock
                            .get(iid)
                            .map(|(_, s, _)| *s)
                            .unwrap_or(item_rec.available_stock_milli);
                        preconditions.inventory.entry(iid.clone()).or_insert_with(|| InventoryPrecondition {
                            item_id: iid.clone(),
                            current_stock_milli: item_rec.current_stock_milli,
                            version: item_rec.version,
                        });
                        if sale_type == "sent" {
                            if cur_stock < li.qty_milli {
                                return Err(AppError::InsufficientStock(format!(
                                    "Insufficient available stock for '{}': available {:.3}, requested {:.3}",
                                    item_rec.name,
                                    cur_stock as f64 / 1000.0,
                                    li.qty_milli as f64 / 1000.0
                                )));
                            }
                            let net_unit_sell = ((line_val - li.discount_paise) as i128 * 1000 / li.qty_milli.max(1) as i128) as i64;
                            if item_rec.avg_cost_paise > 0 && net_unit_sell < item_rec.avg_cost_paise {
                                warnings.push(format!(
                                    "BELOW_COST_WARNING: '{}' net selling price ({} paise) is below average cost ({} paise)",
                                    item_rec.name, net_unit_sell, item_rec.avg_cost_paise
                                ));
                            }
                            let after_stock = cur_stock - li.qty_milli;
                            running_stock.insert(iid.clone(), (item_rec.name.clone(), after_stock, item_rec.unit.clone()));
                            let line_cogs = costing::compute_cogs_mwa(
                                item_rec.total_stock_value_paise,
                                item_rec.current_stock_milli,
                                li.qty_milli,
                            );
                            est_cogs += line_cogs;
                            stock_impacts.push(serde_json::json!({
                                "itemId": iid,
                                "itemName": item_rec.name,
                                "unit": item_rec.unit,
                                "beforeMilli": cur_stock,
                                "deltaMilli": -li.qty_milli,
                                "afterMilli": after_stock,
                                "estimatedCogsPaise": line_cogs,
                            }));
                        }
                    }
                }
                let total_paise = subtotal
                    .checked_add(*transportation_cost_paise)
                    .ok_or_else(|| AppError::Validation("Sale total overflow".into()))?;
                if *paid_amount_paise > total_paise {
                    return Err(AppError::Validation("Paid amount cannot exceed computed sale total".into()));
                }
                if let Some(ai_tot) = ai_reported_total_paise {
                    if *ai_tot != total_paise {
                        warnings.push(format!(
                            "AI_TOTAL_MISMATCH: AI reported total {} paise, deterministic calculation is {} paise",
                            ai_tot, total_paise
                        ));
                        uncertain.push(UncertainFieldInput {
                            field: "aiReportedTotalPaise".into(),
                            extracted_text: format!("{}", ai_tot),
                            alternatives: vec![format!("{}", total_paise)],
                            reason: "AI arithmetic total did not match sum of line items + transport; backend uses deterministic total.".into(),
                        });
                    }
                }
                let (tx_date, _) = parse_tx_date(date.as_deref())?;
                let (cust_name, before_bal, resolved_cid) = if let Some(cid) = customer_id {
                    let (n, b) = load_cust(cid, &mut running_cust_balances, &mut preconditions)?;
                    target_id = Some(cid.clone());
                    (n, b, Some(cid.clone()))
                } else if let Some(tref) = temp_customer_ref {
                    let (n, b) = temp_cust_balances.get(tref).cloned().ok_or_else(|| {
                        AppError::Validation(format!(
                            "tempCustomerRef '{}' must reference a prior create_customer item in the same batch",
                            tref
                        ))
                    })?;
                    (n, b, None)
                } else {
                    return Err(AppError::Validation("Either customerId or tempCustomerRef is required".into()));
                };

                let delta = total_paise - *paid_amount_paise;
                let signed_delta = if sale_type == "received" { -delta } else { delta };
                let after_bal = before_bal + signed_delta;

                if let Some(ref cid) = resolved_cid {
                    running_cust_balances.insert(cid.clone(), (cust_name.clone(), after_bal));
                    let dup_tx: i64 = conn.query_row(
                        "SELECT COUNT(*) FROM transactions WHERE customer_id = ?1 AND tx_date = ?2 AND category = 'SALE' AND amount_paise = ?3 AND is_reversed = 0",
                        params![cid, tx_date, total_paise],
                        |r| r.get(0),
                    )?;
                    if dup_tx > 0 {
                        warnings.push("POSSIBLE_DUPLICATE_TRANSACTION: Existing sale with identical customer, date, and amount".into());
                    }
                } else if let Some(tref) = temp_customer_ref {
                    temp_cust_balances.insert(tref.clone(), (cust_name.clone(), after_bal));
                }

                let mut att_preview = serde_json::Value::Null;
                if let Some(ref path) = source_attachment_path {
                    let insp = inspect_local_attachment(conn, path)?;
                    if insp.duplicate_attachment_id.is_some() || !seen_att_hashes.insert(insp.sha256.clone()) {
                        warnings.push(format!(
                            "DUPLICATE_ATTACHMENT_DETECTED: Receipt file '{}' matches existing attachment SHA-256 {}",
                            insp.original_filename,
                            &insp.sha256[..12]
                        ));
                    }
                    att_preview = serde_json::to_value(&insp).unwrap_or(serde_json::Value::Null);
                }

                let est_gp = if linked_items > 0 { subtotal - est_cogs } else { 0 };
                let cost_status_preview = if linked_items == line_items.len() && linked_items > 0 {
                    "COSTED"
                } else if linked_items > 0 {
                    "PARTIAL_COST"
                } else {
                    "MISSING_COST"
                };

                target_type = Some("transactions".into());
                serde_json::json!({
                    "summary": format!("{} ({}) for '{}' on {}: {} items, total {} paise, inline paid {} paise", if sale_type == "sent" { "Sale" } else { "Return/Received" }, sale_type, cust_name, tx_date, line_items.len(), total_paise, paid_amount_paise),
                    "customerId": resolved_cid,
                    "tempCustomerRef": temp_customer_ref,
                    "customerName": cust_name,
                    "txDate": tx_date,
                    "saleType": sale_type,
                    "computedTotalPaise": total_paise,
                    "subtotalPaise": subtotal,
                    "discountPaise": total_discount,
                    "paidAmountPaise": paid_amount_paise,
                    "transportationCostPaise": transportation_cost_paise,
                    "beforeBalancePaise": before_bal,
                    "balanceDeltaPaise": signed_delta,
                    "afterBalancePaise": after_bal,
                    "stockImpacts": stock_impacts,
                    "estimatedCogsPaise": est_cogs,
                    "estimatedGrossProfitPaise": est_gp,
                    "costStatus": cost_status_preview,
                    "attachmentInspection": att_preview,
                })
            }
            ProposalOperation::CreatePurchase {
                supplier_id,
                temp_customer_ref,
                items: p_items,
                inward_freight_paise,
                paid_amount_paise,
                date,
                source_attachment_path,
                ..
            } => {
                if p_items.is_empty() || p_items.len() > 100 {
                    return Err(AppError::Validation("1-100 purchase items required".into()));
                }
                if *inward_freight_paise < 0 || *paid_amount_paise < 0 {
                    return Err(AppError::Validation("Freight/paid amount cannot be negative".into()));
                }
                let mut subtotal = 0i64;
                let mut stock_impacts = Vec::new();
                for pi in p_items {
                    if pi.qty_milli <= 0 || pi.unit_cost_paise < 0 {
                        return Err(AppError::Validation("Positive qty and non-negative unit cost required".into()));
                    }
                    let line_net = calc_line_amount_paise(pi.qty_milli, pi.unit_cost_paise)? - pi.discount_paise;
                    subtotal += line_net;
                    let item_rec = inventory::get_inventory_item(conn, &pi.item_id)?;
                    let cur_stock = running_stock.get(&pi.item_id).map(|(_, s, _)| *s).unwrap_or(item_rec.current_stock_milli);
                    preconditions.inventory.entry(pi.item_id.clone()).or_insert_with(|| InventoryPrecondition {
                        item_id: pi.item_id.clone(),
                        current_stock_milli: item_rec.current_stock_milli,
                        version: item_rec.version,
                    });
                    let after_stock = cur_stock + pi.qty_milli;
                    running_stock.insert(pi.item_id.clone(), (item_rec.name.clone(), after_stock, item_rec.unit.clone()));
                    stock_impacts.push(serde_json::json!({
                        "itemId": pi.item_id,
                        "itemName": item_rec.name,
                        "beforeMilli": cur_stock,
                        "deltaMilli": pi.qty_milli,
                        "afterMilli": after_stock,
                    }));
                }
                let grand_total = subtotal + *inward_freight_paise;
                if *paid_amount_paise > grand_total {
                    return Err(AppError::Validation("Paid amount cannot exceed purchase total".into()));
                }
                let (tx_date, _) = parse_tx_date(date.as_deref())?;
                let sup_name = if let Some(sid) = supplier_id {
                    let (n, _) = load_cust(sid, &mut running_cust_balances, &mut preconditions)?;
                    target_id = Some(sid.clone());
                    n
                } else if let Some(tref) = temp_customer_ref {
                    temp_cust_balances.get(tref).map(|(n, _)| n.clone()).unwrap_or_else(|| tref.clone())
                } else {
                    return Err(AppError::Validation("supplierId or tempCustomerRef is required".into()));
                };
                let mut att_preview = serde_json::Value::Null;
                if let Some(ref path) = source_attachment_path {
                    let insp = inspect_local_attachment(conn, path)?;
                    if insp.duplicate_attachment_id.is_some() || !seen_att_hashes.insert(insp.sha256.clone()) {
                        warnings.push(format!(
                            "DUPLICATE_ATTACHMENT_DETECTED: Receipt file '{}' matches existing attachment SHA-256 {}",
                            insp.original_filename,
                            &insp.sha256[..12]
                        ));
                    }
                    att_preview = serde_json::to_value(&insp).unwrap_or(serde_json::Value::Null);
                }
                target_type = Some("transactions".into());
                serde_json::json!({
                    "summary": format!("Purchase from '{}' on {}: {} items, total {} paise (freight {} paise)", sup_name, tx_date, p_items.len(), grand_total, inward_freight_paise),
                    "supplierId": supplier_id,
                    "supplierName": sup_name,
                    "txDate": tx_date,
                    "computedTotalPaise": grand_total,
                    "inwardFreightPaise": inward_freight_paise,
                    "paidAmountPaise": paid_amount_paise,
                    "supplierPayableDeltaPaise": grand_total - *paid_amount_paise,
                    "stockImpacts": stock_impacts,
                    "attachmentInspection": att_preview,
                })
            }
            ProposalOperation::CreateSalesReturn {
                original_transaction_id,
                return_items,
                is_damaged,
                date,
                ..
            } => {
                if return_items.is_empty() {
                    return Err(AppError::Validation("At least one return item required".into()));
                }
                let orig = ledger::get_transaction_by_id(conn, original_transaction_id)?;
                if orig.is_reversed {
                    return Err(AppError::Conflict("Original sale is already reversed".into()));
                }
                let (tx_date, _) = parse_tx_date(date.as_deref())?;
                let mut ret_total = 0i64;
                for ri in return_items {
                    ret_total += calc_line_amount_paise(ri.qty_milli, ri.price_paise)? - ri.discount_paise;
                }
                let (cust_name, before_bal) = load_cust(&orig.customer_id, &mut running_cust_balances, &mut preconditions)?;
                let after_bal = before_bal - ret_total;
                running_cust_balances.insert(orig.customer_id.clone(), (cust_name.clone(), after_bal));
                target_type = Some("transactions".into());
                target_id = Some(original_transaction_id.clone());
                serde_json::json!({
                    "summary": format!("Sales Return ({}) for '{}' on {}: {} paise", if *is_damaged { "Damaged Write-off" } else { "Usable Restock" }, cust_name, tx_date, ret_total),
                    "customerId": orig.customer_id,
                    "customerName": cust_name,
                    "originalTransactionId": original_transaction_id,
                    "isDamaged": is_damaged,
                    "returnTotalPaise": ret_total,
                    "beforeBalancePaise": before_bal,
                    "balanceDeltaPaise": -ret_total,
                    "afterBalancePaise": after_bal,
                })
            }
            ProposalOperation::CreatePurchaseReturn {
                supplier_id,
                items: pr_items,
                date,
                ..
            } => {
                if pr_items.is_empty() {
                    return Err(AppError::Validation("At least one return item required".into()));
                }
                let (sup_name, _) = load_cust(supplier_id, &mut running_cust_balances, &mut preconditions)?;
                let (tx_date, _) = parse_tx_date(date.as_deref())?;
                let mut total = 0i64;
                for it in pr_items {
                    total += calc_line_amount_paise(it.qty_milli, it.unit_cost_paise)? - it.discount_paise;
                    let item_rec = inventory::get_inventory_item(conn, &it.item_id)?;
                    preconditions.inventory.entry(it.item_id.clone()).or_insert_with(|| InventoryPrecondition {
                        item_id: it.item_id.clone(),
                        current_stock_milli: item_rec.current_stock_milli,
                        version: item_rec.version,
                    });
                }
                target_type = Some("transactions".into());
                target_id = Some(supplier_id.clone());
                serde_json::json!({
                    "summary": format!("Purchase Return to '{}' on {}: {} paise", sup_name, tx_date, total),
                    "supplierId": supplier_id,
                    "supplierName": sup_name,
                    "returnTotalPaise": total,
                })
            }
            ProposalOperation::CreateExpense {
                expense_date,
                category,
                description,
                amount_paise,
                payment_method,
                ..
            } => {
                if *amount_paise <= 0 {
                    return Err(AppError::Validation("Expense amount must be positive".into()));
                }
                target_type = Some("expenses".into());
                serde_json::json!({
                    "summary": format!("Expense ({}) on {} [{}]: {} paise via {}", category, expense_date, description, amount_paise, payment_method),
                    "amountPaise": amount_paise,
                    "category": category,
                })
            }
            ProposalOperation::CreateOrder {
                customer_id,
                temp_customer_ref,
                reserve_stock,
                advance_paid_paise,
                items: o_items,
                ..
            } => {
                if o_items.is_empty() || o_items.len() > 100 {
                    return Err(AppError::Validation("1-100 order items required".into()));
                }
                let mut total_paise = 0i64;
                for it in o_items {
                    if it.name.trim().is_empty() || it.ordered_qty_milli <= 0 || it.agreed_price_paise < 0 {
                        return Err(AppError::Validation("Order items need positive qty and non-negative price".into()));
                    }
                    total_paise += calc_line_amount_paise(it.ordered_qty_milli, it.agreed_price_paise)?;
                    if reserve_stock.unwrap_or(true) {
                        if let Some(ref iid) = it.item_id {
                            let irec = inventory::get_inventory_item(conn, iid)?;
                            if irec.available_stock_milli < it.ordered_qty_milli {
                                return Err(AppError::InsufficientStock(format!(
                                    "Insufficient available stock to reserve '{}' (available {:.3}, ordered {:.3})",
                                    irec.name, irec.available_stock_milli as f64 / 1000.0, it.ordered_qty_milli as f64 / 1000.0
                                )));
                            }
                        }
                    }
                }
                let cname = if let Some(cid) = customer_id {
                    let (n, _) = load_cust(cid, &mut running_cust_balances, &mut preconditions)?;
                    target_id = Some(cid.clone());
                    n
                } else if let Some(tref) = temp_customer_ref {
                    temp_cust_balances.get(tref).map(|(n, _)| n.clone()).unwrap_or_else(|| tref.clone())
                } else {
                    return Err(AppError::Validation("customerId or tempCustomerRef is required".into()));
                };
                target_type = Some("orders".into());
                serde_json::json!({
                    "summary": format!("Order for '{}': {} items, total {} paise, advance {} paise, reserve={}", cname, o_items.len(), total_paise, advance_paid_paise.unwrap_or(0), reserve_stock.unwrap_or(true)),
                    "totalAmountPaise": total_paise,
                    "advancePaidPaise": advance_paid_paise.unwrap_or(0),
                    "reserveStock": reserve_stock.unwrap_or(true),
                })
            }
            ProposalOperation::CreateProductionBatch {
                finished_item_id,
                planned_qty_milli,
                consumptions,
                labour_cost_paise,
                overhead_cost_paise,
                ..
            } => {
                if *planned_qty_milli <= 0 || consumptions.is_empty() {
                    return Err(AppError::Validation("Positive planned qty and >= 1 consumed material required".into()));
                }
                let fin = inventory::get_inventory_item(conn, finished_item_id)?;
                for c in consumptions {
                    let mat = inventory::get_inventory_item(conn, &c.material_item_id)?;
                    let req = c.actual_qty_milli + c.wastage_qty_milli.unwrap_or(0);
                    if mat.available_stock_milli < req {
                        return Err(AppError::InsufficientStock(format!(
                            "Insufficient material '{}' for production (available {:.3}, needed {:.3})",
                            mat.name, mat.available_stock_milli as f64 / 1000.0, req as f64 / 1000.0
                        )));
                    }
                }
                target_type = Some("production_batches".into());
                target_id = Some(finished_item_id.clone());
                serde_json::json!({
                    "summary": format!("Manufacture {:.3} {} of '{}' ({} raw materials)", *planned_qty_milli as f64 / 1000.0, fin.unit, fin.name, consumptions.len()),
                    "finishedItemName": fin.name,
                    "plannedQtyMilli": planned_qty_milli,
                    "labourCostPaise": labour_cost_paise.unwrap_or(0),
                    "overheadCostPaise": overhead_cost_paise.unwrap_or(0),
                })
            }
            ProposalOperation::CreatePayment {
                customer_id,
                temp_customer_ref,
                payment_type,
                payment_method,
                amount_paise,
                date,
                source_attachment_path,
                ..
            } => {
                if *amount_paise <= 0 {
                    return Err(AppError::Validation("Payment amount must be positive".into()));
                }
                if !matches!(payment_method.as_str(), "cash" | "upi" | "bank") {
                    return Err(AppError::Validation("paymentMethod must be 'cash', 'upi', or 'bank'".into()));
                }
                if !matches!(payment_type.as_str(), "received" | "paid" | "sent") {
                    return Err(AppError::Validation("paymentType must be 'received', 'paid', or 'sent'".into()));
                }
                let (tx_date, _) = parse_tx_date(date.as_deref())?;
                let (cust_name, before_bal, resolved_cid) = if let Some(cid) = customer_id {
                    let (n, b) = load_cust(cid, &mut running_cust_balances, &mut preconditions)?;
                    target_id = Some(cid.clone());
                    (n, b, Some(cid.clone()))
                } else if let Some(tref) = temp_customer_ref {
                    let (n, b) = temp_cust_balances.get(tref).cloned().ok_or_else(|| {
                        AppError::Validation(format!("tempCustomerRef '{}' not found earlier in batch", tref))
                    })?;
                    (n, b, None)
                } else {
                    return Err(AppError::Validation("Either customerId or tempCustomerRef is required".into()));
                };

                let signed_delta = if payment_type == "received" {
                    -*amount_paise
                } else {
                    *amount_paise
                };
                let after_bal = before_bal + signed_delta;
                if let Some(ref cid) = resolved_cid {
                    running_cust_balances.insert(cid.clone(), (cust_name.clone(), after_bal));
                    let dup_tx: i64 = conn.query_row(
                        "SELECT COUNT(*) FROM transactions WHERE customer_id = ?1 AND tx_date = ?2 AND category = 'PAYMENT' AND amount_paise = ?3",
                        params![cid, tx_date, *amount_paise],
                        |r| r.get(0),
                    )?;
                    if dup_tx > 0 {
                        warnings.push("POSSIBLE_DUPLICATE_TRANSACTION: Existing payment with identical customer, date, and amount".into());
                    }
                } else if let Some(tref) = temp_customer_ref {
                    temp_cust_balances.insert(tref.clone(), (cust_name.clone(), after_bal));
                }

                let mut att_preview = serde_json::Value::Null;
                if let Some(ref path) = source_attachment_path {
                    let insp = inspect_local_attachment(conn, path)?;
                    if insp.duplicate_attachment_id.is_some() || !seen_att_hashes.insert(insp.sha256.clone()) {
                        warnings.push("DUPLICATE_ATTACHMENT_DETECTED: Receipt file matches an existing attachment SHA-256".into());
                    }
                    att_preview = serde_json::to_value(&insp).unwrap_or(serde_json::Value::Null);
                }

                target_type = Some("transactions".into());
                serde_json::json!({
                    "summary": format!("Payment {} ({}) for '{}' on {}: {} paise", payment_type, payment_method, cust_name, tx_date, amount_paise),
                    "customerId": resolved_cid,
                    "tempCustomerRef": temp_customer_ref,
                    "customerName": cust_name,
                    "txDate": tx_date,
                    "paymentType": payment_type,
                    "paymentMethod": payment_method,
                    "amountPaise": amount_paise,
                    "beforeBalancePaise": before_bal,
                    "balanceDeltaPaise": signed_delta,
                    "afterBalancePaise": after_bal,
                    "attachmentInspection": att_preview,
                })
            }
            ProposalOperation::AttachReceipt { transaction_id, source_attachment_path } => {
                let tx_rec = ledger::get_transaction_by_id(conn, transaction_id)?;
                let insp = inspect_local_attachment(conn, source_attachment_path)?;
                if insp.duplicate_attachment_id.is_some() || !seen_att_hashes.insert(insp.sha256.clone()) {
                    warnings.push("DUPLICATE_ATTACHMENT_DETECTED: Receipt file matches an existing attachment SHA-256".into());
                }
                target_type = Some("transactions".into());
                target_id = Some(transaction_id.clone());
                serde_json::json!({
                    "summary": format!("Attach '{}' to {} '{}' ({})", insp.original_filename, tx_rec.category, tx_rec.customer_name, tx_rec.tx_date),
                    "transactionId": transaction_id,
                    "customerName": tx_rec.customer_name,
                    "attachmentInspection": insp,
                })
            }
            ProposalOperation::CreateInventoryItem { name, sku, unit, minimum_stock_milli, .. } => {
                if name.trim().is_empty() || sku.trim().is_empty() || unit.trim().is_empty() || *minimum_stock_milli < 0 {
                    return Err(AppError::Validation("Invalid inventory item parameters".into()));
                }
                target_type = Some("inventory_items".into());
                serde_json::json!({
                    "summary": format!("Create inventory item '{}' (SKU {})", name.trim(), sku.trim()),
                })
            }
            ProposalOperation::UpdateInventoryItem { id, .. } => {
                let it = inventory::get_inventory_item(conn, id)?;
                target_type = Some("inventory_items".into());
                target_id = Some(id.clone());
                serde_json::json!({
                    "summary": format!("Update inventory item '{}' ({})", it.name, it.sku),
                })
            }
            ProposalOperation::StockIn { item_id, reason, quantity_milli, expected_version, .. }
            | ProposalOperation::StockOut { item_id, reason, quantity_milli, expected_version, .. } => {
                let is_in = matches!(op, ProposalOperation::StockIn { .. });
                if *quantity_milli <= 0 {
                    return Err(AppError::Validation("Quantity must be positive".into()));
                }
                let (item_name, cur_stock, item_unit) = if let Some(cached) = running_stock.get(item_id) {
                    cached.clone()
                } else {
                    let it = inventory::get_inventory_item(conn, item_id)?;
                    if let Some(exp) = expected_version {
                        if *exp != it.version {
                            return Err(AppError::PreconditionFailed(format!(
                                "Stock version mismatch for '{}': expected {}, current {}",
                                it.name, exp, it.version
                            )));
                        }
                    }
                    preconditions.inventory.entry(item_id.clone()).or_insert_with(|| InventoryPrecondition {
                        item_id: item_id.clone(),
                        version: it.version,
                        current_stock_milli: it.current_stock_milli,
                    });
                    (it.name, it.current_stock_milli, it.unit)
                };
                let new_stock = if is_in {
                    cur_stock + *quantity_milli
                } else {
                    if cur_stock < *quantity_milli {
                        return Err(AppError::InsufficientStock(format!(
                            "Stock out for '{}' exceeds current stock ({:.3} < {:.3})",
                            item_name,
                            cur_stock as f64 / 1000.0,
                            *quantity_milli as f64 / 1000.0
                        )));
                    }
                    cur_stock - *quantity_milli
                };
                running_stock.insert(item_id.clone(), (item_name.clone(), new_stock, item_unit.clone()));
                target_type = Some("inventory_items".into());
                target_id = Some(item_id.clone());
                serde_json::json!({
                    "summary": format!("{} {} ({}) on '{}': {:.3} -> {:.3} {}", if is_in { "STOCK_IN" } else { "STOCK_OUT" }, reason, *quantity_milli as f64 / 1000.0, item_name, cur_stock as f64 / 1000.0, new_stock as f64 / 1000.0, item_unit),
                    "beforeStockMilli": cur_stock,
                    "afterStockMilli": new_stock,
                })
            }
            ProposalOperation::ArchiveInventoryItem { item_id } => {
                let it = inventory::get_inventory_item(conn, item_id)?;
                target_type = Some("inventory_items".into());
                target_id = Some(item_id.clone());
                serde_json::json!({ "summary": format!("Archive stock item '{}'", it.name) })
            }
            ProposalOperation::CreateLabourStaff { name, role, salary_paise, .. } => {
                if name.trim().is_empty() || role.trim().is_empty() || *salary_paise <= 0 {
                    return Err(AppError::Validation("Valid name, role, and positive daily salary required".into()));
                }
                target_type = Some("labour_staff".into());
                serde_json::json!({ "summary": format!("Add labour staff '{}' ({})", name.trim(), role.trim()) })
            }
            ProposalOperation::UpdateLabourStaff { id, .. } => {
                target_type = Some("labour_staff".into());
                target_id = Some(id.clone());
                serde_json::json!({ "summary": format!("Update labour staff {}", id) })
            }
            ProposalOperation::ArchiveLabourStaff { labour_id } => {
                target_type = Some("labour_staff".into());
                target_id = Some(labour_id.clone());
                serde_json::json!({ "summary": format!("Archive labour staff {}", labour_id) })
            }
            ProposalOperation::MarkAttendance { date, records } => {
                crate::services::parse_date_key(date)?;
                if records.is_empty() {
                    return Err(AppError::Validation("At least 1 attendance record required".into()));
                }
                target_type = Some("labour_attendance".into());
                serde_json::json!({ "summary": format!("Mark attendance on {} for {} staff", date, records.len()) })
            }
            ProposalOperation::PayLabour { labour_id, amount_paise, .. } => {
                if *amount_paise <= 0 {
                    return Err(AppError::Validation("Wage payment must be positive".into()));
                }
                target_type = Some("labour_payments".into());
                target_id = Some(labour_id.clone());
                serde_json::json!({ "summary": format!("Pay labour {} wage {} paise", labour_id, amount_paise) })
            }
            ProposalOperation::UpdateAdvance { labour_id, month, amount_paise } => {
                if *amount_paise < 0 {
                    return Err(AppError::Validation("Advance cannot be negative".into()));
                }
                target_type = Some("labour_advances".into());
                target_id = Some(labour_id.clone());
                serde_json::json!({ "summary": format!("Set advance for {} ({}) = {} paise", labour_id, month, amount_paise) })
            }
            ProposalOperation::CreateVehicle { owner_name, vehicle_number } => {
                if owner_name.trim().is_empty() || vehicle_number.trim().is_empty() {
                    return Err(AppError::Validation("Owner name and vehicle number required".into()));
                }
                target_type = Some("vehicles".into());
                serde_json::json!({ "summary": format!("Register vehicle {} ({})", vehicle_number.trim(), owner_name.trim()) })
            }
            ProposalOperation::CompensatingReversal { original_transaction_id, reason, date, .. } => {
                if reason.trim().len() < 3 {
                    return Err(AppError::Validation("Reversal reason is required (min 3 chars)".into()));
                }
                let orig = ledger::get_transaction_by_id(conn, original_transaction_id)?;
                if orig.is_reversed || orig.doc_kind == "REVERSAL" {
                    return Err(AppError::Conflict("This transaction has already been reversed.".into()));
                }
                let (rev_name, before_bal) = load_cust(&orig.customer_id, &mut running_cust_balances, &mut preconditions)?;
                let orig_effect = if orig.category == "SALE" {
                    let delta = orig.amount_paise - orig.paid_amount_paise;
                    if orig.transaction_type == "received" { -delta } else { delta }
                } else if orig.transaction_type == "received" {
                    -orig.amount_paise
                } else {
                    orig.amount_paise
                };
                let after_bal = before_bal - orig_effect;
                running_cust_balances.insert(orig.customer_id.clone(), (rev_name.clone(), after_bal));
                target_type = Some("transactions".into());
                target_id = Some(original_transaction_id.clone());
                serde_json::json!({
                    "summary": format!("Compensating reversal for {} '{}' ({} paise on {}): {}", orig.category, orig.id, orig.amount_paise, date.as_deref().unwrap_or(&orig.tx_date), reason.trim()),
                    "customerId": orig.customer_id,
                    "customerName": rev_name,
                    "originalTransactionId": original_transaction_id,
                    "beforeBalancePaise": before_bal,
                    "balanceDeltaPaise": -orig_effect,
                    "afterBalancePaise": after_bal,
                })
            }
        };

        if !uncertain.is_empty() {
            blocked_count += 1;
        }
        total_warnings += warnings.len();

        let payload_val = serde_json::to_value(&op).map_err(|e| AppError::Internal(e.to_string()))?;
        let row_sha256 = compute_item_row_sha(db_instance_id, idx as i64, &payload_val, &uncertain)?;

        evaluated.push(EvaluatedItem {
            operation_type: op_type,
            target_entity_type: target_type,
            target_entity_id: target_id,
            payload_json: payload_val,
            uncertain_fields: uncertain,
            verified_by_owner,
            warnings,
            preview,
            row_sha256,
        });
    }

    for (cid, (name, after_bal)) in &running_cust_balances {
        let before_bal = preconditions
            .customers
            .get(cid)
            .map(|c| c.current_due_paise)
            .unwrap_or(0);
        affected_customers_summary.push(serde_json::json!({
            "customerId": cid,
            "customerName": name,
            "beforeBalancePaise": before_bal,
            "afterBalancePaise": after_bal,
            "netChangePaise": after_bal - before_bal,
        }));
    }

    let summary = serde_json::json!({
        "itemCount": evaluated.len(),
        "blockedVerificationCount": blocked_count,
        "warningCount": total_warnings,
        "affectedCustomers": affected_customers_summary,
    });

    Ok((evaluated, preconditions, summary))
}

fn compute_batch_content_sha(
    db_instance_id: &str,
    items: &[EvaluatedItem],
    source_doc: Option<&SourceDocumentMeta>,
) -> String {
    let joined_rows: Vec<&str> = items.iter().map(|i| i.row_sha256.as_str()).collect();
    let doc_json = source_doc
        .and_then(|d| serde_json::to_string(d).ok())
        .unwrap_or_default();
    sha256_str(&format!("{}|{}|{}", db_instance_id, joined_rows.join(","), doc_json))
}

pub fn create_proposal_batch(
    conn: &mut Connection,
    input: CreateProposalBatchInput,
    default_agent_source: &str,
) -> AppResult<ProposalBatchDetail> {
    if input.items.is_empty() || input.items.len() > 100 {
        return Err(AppError::Validation(
            "Proposal batch must contain between 1 and 100 items".into(),
        ));
    }

    let db_instance_id = get_db_instance_id(conn)?;
    if default_agent_source != "desktop-ui" {
        if let Some(ref src) = input.agent_source {
            if src.trim().eq_ignore_ascii_case("desktop-ui") {
                return Err(AppError::Validation(
                    "External AI agents cannot impersonate 'desktop-ui'.".into(),
                ));
            }
        }
    }
    let agent_source = input
        .agent_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_agent_source)
        .chars()
        .take(40)
        .collect::<String>();

    let idem_clean = input
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if let Some(ref trimmed) = idem_clean {
        if let Some(existing_id) = tx
            .query_row(
                "SELECT id FROM proposal_batches WHERE idempotency_key = ?1",
                [trimmed],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            drop(tx);
            return get_proposal_batch(conn, &existing_id);
        }
    }

    let (evaluated, preconditions, summary) = match evaluate_batch_items(
        &tx,
        &db_instance_id,
        &input.items,
        None,
    ) {
        Ok(res) => res,
        Err(AppError::Prohibited(msg)) => {
            drop(tx);
            let _ = record_audit_event(
                conn,
                None,
                None,
                None,
                &agent_source,
                "PROHIBITED_OPERATION_BLOCKED",
                None,
                None,
                None,
                None,
                None,
                None,
                &[],
                None,
                "BLOCKED",
                &msg,
                None,
                None,
            );
            return Err(AppError::Prohibited(msg));
        }
        Err(e) => return Err(e),
    };

    let content_sha = compute_batch_content_sha(
        &db_instance_id,
        &evaluated,
        input.source_document.as_ref(),
    );

    let batch_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let ttl_mins = input.expires_in_minutes.unwrap_or(1440).clamp(5, 4320);
    let expires_at = (now + Duration::minutes(ttl_mins)).to_rfc3339();
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("AI Transaction Proposal")
        .chars()
        .take(160)
        .collect::<String>();

    tx.execute(
        "INSERT INTO proposal_batches (
            id, db_instance_id, title, agent_source, status, content_sha256,
            preconditions_json, summary_json, source_document_json, idempotency_key,
            expires_at, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, 'PENDING_APPROVAL', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            batch_id,
            db_instance_id,
            title,
            agent_source,
            content_sha,
            serde_json::to_string(&preconditions).unwrap_or_else(|_| "{}".into()),
            summary.to_string(),
            input.source_document.as_ref().and_then(|d| serde_json::to_string(d).ok()),
            idem_clean,
            expires_at,
            now_str,
        ],
    )?;

    for (idx, ev) in evaluated.iter().enumerate() {
        let item_id = uuid::Uuid::new_v4().to_string();
        let row_status = if ev.uncertain_fields.is_empty() {
            "PENDING"
        } else {
            "BLOCKED_VERIFICATION"
        };
        tx.execute(
            "INSERT INTO proposal_items (
                id, batch_id, item_index, operation_type, target_entity_type, target_entity_id,
                payload_json, uncertain_fields_json, verified_by_owner, row_status,
                warnings_json, preview_json, row_sha256, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12, ?13)",
            params![
                item_id,
                batch_id,
                idx as i64,
                ev.operation_type,
                ev.target_entity_type,
                ev.target_entity_id,
                ev.payload_json.to_string(),
                serde_json::to_string(&ev.uncertain_fields).unwrap_or_else(|_| "[]".into()),
                row_status,
                serde_json::to_string(&ev.warnings).unwrap_or_else(|_| "[]".into()),
                ev.preview.to_string(),
                ev.row_sha256,
                now_str,
            ],
        )?;
    }

    record_audit_event(
        &tx,
        Some(&batch_id),
        None,
        None,
        &agent_source,
        "PROPOSAL_CREATED",
        None,
        Some("proposal_batches"),
        Some(&batch_id),
        None,
        Some(&summary),
        Some(&content_sha),
        &[],
        None,
        "PENDING_APPROVAL",
        &title,
        None,
        None,
    )?;

    tx.commit()?;
    get_proposal_batch(conn, &batch_id)
}

pub fn get_proposal_batch(conn: &Connection, batch_id: &str) -> AppResult<ProposalBatchDetail> {
    let batch_row: Option<(
        String, String, String, String, String, String, String, String, Option<String>,
        Option<String>, String, String, String,
    )> = conn
        .query_row(
            "SELECT id, db_instance_id, title, agent_source, status, content_sha256,
                    preconditions_json, summary_json, source_document_json, idempotency_key,
                    expires_at, created_at, updated_at
             FROM proposal_batches WHERE id = ?1",
            [batch_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                ))
            },
        )
        .optional()?;

    let Some((
        id,
        db_instance_id,
        title,
        agent_source,
        status,
        content_sha256,
        pre_str,
        sum_str,
        src_str,
        idempotency_key,
        expires_at,
        created_at,
        updated_at,
    )) = batch_row
    else {
        return Err(AppError::NotFound(format!("Proposal batch '{}' not found", batch_id)));
    };

    let mut stmt = conn.prepare(
        "SELECT id, batch_id, item_index, operation_type, target_entity_type, target_entity_id,
                payload_json, uncertain_fields_json, verified_by_owner, row_status,
                warnings_json, preview_json, row_sha256, result_entity_id, result_json,
                error_message, updated_at
         FROM proposal_items WHERE batch_id = ?1 ORDER BY item_index ASC",
    )?;
    let items = stmt
        .query_map([batch_id], |r| {
            let p_str: String = r.get(6)?;
            let u_str: String = r.get(7)?;
            let w_str: String = r.get(10)?;
            let pv_str: String = r.get(11)?;
            let res_str: Option<String> = r.get(14)?;
            Ok(ProposalItemRecord {
                id: r.get(0)?,
                batch_id: r.get(1)?,
                item_index: r.get(2)?,
                operation_type: r.get(3)?,
                target_entity_type: r.get(4)?,
                target_entity_id: r.get(5)?,
                payload_json: serde_json::from_str(&p_str).unwrap_or(serde_json::Value::Null),
                uncertain_fields: serde_json::from_str(&u_str).unwrap_or_default(),
                verified_by_owner: r.get::<_, i64>(8)? != 0,
                row_status: r.get(9)?,
                warnings: serde_json::from_str(&w_str).unwrap_or_default(),
                preview: serde_json::from_str(&pv_str).unwrap_or(serde_json::Value::Null),
                row_sha256: r.get(12)?,
                result_entity_id: r.get(13)?,
                result_json: res_str.and_then(|s| serde_json::from_str(&s).ok()),
                error_message: r.get(15)?,
                updated_at: r.get(16)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut astmt = conn.prepare(
        "SELECT id, batch_id, approved_item_ids_json, bound_content_sha256, bound_db_instance_id,
                approved_by_account_id, approved_at, expires_at, consumed_at, revoked_at
         FROM proposal_approvals WHERE batch_id = ?1 ORDER BY approved_at DESC",
    )?;
    let approvals = astmt
        .query_map([batch_id], |r| {
            let ids_str: String = r.get(2)?;
            Ok(ProposalApprovalRecord {
                id: r.get(0)?,
                batch_id: r.get(1)?,
                approved_item_ids: serde_json::from_str(&ids_str).unwrap_or_default(),
                bound_content_sha256: r.get(3)?,
                bound_db_instance_id: r.get(4)?,
                approved_by_account_id: r.get(5)?,
                approved_at: r.get(6)?,
                expires_at: r.get(7)?,
                consumed_at: r.get(8)?,
                revoked_at: r.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(ProposalBatchDetail {
        id,
        db_instance_id,
        title,
        agent_source,
        status,
        content_sha256,
        preconditions: serde_json::from_str(&pre_str).unwrap_or_default(),
        summary: serde_json::from_str(&sum_str).unwrap_or(serde_json::Value::Null),
        source_document: src_str.and_then(|s| serde_json::from_str(&s).ok()),
        idempotency_key,
        expires_at,
        created_at,
        updated_at,
        items,
        approvals,
    })
}

pub fn list_proposal_batches(
    conn: &Connection,
    status_filter: Option<&str>,
    page: Option<i64>,
    limit: Option<i64>,
) -> AppResult<PaginatedResponse<ProposalBatchSummary>> {
    let page = page.unwrap_or(1).max(1);
    let limit = limit.unwrap_or(20).clamp(1, 100);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals): (String, Vec<rusqlite::types::Value>) =
        if let Some(st) = status_filter.map(str::trim).filter(|s| !s.is_empty()) {
            (
                "WHERE pb.status = ?1".into(),
                vec![rusqlite::types::Value::Text(st.to_uppercase())],
            )
        } else {
            (String::new(), Vec::new())
        };

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM proposal_batches pb {where_sql}"),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut p = bind_vals;
    let l_idx = p.len() + 1;
    let o_idx = p.len() + 2;
    p.push(rusqlite::types::Value::Integer(limit));
    p.push(rusqlite::types::Value::Integer(offset));

    let sql = format!(
        "SELECT pb.id, pb.db_instance_id, pb.title, pb.agent_source, pb.status, pb.content_sha256,
                pb.summary_json, pb.expires_at, pb.created_at, pb.updated_at,
                (SELECT COUNT(*) FROM proposal_items pi WHERE pi.batch_id = pb.id),
                (SELECT COUNT(*) FROM proposal_items pi WHERE pi.batch_id = pb.id AND pi.row_status = 'BLOCKED_VERIFICATION'),
                (SELECT COUNT(*) FROM proposal_items pi WHERE pi.batch_id = pb.id AND pi.row_status = 'APPROVED'),
                (SELECT COUNT(*) FROM proposal_items pi WHERE pi.batch_id = pb.id AND pi.row_status = 'APPLIED')
         FROM proposal_batches pb
         {where_sql}
         ORDER BY pb.created_at DESC
         LIMIT ?{l_idx} OFFSET ?{o_idx}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let data = stmt
        .query_map(rusqlite::params_from_iter(p.iter()), |r| {
            let s_str: String = r.get(6)?;
            Ok(ProposalBatchSummary {
                id: r.get(0)?,
                db_instance_id: r.get(1)?,
                title: r.get(2)?,
                agent_source: r.get(3)?,
                status: r.get(4)?,
                content_sha256: r.get(5)?,
                summary: serde_json::from_str(&s_str).unwrap_or(serde_json::Value::Null),
                expires_at: r.get(7)?,
                created_at: r.get(8)?,
                updated_at: r.get(9)?,
                item_count: r.get(10)?,
                pending_verification_count: r.get(11)?,
                approved_count: r.get(12)?,
                applied_count: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let total_pages = if total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(PaginatedResponse {
        data,
        total,
        page,
        limit,
        total_pages,
    })
}

/// Owner-only edit or verification of a proposal item inside AquaSync desktop UI.
/// Automatically revokes any prior unconsumed approvals on this batch!
pub fn verify_or_edit_proposal_item(
    conn: &mut Connection,
    owner_account_id: &str,
    batch_id: &str,
    item_id: &str,
    updated_operation: Option<serde_json::Value>,
    mark_verified: bool,
) -> AppResult<ProposalBatchDetail> {
    let detail = get_proposal_batch(conn, batch_id)?;
    if matches!(detail.status.as_str(), "APPLIED" | "REJECTED" | "EXPIRED") {
        return Err(AppError::Conflict(format!(
            "Cannot modify batch in status '{}'",
            detail.status
        )));
    }
    let db_instance_id = get_db_instance_id(conn)?;
    if detail.db_instance_id != db_instance_id {
        return Err(AppError::PreconditionFailed("Database instance ID mismatch".into()));
    }

    let mut inputs: Vec<ProposalItemInput> = Vec::with_capacity(detail.items.len());
    let mut prior_verified: Vec<bool> = Vec::with_capacity(detail.items.len());
    let mut found = false;
    let mut before_val = serde_json::Value::Null;

    for it in &detail.items {
        if it.id == item_id {
            found = true;
            before_val = it.payload_json.clone();
            let op_val = updated_operation.clone().unwrap_or_else(|| it.payload_json.clone());
            let new_uncertain = if mark_verified || updated_operation.is_some() {
                Vec::new()
            } else {
                it.uncertain_fields.clone()
            };
            inputs.push(ProposalItemInput {
                operation: op_val,
                uncertain_fields: new_uncertain,
            });
            prior_verified.push(mark_verified || updated_operation.is_some() || it.verified_by_owner);
        } else {
            inputs.push(ProposalItemInput {
                operation: it.payload_json.clone(),
                uncertain_fields: it.uncertain_fields.clone(),
            });
            prior_verified.push(it.verified_by_owner);
        }
    }
    if !found {
        return Err(AppError::NotFound("Proposal item not found in batch".into()));
    }

    let (evaluated, preconditions, summary) =
        evaluate_batch_items(conn, &db_instance_id, &inputs, Some(&prior_verified))?;
    let content_sha =
        compute_batch_content_sha(&db_instance_id, &evaluated, detail.source_document.as_ref());
    let now_str = Utc::now().to_rfc3339();

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Editing invalidates ANY prior unconsumed approval on this batch!
    tx.execute(
        "UPDATE proposal_approvals SET revoked_at = ?1 WHERE batch_id = ?2 AND consumed_at IS NULL AND revoked_at IS NULL",
        params![now_str, batch_id],
    )?;

    for (it, ev) in detail.items.iter().zip(evaluated.iter()) {
        let new_status = if it.row_status == "REJECTED" || it.row_status == "APPLIED" {
            it.row_status.clone()
        } else if !ev.uncertain_fields.is_empty() {
            "BLOCKED_VERIFICATION".to_string()
        } else {
            "PENDING".to_string()
        };
        tx.execute(
            "UPDATE proposal_items
             SET operation_type = ?1, target_entity_type = ?2, target_entity_id = ?3,
                 payload_json = ?4, uncertain_fields_json = ?5, verified_by_owner = ?6,
                 row_status = ?7, warnings_json = ?8, preview_json = ?9, row_sha256 = ?10, updated_at = ?11
             WHERE id = ?12",
            params![
                ev.operation_type,
                ev.target_entity_type,
                ev.target_entity_id,
                ev.payload_json.to_string(),
                serde_json::to_string(&ev.uncertain_fields).unwrap_or_else(|_| "[]".into()),
                if ev.verified_by_owner { 1 } else { 0 },
                new_status,
                serde_json::to_string(&ev.warnings).unwrap_or_else(|_| "[]".into()),
                ev.preview.to_string(),
                ev.row_sha256,
                now_str,
                it.id,
            ],
        )?;
    }

    tx.execute(
        "UPDATE proposal_batches
         SET status = 'PENDING_APPROVAL', content_sha256 = ?1, preconditions_json = ?2,
             summary_json = ?3, updated_at = ?4
         WHERE id = ?5",
        params![
            content_sha,
            serde_json::to_string(&preconditions).unwrap_or_else(|_| "{}".into()),
            summary.to_string(),
            now_str,
            batch_id,
        ],
    )?;

    record_audit_event(
        &tx,
        Some(batch_id),
        Some(item_id),
        None,
        "desktop-ui",
        "PROPOSAL_ITEM_VERIFIED_OR_EDITED",
        None,
        Some("proposal_items"),
        Some(item_id),
        Some(&before_val),
        updated_operation.as_ref(),
        Some(&content_sha),
        &[],
        None,
        "PENDING_APPROVAL",
        &format!("Owner {} verified/edited item", owner_account_id),
        None,
        None,
    )?;

    tx.commit()?;
    get_proposal_batch(conn, batch_id)
}

fn check_preconditions_live(conn: &Connection, pre: &BatchPreconditions) -> AppResult<()> {
    for (cid, snap) in &pre.customers {
        let row: Option<(i64, i64, i64, String)> = conn
            .query_row(
                "SELECT current_due_paise, total_purchase_paise, total_paid_paise, updated_at
                 FROM customers WHERE id = ?1",
                [cid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((due, purch, paid, upd)) = row else {
            return Err(AppError::PreconditionFailed(format!(
                "Customer {} no longer exists",
                cid
            )));
        };
        if due != snap.current_due_paise
            || purch != snap.total_purchase_paise
            || paid != snap.total_paid_paise
            || upd != snap.updated_at
        {
            return Err(AppError::PreconditionFailed(format!(
                "Stale customer balance/state detected for {}: expected due {} (updated {}), found {} (updated {}). Reject or re-create proposal with fresh state.",
                cid, snap.current_due_paise, snap.updated_at, due, upd
            )));
        }
    }
    for (iid, snap) in &pre.inventory {
        let row: Option<(i64, i64)> = conn
            .query_row(
                "SELECT version, current_stock_milli FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                [iid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((ver, stock)) = row else {
            return Err(AppError::PreconditionFailed(format!(
                "Inventory item {} missing or archived",
                iid
            )));
        };
        if ver != snap.version || stock != snap.current_stock_milli {
            return Err(AppError::PreconditionFailed(format!(
                "Stale stock version for {}: expected v{} ({}), found v{} ({})",
                iid, snap.version, snap.current_stock_milli, ver, stock
            )));
        }
    }
    Ok(())
}

fn compute_item_row_sha(
    db_instance_id: &str,
    item_index: i64,
    payload_val: &serde_json::Value,
    uncertain: &[UncertainFieldInput],
) -> AppResult<String> {
    let canonical_str =
        serde_json::to_string(payload_val).map_err(|e| AppError::Internal(e.to_string()))?;
    let uncertain_str =
        serde_json::to_string(uncertain).map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(sha256_str(&format!(
        "{}|{}|{}|{}",
        db_instance_id, item_index, canonical_str, uncertain_str
    )))
}

fn compute_bound_approval_sha(
    db_instance_id: &str,
    batch_id: &str,
    items: &[&ProposalItemRecord],
) -> AppResult<String> {
    let mut parts = Vec::with_capacity(items.len());
    for it in items {
        let parsed_op = parse_and_guard_operation(&it.payload_json)?;
        let payload_val =
            serde_json::to_value(&parsed_op).map_err(|e| AppError::Internal(e.to_string()))?;
        let recomputed = compute_item_row_sha(
            db_instance_id,
            it.item_index,
            &payload_val,
            &it.uncertain_fields,
        )?;
        if recomputed != it.row_sha256 {
            return Err(AppError::PreconditionFailed(format!(
                "Proposal row #{} integrity checksum mismatch (payload or uncertain fields modified)",
                it.item_index + 1
            )));
        }
        let att_sha = it
            .preview
            .get("attachmentInspection")
            .and_then(|v| v.get("sha256"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        parts.push(format!("{}:{}:{}", it.id, recomputed, att_sha));
    }
    Ok(sha256_str(&format!(
        "{}|{}|{}",
        db_instance_id,
        batch_id,
        parts.join("|")
    )))
}

/// Owner-only approval of specific items or entire proposal batch.
pub fn approve_proposal_batch(
    conn: &mut Connection,
    owner_account_id: &str,
    batch_id: &str,
    item_ids: Option<Vec<String>>,
) -> AppResult<ProposalApprovalRecord> {
    let detail = get_proposal_batch(conn, batch_id)?;
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    if matches!(detail.status.as_str(), "APPLIED" | "REJECTED" | "EXPIRED") {
        return Err(AppError::Conflict(format!(
            "Cannot approve batch in status '{}'",
            detail.status
        )));
    }
    let batch_exp = DateTime::parse_from_rfc3339(&detail.expires_at)
        .map_err(|_| AppError::Validation("Invalid batch expiry".into()))?
        .with_timezone(&Utc);
    if batch_exp <= now {
        conn.execute(
            "UPDATE proposal_batches SET status = 'EXPIRED', updated_at = ?1 WHERE id = ?2",
            params![now_str, batch_id],
        )?;
        return Err(AppError::Expired("Proposal batch has expired".into()));
    }

    let db_instance_id = get_db_instance_id(conn)?;
    if detail.db_instance_id != db_instance_id {
        return Err(AppError::PreconditionFailed(
            "Proposal belongs to a different database instance".into(),
        ));
    }

    let selected: Vec<&ProposalItemRecord> = if let Some(ref ids) = item_ids {
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        detail
            .items
            .iter()
            .filter(|it| id_set.contains(it.id.as_str()))
            .collect()
    } else {
        detail
            .items
            .iter()
            .filter(|it| matches!(it.row_status.as_str(), "PENDING" | "APPROVED" | "BLOCKED_VERIFICATION"))
            .collect()
    };

    if selected.is_empty() {
        return Err(AppError::Validation(
            "No eligible proposal rows selected for approval".into(),
        ));
    }

    for it in &selected {
        if it.row_status == "BLOCKED_VERIFICATION" || (!it.uncertain_fields.is_empty() && !it.verified_by_owner) {
            return Err(AppError::Validation(format!(
                "Row #{} ('{}') has unverified ambiguous fields (NEEDS_USER_VERIFICATION). Verify or edit exact values before approving.",
                it.item_index + 1,
                it.operation_type
            )));
        }
        if matches!(it.row_status.as_str(), "REJECTED" | "APPLIED") {
            return Err(AppError::Conflict(format!(
                "Row #{} is already '{}'",
                it.item_index + 1,
                it.row_status
            )));
        }
    }

    // First verify original creation preconditions still hold, then re-evaluate fresh preconditions
    check_preconditions_live(conn, &detail.preconditions)?;
    let inputs: Vec<ProposalItemInput> = detail
        .items
        .iter()
        .map(|it| ProposalItemInput {
            operation: it.payload_json.clone(),
            uncertain_fields: it.uncertain_fields.clone(),
        })
        .collect();
    let verified_flags: Vec<bool> = detail.items.iter().map(|i| i.verified_by_owner).collect();
    let (_, fresh_preconditions, _) =
        evaluate_batch_items(conn, &db_instance_id, &inputs, Some(&verified_flags))?;
    check_preconditions_live(conn, &fresh_preconditions)?;

    let bound_sha = compute_bound_approval_sha(&db_instance_id, batch_id, &selected)?;
    let approval_id = uuid::Uuid::new_v4().to_string();
    let app_exp_dt = (now + Duration::hours(1)).min(batch_exp);
    let app_expires_at = app_exp_dt.to_rfc3339();
    let approved_ids: Vec<String> = selected.iter().map(|it| it.id.clone()).collect();

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Supersede any older unconsumed approvals for this batch
    tx.execute(
        "UPDATE proposal_approvals SET revoked_at = ?1 WHERE batch_id = ?2 AND consumed_at IS NULL AND revoked_at IS NULL",
        params![now_str, batch_id],
    )?;

    tx.execute(
        "INSERT INTO proposal_approvals (
            id, batch_id, approved_item_ids_json, bound_content_sha256, bound_db_instance_id,
            bound_preconditions_json, approved_by_account_id, approved_at, expires_at, consumed_at, revoked_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL)",
        params![
            approval_id,
            batch_id,
            serde_json::to_string(&approved_ids).unwrap_or_else(|_| "[]".into()),
            bound_sha,
            db_instance_id,
            serde_json::to_string(&fresh_preconditions).unwrap_or_else(|_| "{}".into()),
            owner_account_id,
            now_str,
            app_expires_at,
        ],
    )?;

    for aid in &approved_ids {
        tx.execute(
            "UPDATE proposal_items SET row_status = 'APPROVED', updated_at = ?1 WHERE id = ?2",
            params![now_str, aid],
        )?;
    }

    let remaining_pending: i64 = tx.query_row(
        "SELECT COUNT(*) FROM proposal_items WHERE batch_id = ?1 AND row_status IN ('PENDING', 'BLOCKED_VERIFICATION')",
        [batch_id],
        |r| r.get(0),
    )?;
    let new_batch_status = if remaining_pending == 0 {
        "APPROVED"
    } else {
        "PARTIALLY_APPROVED"
    };
    tx.execute(
        "UPDATE proposal_batches SET status = ?1, preconditions_json = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            new_batch_status,
            serde_json::to_string(&fresh_preconditions).unwrap_or_else(|_| "{}".into()),
            now_str,
            batch_id,
        ],
    )?;

    record_audit_event(
        &tx,
        Some(batch_id),
        None,
        Some(&approval_id),
        "desktop-ui",
        "PROPOSAL_APPROVED",
        None,
        Some("proposal_batches"),
        Some(batch_id),
        None,
        Some(&serde_json::json!({ "approvedItemIds": approved_ids })),
        Some(&bound_sha),
        &[],
        None,
        new_batch_status,
        "Owner explicitly approved proposal row(s)",
        Some(&now_str),
        None,
    )?;

    tx.commit()?;
    Ok(ProposalApprovalRecord {
        id: approval_id,
        batch_id: batch_id.to_string(),
        approved_item_ids: approved_ids,
        bound_content_sha256: bound_sha,
        bound_db_instance_id: db_instance_id,
        approved_by_account_id: owner_account_id.to_string(),
        approved_at: now_str,
        expires_at: app_expires_at,
        consumed_at: None,
        revoked_at: None,
    })
}

pub fn reject_proposal(
    conn: &mut Connection,
    owner_account_id: &str,
    batch_id: &str,
    item_id: Option<&str>,
    reason: &str,
) -> AppResult<ProposalBatchDetail> {
    let detail = get_proposal_batch(conn, batch_id)?;
    if matches!(detail.status.as_str(), "APPLIED") {
        return Err(AppError::Conflict("Already applied batch cannot be rejected; propose a compensating reversal instead".into()));
    }
    let clean_reason = reason.trim();
    let reason_str = if clean_reason.is_empty() {
        "Rejected by owner"
    } else {
        clean_reason
    };
    let now_str = Utc::now().to_rfc3339();
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE proposal_approvals SET revoked_at = ?1 WHERE batch_id = ?2 AND consumed_at IS NULL AND revoked_at IS NULL",
        params![now_str, batch_id],
    )?;

    if let Some(iid) = item_id {
        let changed = tx.execute(
            "UPDATE proposal_items SET row_status = 'REJECTED', error_message = ?1, updated_at = ?2
             WHERE id = ?3 AND batch_id = ?4 AND row_status != 'APPLIED'",
            params![reason_str, now_str, iid, batch_id],
        )?;
        if changed == 0 {
            return Err(AppError::NotFound("Rejectable proposal item not found".into()));
        }
        let open_rows: i64 = tx.query_row(
            "SELECT COUNT(*) FROM proposal_items WHERE batch_id = ?1 AND row_status NOT IN ('REJECTED', 'SKIPPED')",
            [batch_id],
            |r| r.get(0),
        )?;
        if open_rows == 0 {
            tx.execute(
                "UPDATE proposal_batches SET status = 'REJECTED', updated_at = ?1 WHERE id = ?2",
                params![now_str, batch_id],
            )?;
        } else {
            tx.execute(
                "UPDATE proposal_batches SET updated_at = ?1 WHERE id = ?2",
                params![now_str, batch_id],
            )?;
        }
    } else {
        tx.execute(
            "UPDATE proposal_items SET row_status = 'REJECTED', error_message = ?1, updated_at = ?2
             WHERE batch_id = ?3 AND row_status != 'APPLIED'",
            params![reason_str, now_str, batch_id],
        )?;
        tx.execute(
            "UPDATE proposal_batches SET status = 'REJECTED', updated_at = ?1 WHERE id = ?2",
            params![now_str, batch_id],
        )?;
    }

    record_audit_event(
        &tx,
        Some(batch_id),
        item_id,
        None,
        "desktop-ui",
        "PROPOSAL_REJECTED",
        None,
        Some("proposal_batches"),
        Some(batch_id),
        None,
        None,
        Some(&detail.content_sha256),
        &[],
        None,
        "REJECTED",
        &format!("{} (owner {})", reason_str, owner_account_id),
        None,
        None,
    )?;

    tx.commit()?;
    get_proposal_batch(conn, batch_id)
}

fn ingest_approved_attachment(
    conn: &Connection,
    paths: &DbPaths,
    source_path: &str,
    expected_sha256: Option<&str>,
) -> AppResult<AttachmentInfo> {
    use sha2::{Digest, Sha256};
    let meta = fs::symlink_metadata(source_path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(AppError::Validation(
            "Attachment path must be a regular non-symlink file.".into(),
        ));
    }
    if meta.len() > storage::MAX_ATTACHMENT_BYTES as u64 {
        return Err(AppError::Validation(format!(
            "Attachment exceeds maximum allowed size ({} bytes).",
            storage::MAX_ATTACHMENT_BYTES
        )));
    }
    let bytes = fs::read(source_path)?;
    let actual_sha = format!("{:x}", Sha256::digest(&bytes));
    if let Some(exp) = expected_sha256 {
        if actual_sha != exp {
            return Err(AppError::PreconditionFailed(format!(
                "Attachment '{}' modified after proposal preview/approval (expected sha {}, got {})",
                source_path, exp, actual_sha
            )));
        }
    }
    let fname = std::path::Path::new(source_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment.bin");
    storage::store_attachment_bytes(conn, paths, fname, &bytes)
}

/// Executes an owner-approved batch atomically inside a single SQLite `BEGIN IMMEDIATE` transaction.
pub fn apply_approved_batch(
    conn: &mut Connection,
    paths: &DbPaths,
    batch_id: &str,
    approval_id_opt: Option<&str>,
    caller_source: &str,
) -> AppResult<ProposalReceipt> {
    let detail = get_proposal_batch(conn, batch_id)?;
    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let db_instance_id = get_db_instance_id(conn)?;

    if detail.db_instance_id != db_instance_id {
        return Err(AppError::PreconditionFailed(
            "Database instance mismatch: proposal was created for a different database".into(),
        ));
    }

    let approval_row: Option<(
        String, String, String, String, String, String, String, Option<String>, Option<String>,
    )> = if let Some(aid) = approval_id_opt {
        conn.query_row(
            "SELECT id, approved_item_ids_json, bound_content_sha256, bound_db_instance_id,
                    bound_preconditions_json, approved_at, expires_at, consumed_at, revoked_at
             FROM proposal_approvals WHERE id = ?1 AND batch_id = ?2",
            params![aid, batch_id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                    r.get(6)?, r.get(7)?, r.get(8)?,
                ))
            },
        )
        .optional()?
    } else {
        conn.query_row(
            "SELECT id, approved_item_ids_json, bound_content_sha256, bound_db_instance_id,
                    bound_preconditions_json, approved_at, expires_at, consumed_at, revoked_at
             FROM proposal_approvals WHERE batch_id = ?1
             ORDER BY approved_at DESC LIMIT 1",
            [batch_id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                    r.get(6)?, r.get(7)?, r.get(8)?,
                ))
            },
        )
        .optional()?
    };

    let Some((
        approval_id,
        approved_ids_str,
        bound_sha,
        bound_db_id,
        bound_pre_str,
        approved_at,
        app_expires_at,
        consumed_at,
        revoked_at,
    )) = approval_row
    else {
        return Err(AppError::Forbidden(
            "No valid owner approval exists for this proposal batch".into(),
        ));
    };

    if consumed_at.is_some() {
        return Err(AppError::Conflict(
            "Approval already consumed; single-use approval replay rejected".into(),
        ));
    }
    if revoked_at.is_some() {
        return Err(AppError::Forbidden(
            "Approval was revoked because the proposal was modified or rejected".into(),
        ));
    }
    if bound_db_id != db_instance_id {
        return Err(AppError::PreconditionFailed(
            "Approval DB instance binding mismatch".into(),
        ));
    }

    let app_exp = DateTime::parse_from_rfc3339(&app_expires_at)
        .map_err(|_| AppError::Validation("Invalid approval expiry".into()))?
        .with_timezone(&Utc);
    let batch_exp = DateTime::parse_from_rfc3339(&detail.expires_at)
        .map_err(|_| AppError::Validation("Invalid batch expiry".into()))?
        .with_timezone(&Utc);
    if app_exp <= now || batch_exp <= now {
        return Err(AppError::Expired(
            "Approval or proposal batch has expired; obtain fresh owner approval".into(),
        ));
    }

    let approved_ids: Vec<String> = serde_json::from_str(&approved_ids_str)
        .map_err(|_| AppError::Internal("Corrupted approved_item_ids_json".into()))?;
    let id_set: HashSet<&str> = approved_ids.iter().map(String::as_str).collect();

    let items_to_apply: Vec<&ProposalItemRecord> = detail
        .items
        .iter()
        .filter(|it| id_set.contains(it.id.as_str()))
        .collect();
    if items_to_apply.len() != approved_ids.len() || items_to_apply.is_empty() {
        return Err(AppError::PreconditionFailed(
            "Approved item list does not match proposal items".into(),
        ));
    }
    for it in &items_to_apply {
        if it.row_status != "APPROVED" || !it.uncertain_fields.is_empty() && !it.verified_by_owner {
            return Err(AppError::Forbidden(format!(
                "Row #{} is not in valid APPROVED state (status '{}')",
                it.item_index + 1,
                it.row_status
            )));
        }
    }

    let current_bound_sha = compute_bound_approval_sha(&db_instance_id, batch_id, &items_to_apply)?;
    if current_bound_sha != bound_sha {
        return Err(AppError::PreconditionFailed(
            "Proposal payload changed after approval (content SHA-256 mismatch)".into(),
        ));
    }

    let bound_pre: BatchPreconditions = serde_json::from_str(&bound_pre_str).map_err(|e| {
        AppError::Internal(format!("Corrupt bound proposal preconditions JSON: {e}"))
    })?;

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

    // Re-check preconditions strictly inside IMMEDIATE write lock
    check_preconditions_live(&tx, &bound_pre)?;

    // Atomically mark single-use approval consumed BEFORE executing mutations
    let consumed_rows = tx.execute(
        "UPDATE proposal_approvals
         SET consumed_at = ?1
         WHERE id = ?2 AND batch_id = ?3 AND consumed_at IS NULL AND revoked_at IS NULL",
        params![now_str, approval_id, batch_id],
    )?;
    if consumed_rows == 0 {
        return Err(AppError::Conflict(
            "Approval could not be claimed atomically (already consumed or revoked)".into(),
        ));
    }

    let mut temp_ref_to_customer_id: HashMap<String, String> = HashMap::new();
    let mut created_entities: Vec<String> = Vec::new();
    let mut applied_ids: Vec<String> = Vec::new();

    for it in &items_to_apply {
        let op = parse_and_guard_operation(&it.payload_json)?;
        let expected_att_sha = it
            .preview
            .get("attachmentInspection")
            .and_then(|v| v.get("sha256"))
            .and_then(|v| v.as_str());

        let (affected_type, affected_id, before_state, after_state, att_refs, rev_of): (
            String,
            String,
            Option<serde_json::Value>,
            serde_json::Value,
            Vec<serde_json::Value>,
            Option<String>,
        ) = match op {
            ProposalOperation::CreateCustomer {
                temp_customer_ref,
                name,
                phone,
                business_name,
                gst_number,
                address,
                party_role,
            } => {
                let rec = customers::create_party_in_tx(
                    &tx,
                    CreatePartyInput {
                        name,
                        phone,
                        business_name,
                        gst_number,
                        address,
                        party_role,
                    },
                )?;
                if let Some(tref) = temp_customer_ref {
                    temp_ref_to_customer_id.insert(tref, rec.id.clone());
                }
                (
                    "customers".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::UpdateCustomer {
                id,
                name,
                phone,
                business_name,
                gst_number,
                address,
            } => {
                let before = customers::get_customer_detail(&tx, &id)
                    .ok()
                    .and_then(|d| serde_json::to_value(d.customer).ok());
                let rec = customers::update_customer(
                    &tx,
                    UpdateCustomerInput {
                        id: id.clone(),
                        name,
                        phone,
                        business_name,
                        gst_number,
                        address,
                    },
                )?;
                (
                    "customers".into(),
                    rec.id.clone(),
                    before,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateSale {
                customer_id,
                temp_customer_ref,
                sale_type,
                items: line_items,
                transportation_cost_paise,
                paid_amount_paise,
                payment_method,
                date,
                notes,
                source_attachment_path,
                idempotency_key,
                ..
            } => {
                let resolved_cid = if let Some(cid) = customer_id {
                    cid
                } else if let Some(ref tref) = temp_customer_ref {
                    temp_ref_to_customer_id.get(tref).cloned().ok_or_else(|| {
                        AppError::PreconditionFailed(format!("Unresolved tempCustomerRef '{}'", tref))
                    })?
                } else {
                    return Err(AppError::Validation("Missing customerId".into()));
                };

                let mut att_id: Option<String> = None;
                let mut refs = Vec::new();
                if let Some(ref path) = source_attachment_path {
                    let info = ingest_approved_attachment(&tx, paths, path, expected_att_sha)?;
                    att_id = Some(info.id.clone());
                    refs.push(serde_json::to_value(&info).unwrap_or(serde_json::Value::Null));
                }
                let idem = idempotency_key.unwrap_or_else(|| format!("prop_{}_{}", it.id, approval_id));
                let before_due = bound_pre
                    .customers
                    .get(&resolved_cid)
                    .map(|c| serde_json::json!({ "currentDuePaise": c.current_due_paise }));
                let eff_method = if paid_amount_paise > 0 {
                    Some(payment_method.unwrap_or_else(|| "cash".to_string()))
                } else {
                    None
                };
                let eng_res = engine::post_sale_in_tx(
                    &tx,
                    PostSaleV2Input {
                        customer_id: resolved_cid,
                        sale_type,
                        items: line_items
                            .into_iter()
                            .map(|li| SaleItemV2Input {
                                item_id: li.item_id,
                                name: li.name,
                                qty_milli: li.qty_milli,
                                price_paise: li.price_paise,
                                discount_paise: li.discount_paise,
                                hsn_code: li.hsn_code,
                            })
                            .collect(),
                        outward_freight_paise: transportation_cost_paise,
                        paid_amount_paise,
                        payment_method: eff_method,
                        date,
                        receipt_attachment_id: att_id,
                        idempotency_key: idem,
                        notes: notes.unwrap_or_default(),
                        doc_kind: None,
                    },
                )?;
                let rec = ledger::get_transaction_by_id(&tx, &eng_res.tx_id)?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    before_due,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    refs,
                    None,
                )
            }
            ProposalOperation::CreatePurchase {
                supplier_id,
                temp_customer_ref,
                items: p_items,
                inward_freight_paise,
                paid_amount_paise,
                payment_method,
                date,
                notes,
                source_attachment_path,
                idempotency_key,
            } => {
                let resolved_sid = if let Some(sid) = supplier_id {
                    sid
                } else if let Some(ref tref) = temp_customer_ref {
                    temp_ref_to_customer_id.get(tref).cloned().ok_or_else(|| {
                        AppError::PreconditionFailed(format!("Unresolved tempCustomerRef '{}'", tref))
                    })?
                } else {
                    return Err(AppError::Validation("Missing supplierId".into()));
                };
                let mut att_id: Option<String> = None;
                let mut refs = Vec::new();
                if let Some(ref path) = source_attachment_path {
                    let info = ingest_approved_attachment(&tx, paths, path, expected_att_sha)?;
                    att_id = Some(info.id.clone());
                    refs.push(serde_json::to_value(&info).unwrap_or(serde_json::Value::Null));
                }
                let idem = idempotency_key.unwrap_or_else(|| format!("pur_{}_{}", it.id, approval_id));
                let eff_method = if paid_amount_paise > 0 {
                    Some(payment_method.unwrap_or_else(|| "cash".to_string()))
                } else {
                    None
                };
                let eng_res = engine::post_purchase_in_tx(
                    &tx,
                    CreatePurchaseInput {
                        supplier_id: resolved_sid,
                        items: p_items,
                        inward_freight_paise,
                        paid_amount_paise,
                        payment_method: eff_method,
                        date,
                        receipt_attachment_id: att_id,
                        idempotency_key: idem,
                        notes: notes.unwrap_or_default(),
                    },
                )?;
                let rec = ledger::get_transaction_by_id(&tx, &eng_res.tx_id)?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    refs,
                    None,
                )
            }
            ProposalOperation::CreateSalesReturn {
                original_transaction_id,
                return_items,
                is_damaged,
                date,
                notes,
                idempotency_key,
            } => {
                let idem = idempotency_key.unwrap_or_else(|| format!("sret_{}_{}", it.id, approval_id));
                let eng_res = engine::post_sales_return_in_tx(
                    &tx,
                    CreateSalesReturnInput {
                        original_tx_id: original_transaction_id,
                        return_items: return_items
                            .into_iter()
                            .map(|li| SaleItemV2Input {
                                item_id: li.item_id,
                                name: li.name,
                                qty_milli: li.qty_milli,
                                price_paise: li.price_paise,
                                discount_paise: li.discount_paise,
                                hsn_code: li.hsn_code,
                            }.into())
                            .collect(),
                        is_damaged,
                        date,
                        notes: notes.unwrap_or_default(),
                        idempotency_key: idem,
                    },
                )?;
                let rec = ledger::get_transaction_by_id(&tx, &eng_res.tx_id)?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreatePurchaseReturn {
                supplier_id,
                items: pr_items,
                original_purchase_tx_id,
                date,
                notes,
                idempotency_key,
            } => {
                let idem = idempotency_key.unwrap_or_else(|| format!("pret_{}_{}", it.id, approval_id));
                let eng_res = engine::post_purchase_return_in_tx(
                    &tx,
                    CreatePurchaseReturnInput {
                        supplier_id,
                        items: pr_items,
                        original_purchase_tx_id,
                        date,
                        notes: notes.unwrap_or_default(),
                        idempotency_key: idem,
                    },
                )?;
                let rec = ledger::get_transaction_by_id(&tx, &eng_res.tx_id)?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateExpense {
                expense_date,
                category,
                description,
                amount_paise,
                payment_method,
                vendor_name,
                notes,
            } => {
                let (_, exp_ms) = parse_tx_date(Some(&expense_date))?;
                let rec = expenses::create_expense_in_tx(
                    &tx,
                    expenses::CreateExpenseInput {
                        expense_date,
                        expense_date_epoch_ms: exp_ms,
                        category,
                        description,
                        amount_paise,
                        payment_method,
                        vendor_name: vendor_name.unwrap_or_default(),
                        receipt_attachment_id: None,
                        notes: notes.unwrap_or_default(),
                    },
                )?;
                (
                    "expenses".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateOrder {
                customer_id,
                temp_customer_ref,
                order_date,
                expected_delivery_date,
                reserve_stock,
                advance_paid_paise,
                advance_payment_method,
                items,
                notes,
                idempotency_key,
            } => {
                let resolved_cid = if let Some(cid) = customer_id {
                    cid
                } else if let Some(ref tref) = temp_customer_ref {
                    temp_ref_to_customer_id.get(tref).cloned().ok_or_else(|| {
                        AppError::PreconditionFailed(format!("Unresolved tempCustomerRef '{}'", tref))
                    })?
                } else {
                    return Err(AppError::Validation("Missing customerId".into()));
                };
                let rec = crate::services::orders::create_order_in_tx(
                    &tx,
                    crate::services::orders::CreateOrderInput {
                        customer_id: resolved_cid,
                        order_date,
                        expected_delivery_date,
                        reserve_stock: reserve_stock.unwrap_or(true),
                        advance_paid_paise,
                        advance_payment_method,
                        items,
                        notes,
                        idempotency_key: idempotency_key.unwrap_or_else(|| format!("prop_{}", it.id)),
                    },
                )?;
                (
                    "orders".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateProductionBatch {
                bom_id,
                finished_item_id,
                batch_date,
                mode,
                planned_qty_milli,
                good_qty_milli,
                labour_cost_paise,
                overhead_cost_paise,
                labour_source,
                consumptions,
                notes,
                idempotency_key,
            } => {
                let rec = crate::services::manufacturing::create_production_batch_in_tx(
                    &tx,
                    crate::services::manufacturing::CreateProductionBatchInput {
                        bom_id,
                        finished_item_id,
                        batch_date,
                        mode,
                        planned_qty_milli,
                        good_qty_milli,
                        wastage_qty_milli: None,
                        damaged_qty_milli: None,
                        scrap_qty_milli: None,
                        scrap_recovery_paise: None,
                        labour_cost_paise,
                        overhead_cost_paise,
                        labour_source,
                        consumptions,
                        notes,
                        idempotency_key: idempotency_key.unwrap_or_else(|| format!("prop_{}", it.id)),
                    },
                )?;
                (
                    "production_batches".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreatePayment {
                customer_id,
                temp_customer_ref,
                payment_type,
                payment_method,
                amount_paise,
                date,
                notes,
                source_attachment_path,
                idempotency_key,
            } => {
                let resolved_cid = if let Some(cid) = customer_id {
                    cid
                } else if let Some(ref tref) = temp_customer_ref {
                    temp_ref_to_customer_id.get(tref).cloned().ok_or_else(|| {
                        AppError::PreconditionFailed(format!("Unresolved tempCustomerRef '{}'", tref))
                    })?
                } else {
                    return Err(AppError::Validation("Missing customerId".into()));
                };
                let mut att_id: Option<String> = None;
                let mut refs = Vec::new();
                if let Some(ref path) = source_attachment_path {
                    let info = ingest_approved_attachment(&tx, paths, path, expected_att_sha)?;
                    att_id = Some(info.id.clone());
                    refs.push(serde_json::to_value(&info).unwrap_or(serde_json::Value::Null));
                }
                let idem = idempotency_key.unwrap_or_else(|| format!("prop_{}_{}", it.id, approval_id));
                let before_due = bound_pre
                    .customers
                    .get(&resolved_cid)
                    .map(|c| serde_json::json!({ "currentDuePaise": c.current_due_paise }));
                let (rec, _) = ledger::create_payment_in_tx(
                    &tx,
                    CreatePaymentInput {
                        customer_id: resolved_cid,
                        payment_type,
                        payment_method,
                        amount_paise,
                        date,
                        notes,
                        receipt_attachment_id: att_id,
                        idempotency_key: idem,
                    },
                )?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    before_due,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    refs,
                    None,
                )
            }
            ProposalOperation::AttachReceipt {
                transaction_id,
                source_attachment_path,
            } => {
                let info = ingest_approved_attachment(&tx, paths, &source_attachment_path, expected_att_sha)?;
                let rec = ledger::attach_receipt_to_transaction(&tx, &transaction_id, &info.id)?;
                let ref_val = serde_json::to_value(&info).unwrap_or(serde_json::Value::Null);
                (
                    "transactions".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![ref_val],
                    None,
                )
            }
            ProposalOperation::CreateInventoryItem {
                name,
                sku,
                category,
                unit,
                minimum_stock_milli,
            } => {
                let rec = inventory::create_inventory_item_in_tx(
                    &tx,
                    CreateStockItemInput {
                        name,
                        sku,
                        category,
                        unit,
                        minimum_stock_milli,
                    },
                )?;
                (
                    "inventory_items".into(),
                    rec.id.clone(),
                    None,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::UpdateInventoryItem {
                id,
                name,
                category,
                unit,
                minimum_stock_milli,
            } => {
                let before = inventory::get_inventory_item(&tx, &id)
                    .ok()
                    .and_then(|r| serde_json::to_value(r).ok());
                let rec = inventory::update_inventory_item_v2_in_tx(
                    &tx,
                    crate::models::UpdateStockItemV2Input {
                        id,
                        name,
                        category,
                        unit,
                        minimum_stock_milli,
                        item_type: None,
                        hsn_code: None,
                        default_gst_bps: None,
                        default_sell_price_paise: None,
                    },
                )?;
                (
                    "inventory_items".into(),
                    rec.id.clone(),
                    before,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::StockIn {
                item_id,
                reason,
                quantity_milli,
                notes,
                expected_version,
            } => {
                let before = inventory::get_inventory_item(&tx, &item_id)
                    .ok()
                    .and_then(|r| serde_json::to_value(r).ok());
                let rec = inventory::stock_in_in_tx(
                    &tx,
                    StockMovementInput {
                        item_id,
                        reason,
                        quantity_milli,
                        notes,
                        expected_version,
                    },
                )?;
                (
                    "inventory_items".into(),
                    rec.id.clone(),
                    before,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::StockOut {
                item_id,
                reason,
                quantity_milli,
                notes,
                expected_version,
            } => {
                let before = inventory::get_inventory_item(&tx, &item_id)
                    .ok()
                    .and_then(|r| serde_json::to_value(r).ok());
                let rec = inventory::stock_out_in_tx(
                    &tx,
                    StockMovementInput {
                        item_id,
                        reason,
                        quantity_milli,
                        notes,
                        expected_version,
                    },
                )?;
                (
                    "inventory_items".into(),
                    rec.id.clone(),
                    before,
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::ArchiveInventoryItem { item_id } => {
                inventory::archive_inventory_item(&tx, &item_id)?;
                (
                    "inventory_items".into(),
                    item_id,
                    Some(serde_json::json!({ "isArchived": false })),
                    serde_json::json!({ "isArchived": true }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateLabourStaff {
                name,
                role,
                salary_paise,
                phone,
            } => {
                let id = labour::create_labour_staff(
                    &tx,
                    CreateLabourInput {
                        name: name.clone(),
                        role: role.clone(),
                        salary_paise,
                        phone,
                    },
                )?;
                (
                    "labour_staff".into(),
                    id.clone(),
                    None,
                    serde_json::json!({ "id": id, "name": name, "role": role, "salaryPaise": salary_paise }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::UpdateLabourStaff {
                id,
                name,
                role,
                salary_paise,
                phone,
            } => {
                labour::update_labour_staff(
                    &tx,
                    UpdateLabourInput {
                        id: id.clone(),
                        name,
                        role,
                        salary_paise,
                        phone,
                    },
                )?;
                (
                    "labour_staff".into(),
                    id.clone(),
                    None,
                    serde_json::json!({ "id": id, "updated": true }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::ArchiveLabourStaff { labour_id } => {
                labour::archive_labour_staff(&tx, &labour_id)?;
                (
                    "labour_staff".into(),
                    labour_id,
                    Some(serde_json::json!({ "isActive": true })),
                    serde_json::json!({ "isActive": false }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::MarkAttendance { date, records } => {
                let count = records.len();
                labour::mark_attendance_in_tx(&tx, MarkAttendanceInput { date: date.clone(), records })?;
                (
                    "labour_attendance".into(),
                    date.clone(),
                    None,
                    serde_json::json!({ "date": date, "count": count }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::PayLabour {
                labour_id,
                amount_paise,
                notes,
                paid_at,
            } => {
                labour::pay_labour_in_tx(
                    &tx,
                    PayLabourInput {
                        labour_id: labour_id.clone(),
                        amount_paise,
                        notes,
                        paid_at,
                    },
                )?;
                (
                    "labour_payments".into(),
                    labour_id,
                    None,
                    serde_json::json!({ "amountPaise": amount_paise }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::UpdateAdvance {
                labour_id,
                month,
                amount_paise,
            } => {
                labour::update_advance_in_tx(
                    &tx,
                    UpdateAdvanceInput {
                        labour_id: labour_id.clone(),
                        month: month.clone(),
                        amount_paise,
                    },
                )?;
                (
                    "labour_advances".into(),
                    labour_id,
                    None,
                    serde_json::json!({ "month": month, "amountPaise": amount_paise }),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CreateVehicle {
                owner_name,
                vehicle_number,
            } => {
                let v = labour::create_vehicle(
                    &tx,
                    CreateVehicleInput {
                        owner_name,
                        vehicle_number,
                    },
                )?;
                (
                    "vehicles".into(),
                    v.id.clone(),
                    None,
                    serde_json::to_value(&v).unwrap_or(serde_json::Value::Null),
                    vec![],
                    None,
                )
            }
            ProposalOperation::CompensatingReversal {
                original_transaction_id,
                reason,
                date,
                idempotency_key,
            } => {
                let orig = ledger::get_transaction_by_id(&tx, &original_transaction_id)?;
                let idem = idempotency_key.unwrap_or_else(|| format!("rev_{}_{}", it.id, approval_id));
                let eng_res = engine::reverse_transaction_in_tx(
                    &tx,
                    &original_transaction_id,
                    &reason,
                    date,
                    &idem,
                )?;
                let rec = ledger::get_transaction_by_id(&tx, &eng_res.tx_id)?;
                (
                    "transactions".into(),
                    rec.id.clone(),
                    Some(serde_json::to_value(&orig).unwrap_or(serde_json::Value::Null)),
                    serde_json::to_value(&rec).unwrap_or(serde_json::Value::Null),
                    vec![],
                    Some(original_transaction_id),
                )
            }
        };

        tx.execute(
            "UPDATE proposal_items
             SET row_status = 'APPLIED', result_entity_id = ?1, result_json = ?2, updated_at = ?3
             WHERE id = ?4",
            params![affected_id, after_state.to_string(), now_str, it.id],
        )?;

        record_audit_event(
            &tx,
            Some(batch_id),
            Some(&it.id),
            Some(&approval_id),
            caller_source,
            "PROPOSAL_ITEM_APPLIED",
            Some(&it.operation_type),
            Some(&affected_type),
            Some(&affected_id),
            before_state.as_ref(),
            Some(&after_state),
            Some(&it.row_sha256),
            &att_refs,
            rev_of.as_deref(),
            "APPLIED",
            "Executed atomically after owner approval",
            Some(&approved_at),
            Some(&now_str),
        )?;

        created_entities.push(affected_id);
        applied_ids.push(it.id.clone());
    }

    let remaining_unapplied: i64 = tx.query_row(
        "SELECT COUNT(*) FROM proposal_items WHERE batch_id = ?1 AND row_status NOT IN ('APPLIED', 'REJECTED', 'SKIPPED')",
        [batch_id],
        |r| r.get(0),
    )?;
    let new_batch_status = if remaining_unapplied == 0 {
        "APPLIED"
    } else {
        "PARTIALLY_APPROVED"
    };
    tx.execute(
        "UPDATE proposal_batches SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![new_batch_status, now_str, batch_id],
    )?;

    let mismatches = customers::count_balance_mismatches(&tx)?;
    if mismatches != 0 {
        return Err(AppError::Internal(format!(
            "Financial balance reconciliation invariant failed ({} mismatches); rolling back atomically!",
            mismatches
        )));
    }

    tx.commit()?;

    let updated = get_proposal_batch(conn, batch_id)?;
    let receipt_items: Vec<ProposalItemRecord> = updated
        .items
        .into_iter()
        .filter(|it| applied_ids.iter().any(|aid| aid == &it.id))
        .collect();

    Ok(ProposalReceipt {
        batch_id: batch_id.to_string(),
        approval_id,
        db_instance_id,
        executed_at: now_str,
        applied_item_ids: applied_ids,
        created_entity_ids: created_entities,
        balance_mismatches: mismatches,
        status: new_batch_status.to_string(),
        items: receipt_items,
    })
}

pub fn list_ai_audit_events(
    conn: &Connection,
    batch_id: Option<&str>,
    page: Option<i64>,
    limit: Option<i64>,
) -> AppResult<PaginatedResponse<AiAuditEventRecord>> {
    let page = page.unwrap_or(1).max(1);
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals): (String, Vec<rusqlite::types::Value>) =
        if let Some(bid) = batch_id.map(str::trim).filter(|s| !s.is_empty()) {
            (
                "WHERE batch_id = ?1".into(),
                vec![rusqlite::types::Value::Text(bid.to_string())],
            )
        } else {
            (String::new(), Vec::new())
        };

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM ai_audit_events {where_sql}"),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut p = bind_vals;
    let l_idx = p.len() + 1;
    let o_idx = p.len() + 2;
    p.push(rusqlite::types::Value::Integer(limit));
    p.push(rusqlite::types::Value::Integer(offset));

    let sql = format!(
        "SELECT id, batch_id, proposal_item_id, approval_id, agent_source, event_type,
                operation_type, affected_entity_type, affected_entity_id,
                before_json, after_json, proposal_snapshot_sha256,
                attachment_refs_json, reversal_of_id, status, reason,
                approved_at, executed_at, created_at
         FROM ai_audit_events
         {where_sql}
         ORDER BY created_at DESC, id DESC
         LIMIT ?{l_idx} OFFSET ?{o_idx}"
    );

    let mut stmt = conn.prepare(&sql)?;
    let data = stmt
        .query_map(rusqlite::params_from_iter(p.iter()), |r| {
            let b_str: Option<String> = r.get(9)?;
            let a_str: Option<String> = r.get(10)?;
            let att_str: String = r.get(12)?;
            Ok(AiAuditEventRecord {
                id: r.get(0)?,
                batch_id: r.get(1)?,
                proposal_item_id: r.get(2)?,
                approval_id: r.get(3)?,
                agent_source: r.get(4)?,
                event_type: r.get(5)?,
                operation_type: r.get(6)?,
                affected_entity_type: r.get(7)?,
                affected_entity_id: r.get(8)?,
                before_json: b_str.and_then(|s| serde_json::from_str(&s).ok()),
                after_json: a_str.and_then(|s| serde_json::from_str(&s).ok()),
                proposal_snapshot_sha256: r.get(11)?,
                attachment_refs: serde_json::from_str(&att_str).unwrap_or_default(),
                reversal_of_id: r.get(13)?,
                status: r.get(14)?,
                reason: r.get(15)?,
                approved_at: r.get(16)?,
                executed_at: r.get(17)?,
                created_at: r.get(18)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let total_pages = if total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(PaginatedResponse {
        data,
        total,
        page,
        limit,
        total_pages,
    })
}

/// Generates machine-readable CLI & JSON proposal operation schema directly from Rust implementation constants.
pub fn generated_cli_schema_json() -> serde_json::Value {
    serde_json::json!({
        "schemaVersion": "1.4.0",
        "appVersion": "1.4.0",
        "databaseTargetSchemaVersion": crate::db::SCHEMA_VERSION,
        "permittedOperations": PERMITTED_OPERATION_TYPES,
        "prohibitedOperationPrefixes": PROHIBITED_OP_PREFIXES,
        "securityModel": {
            "readOnlyByDefault": true,
            "agentScopes": ["read", "propose"],
            "ownerApprovalRequiredInApp": true,
            "approvalBoundTo": [
                "boundContentSha256",
                "boundDbInstanceId",
                "boundPreconditions",
                "approvedByAccountId",
                "expiresAt",
                "singleUseApprovalId"
            ],
            "untrustedInputs": [
                "sourceDocument.extractedText",
                "sourceDocument.notes",
                "transaction.notes",
                "customer.address"
            ]
        },
        "cliCommands": {
            "meta": ["help", "capabilities --json", "schema --json", "status --json", "guide"],
            "auth": [
                "auth login --username <id> --password-stdin [--scope read|propose] [--agent-source <name>]",
                "auth status",
                "auth logout"
            ],
            "read": [
                "customers search [--name <q>] [--phone <p>] [--has-due] [--page <n>] [--limit <n>]",
                "customers get --id <CUSTOMER_ID>",
                "customers ledger --id <CUSTOMER_ID> [--page <n>] [--limit <n>]",
                "suppliers search [--name <q>] [--has-due] [--page <n>] [--limit <n>]",
                "products search [--name <q>] [--page <n>] [--limit <n>]",
                "stock movements [--item-id <ID>] [--page <n>] [--limit <n>]",
                "sales list [--customer-id <ID>] [--page <n>] [--limit <n>]",
                "purchases list [--supplier-id <ID>] [--page <n>] [--limit <n>]",
                "payments list [--customer-id <ID>] [--page <n>] [--limit <n>]",
                "expenses list [--category <CAT>] [--page <n>] [--limit <n>]",
                "profit summary [--timeframe 7d|30d|yearly|fy]",
                "accounts trial-balance",
                "accounts pnl",
                "accounts balance-sheet",
                "orders list [--status <STATUS>]",
                "production list [--status <STATUS>]",
                "health scan",
                "price-context --item-id <ID> [--customer-id <ID>]",
                "labour list [--search <q>] [--page <n>] [--limit <n>]",
                "vehicles list",
                "dashboard",
                "cost-analysis --item-id <ID> [--start YYYY-MM-DD --end YYYY-MM-DD]",
                "planning generate [--customer-id <ID>] [--product-id <ID>] [--no-min-stock]",
                "planning incoming list",
                "planning drafts list",
                "attachments inspect --file <PATH>",
                "audit list [--batch-id <ID>] [--page <n>] [--limit <n>]"
            ],
            "proposals": [
                "proposals create --file <BATCH_JSON>",
                "proposals list [--status <STATUS>] [--page <n>] [--limit <n>]",
                "proposals preview --id <PROPOSAL_ID>",
                "proposals status --id <PROPOSAL_ID>",
                "proposals apply --id <PROPOSAL_ID> [--approval-id <APPROVAL_ID>]",
                "proposals receipt --id <PROPOSAL_ID>"
            ]
        },
        "operationSchemas": {
            "create_customer": { "required": ["type", "name"], "optional": ["tempCustomerRef", "phone", "businessName", "gstNumber", "address", "partyRole"] },
            "update_customer": { "required": ["type", "id", "name"], "optional": ["phone", "businessName", "gstNumber", "address"] },
            "create_sale": { "required": ["type", "saleType", "items"], "oneOf": ["customerId", "tempCustomerRef"], "optional": ["transportationCostPaise", "paidAmountPaise", "paymentMethod", "date", "notes", "sourceAttachmentPath", "aiReportedTotalPaise", "idempotencyKey"] },
            "create_purchase": { "required": ["type", "items"], "oneOf": ["supplierId", "tempCustomerRef"], "optional": ["inwardFreightPaise", "paidAmountPaise", "paymentMethod", "date", "notes", "sourceAttachmentPath", "idempotencyKey"] },
            "create_sales_return": { "required": ["type", "originalTransactionId", "returnItems"], "optional": ["isDamaged", "date", "notes", "idempotencyKey"] },
            "create_purchase_return": { "required": ["type", "supplierId", "items"], "optional": ["originalPurchaseTxId", "date", "notes", "idempotencyKey"] },
            "create_expense": { "required": ["type", "expenseDate", "category", "description", "amountPaise", "paymentMethod"], "optional": ["vendorName", "notes"] },
            "create_order": { "required": ["type", "items"], "oneOf": ["customerId", "tempCustomerRef"], "optional": ["orderDate", "expectedDeliveryDate", "reserveStock", "advancePaidPaise", "advancePaymentMethod", "notes", "idempotencyKey"] },
            "create_production_batch": { "required": ["type", "finishedItemId", "plannedQtyMilli", "consumptions"], "optional": ["bomId", "batchDate", "mode", "goodQtyMilli", "labourCostPaise", "overheadCostPaise", "labourSource", "notes", "idempotencyKey"] },
            "create_payment": { "required": ["type", "paymentType", "paymentMethod", "amountPaise"], "oneOf": ["customerId", "tempCustomerRef"], "optional": ["date", "notes", "sourceAttachmentPath", "idempotencyKey"] },
            "attach_receipt": { "required": ["type", "transactionId", "sourceAttachmentPath"] },
            "create_inventory_item": { "required": ["type", "name", "sku", "unit"], "optional": ["category", "minimumStockMilli"] },
            "update_inventory_item": { "required": ["type", "id"], "optional": ["name", "category", "unit", "minimumStockMilli"] },
            "stock_in": { "required": ["type", "itemId", "reason", "quantityMilli"], "optional": ["notes", "expectedVersion"] },
            "stock_out": { "required": ["type", "itemId", "reason", "quantityMilli"], "optional": ["notes", "expectedVersion"] },
            "archive_inventory_item": { "required": ["type", "itemId"] },
            "create_labour_staff": { "required": ["type", "name", "role", "salaryPaise"], "optional": ["phone"] },
            "update_labour_staff": { "required": ["type", "id"], "optional": ["name", "role", "salaryPaise", "phone"] },
            "archive_labour_staff": { "required": ["type", "labourId"] },
            "mark_attendance": { "required": ["type", "date", "records"] },
            "pay_labour": { "required": ["type", "labourId", "amountPaise"], "optional": ["notes", "paidAt"] },
            "update_advance": { "required": ["type", "labourId", "month", "amountPaise"] },
            "create_vehicle": { "required": ["type", "ownerName", "vehicleNumber"] },
            "compensating_reversal": { "required": ["type", "originalTransactionId", "reason"], "optional": ["date", "idempotencyKey"] }
        }
    })
}
