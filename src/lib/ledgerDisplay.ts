import { formatMilli, formatRupees, todayIST, type TransactionRecord } from "./ipc";

export interface LedgerDisplayRow {
  key: string;
  txId: string;
  isFirstRowOfTx: boolean;
  isMultiItemTx: boolean;
  txDate: string;
  txTypeLabel: string;
  particulars: string;
  subDetails: string[];
  qtyDisplay: string;
  unitPriceDisplay: string;
  totalPaise: number;
  totalIsNegative: boolean;
  paymentMethod?: string | null;
  receiptAttachmentId?: string | null;
  isReversed: boolean;
  tx: TransactionRecord;
}

export type DatePresetKey =
  | "today"
  | "yesterday"
  | "this_week"
  | "this_month"
  | "this_fy"
  | "all"
  | "custom";

function addDaysIST(baseIso: string, deltaDays: number): string {
  const [y, m, d] = baseIso.split("-").map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d + deltaDays));
  return dt.toISOString().slice(0, 10);
}

export function resolveDatePreset(
  preset: DatePresetKey,
  fyStartMonth = 4
): { startDate: string; endDate: string } {
  const today = todayIST();
  const y = Number(today.slice(0, 4));
  const m = Number(today.slice(5, 7));

  switch (preset) {
    case "today":
      return { startDate: today, endDate: today };
    case "yesterday": {
      const yest = addDaysIST(today, -1);
      return { startDate: yest, endDate: yest };
    }
    case "this_week": {
      const [yy, mm, dd] = today.split("-").map(Number);
      const dayOfWeek = new Date(Date.UTC(yy, mm - 1, dd)).getUTCDay(); // 0 Sun..6 Sat
      const diffToMon = dayOfWeek === 0 ? -6 : 1 - dayOfWeek;
      return { startDate: addDaysIST(today, diffToMon), endDate: today };
    }
    case "this_month":
      return { startDate: `${today.slice(0, 7)}-01`, endDate: today };
    case "this_fy": {
      const fyYear = m >= fyStartMonth ? y : y - 1;
      return {
        startDate: `${fyYear}-${String(fyStartMonth).padStart(2, "0")}-01`,
        endDate: today,
      };
    }
    case "all":
    default:
      return { startDate: "", endDate: "" };
  }
}

export function friendlyTxTypeLabel(tx: TransactionRecord): string {
  switch (tx.docKind) {
    case "OPENING_RECEIVABLE":
    case "OPENING_PAYABLE":
      return "Opening Balance";
    case "ADJ_RECEIVABLE":
    case "ADJ_PAYABLE":
      return "Adjustment";
    case "REVERSAL":
      return "Reversal";
    default:
      if (tx.category === "SALE") {
        return tx.transactionType === "received" ? "Product Received" : "Product Sent";
      }
      if (tx.category === "PAYMENT") {
        return tx.transactionType === "received" ? "Payment Received" : "Payment Given";
      }
      return "Transaction";
  }
}

/**
 * Expand transactions into Customer Ledger table rows matching:
 * Date | Transaction Type | Particulars / Product | Qty | Unit Price | Total | Receipt
 * - Payment-only / Opening / Adjustment rows show "—" in Qty & Unit Price
 * - Multi-product sales show each item row with its own line total (no duplicate transaction totals)
 * - Charges (transport, discount, GST, inline paid, linked invoice) appear clearly in subDetails
 */
export function buildLedgerDisplayRows(
  transactions: TransactionRecord[],
  productFilterName?: string
): {
  rows: LedgerDisplayRow[];
  totals: {
    sentPaise: number;
    receivedPaise: number;
    paymentReceivedPaise: number;
    paymentGivenPaise: number;
    adjustmentsNetPaise: number;
  };
} {
  const rows: LedgerDisplayRow[] = [];
  let sentPaise = 0;
  let receivedPaise = 0;
  let paymentReceivedPaise = 0;
  let paymentGivenPaise = 0;
  let adjustmentsNetPaise = 0;

  const prodFilterLower = productFilterName?.trim().toLowerCase() || "";

  for (const tx of transactions) {
    const label = friendlyTxTypeLabel(tx);
    const items = tx.items ?? [];

    if (!tx.isReversed && tx.docKind !== "REVERSAL") {
      if (tx.category === "SALE" && tx.transactionType === "sent") {
        sentPaise += tx.amountPaise;
        paymentReceivedPaise += tx.paidAmountPaise;
      } else if (tx.category === "SALE" && tx.transactionType === "received") {
        receivedPaise += tx.amountPaise;
        paymentGivenPaise += tx.paidAmountPaise;
      } else if (tx.category === "PAYMENT" && tx.transactionType === "received") {
        paymentReceivedPaise += tx.amountPaise;
      } else if (tx.category === "PAYMENT" && (tx.transactionType === "paid" || tx.transactionType === "sent")) {
        paymentGivenPaise += tx.amountPaise;
      } else if (tx.docKind === "ADJ_RECEIVABLE") {
        adjustmentsNetPaise += tx.amountPaise;
      } else if (tx.docKind === "ADJ_PAYABLE") {
        adjustmentsNetPaise -= tx.amountPaise;
      }
    }

    const commonDetails: string[] = [];
    if (tx.transportationCostPaise > 0) {
      commonDetails.push(`Transport: ${formatRupees(tx.transportationCostPaise)}`);
    }
    if (tx.discountPaise > 0) {
      commonDetails.push(`Discount: -${formatRupees(tx.discountPaise)}`);
    }
    const taxTotal = (tx.cgstPaise || 0) + (tx.sgstPaise || 0) + (tx.igstPaise || 0);
    if (taxTotal > 0) {
      commonDetails.push(`GST: ${formatRupees(taxTotal)}`);
    }
    if (tx.paidAmountPaise > 0 && tx.category === "SALE") {
      commonDetails.push(
        `Paid at time (${(tx.paymentMethod || "cash").toUpperCase()}): ${formatRupees(tx.paidAmountPaise)}`
      );
    }
    if (tx.linkedInvoiceNumber) {
      commonDetails.push(`Invoice: ${tx.linkedInvoiceNumber}`);
    }
    if (tx.referenceNo?.trim()) {
      commonDetails.push(`Ref: ${tx.referenceNo.trim()}`);
    }
    if (tx.notes?.trim()) {
      commonDetails.push(tx.notes.trim());
    }

    if (items.length === 0) {
      const methodLabel = tx.paymentMethod ? tx.paymentMethod.toUpperCase() : "";
      let particulars = methodLabel || tx.notes?.trim() || label;
      if (tx.docKind === "OPENING_RECEIVABLE") particulars = "Opening receivable balance";
      if (tx.docKind === "OPENING_PAYABLE") particulars = "Opening payable balance";

      rows.push({
        key: `${tx.id}-0`,
        txId: tx.id,
        isFirstRowOfTx: true,
        isMultiItemTx: false,
        txDate: tx.txDate,
        txTypeLabel: label,
        particulars,
        subDetails: tx.docKind.startsWith("OPENING")
          ? commonDetails
          : methodLabel && commonDetails.length > 0
          ? commonDetails
          : tx.notes?.trim() && particulars !== tx.notes.trim()
          ? [tx.notes.trim()]
          : commonDetails.filter((d) => d !== particulars),
        qtyDisplay: "—",
        unitPriceDisplay: "—",
        totalPaise: tx.amountPaise,
        totalIsNegative:
          tx.docKind === "OPENING_PAYABLE" ||
          tx.docKind === "ADJ_PAYABLE" ||
          (tx.category === "PAYMENT" && tx.transactionType === "received") ||
          (tx.category === "SALE" && tx.transactionType === "received"),
        paymentMethod: tx.paymentMethod,
        receiptAttachmentId: tx.receiptAttachmentId,
        isReversed: tx.isReversed,
        tx,
      });
      continue;
    }

    const visibleItems = prodFilterLower
      ? items.filter((it) => it.name.toLowerCase() === prodFilterLower)
      : items;
    const renderItems = visibleItems.length > 0 ? visibleItems : items;
    const isSingle = items.length === 1;

    renderItems.forEach((it, idx) => {
      const gross = Math.floor((it.qtyMilli * it.pricePaise + 500) / 1000);
      const lineNet = Math.max(0, gross - (it.discountPaise || 0));
      const rowTotal = isSingle ? tx.amountPaise : lineNet;

      const subDetails: string[] = [];
      if (it.discountPaise > 0) {
        subDetails.push(`Line disc: -${formatRupees(it.discountPaise)}`);
      }
      if (idx === renderItems.length - 1) {
        if (!isSingle && (tx.transportationCostPaise > 0 || tx.discountPaise > 0 || taxTotal > 0)) {
          subDetails.push(
            `Bill Total: ${formatRupees(tx.amountPaise)}${
              commonDetails.length ? ` (${commonDetails.join(" • ")})` : ""
            }`
          );
        } else {
          subDetails.push(...commonDetails);
        }
      }

      rows.push({
        key: `${tx.id}-${idx}`,
        txId: tx.id,
        isFirstRowOfTx: idx === 0,
        isMultiItemTx: !isSingle,
        txDate: tx.txDate,
        txTypeLabel: label,
        particulars: it.name,
        subDetails,
        qtyDisplay: `${formatMilli(it.qtyMilli)}${it.unit ? ` ${it.unit}` : ""}`,
        unitPriceDisplay: formatRupees(it.pricePaise),
        totalPaise: rowTotal,
        totalIsNegative: tx.transactionType === "received",
        paymentMethod: tx.paymentMethod,
        receiptAttachmentId: tx.receiptAttachmentId,
        isReversed: tx.isReversed,
        tx,
      });
    });
  }

  return {
    rows,
    totals: {
      sentPaise,
      receivedPaise,
      paymentReceivedPaise,
      paymentGivenPaise,
      adjustmentsNetPaise,
    },
  };
}
