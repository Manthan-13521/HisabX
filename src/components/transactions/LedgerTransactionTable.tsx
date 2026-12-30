import { Fragment, useMemo } from "react";
import { ArrowUpDown, Eye, Loader2, Pencil, RotateCcw, Upload } from "lucide-react";
import {
  calcLineAmountPaise,
  formatDateDDMMYYYY,
  formatRupees,
  formatTime12hIST,
  type TransactionRecord,
} from "../../lib/ipc";
import { buildLedgerDisplayRows, type LedgerDisplayRow } from "../../lib/ledgerDisplay";
import { TxTypeBadge } from "../common/TxTypeBadge";

export interface EntryRowMeta {
  entrySeq: number;
  entryDateIst: string;
  enteredAt: string;
  canEdit: boolean;
  editDisabledReason?: string | null;
}

interface LedgerTransactionTableProps {
  transactions: TransactionRecord[];
  loading?: boolean;
  loadingLabel?: string;
  emptyMessage?: string;
  ariaLabel?: string;
  showEntryColumns?: boolean;
  entryMetaByTxId?: Record<string, EntryRowMeta>;
  weekGroupByDay?: boolean;
  sortBy?: "date" | "amount" | "type";
  sortDir?: "desc" | "asc";
  onToggleSort?: (col: "date" | "amount" | "type") => void;
  onToggleEntrySort?: () => void;
  onCustomerClick?: (customerId: string) => void;
  uploadingTxId?: string | null;
  onViewReceipt: (attachmentId: string) => void;
  onUploadReceipt: (txId: string, file: File) => void;
  onEditTx?: (tx: TransactionRecord) => void;
  onReverseTx?: (txId: string) => void;
}

function formatDaySectionHeading(dateIst: string): string {
  const formatted = formatDateDDMMYYYY(dateIst);
  const dt = new Date(`${dateIst}T12:00:00+05:30`);
  if (Number.isNaN(dt.getTime())) return formatted;
  const weekday = new Intl.DateTimeFormat("en-US", {
    timeZone: "Asia/Kolkata",
    weekday: "long",
  }).format(dt);
  return `${formatted} — ${weekday}`;
}

export function LedgerTransactionTable({
  transactions,
  loading = false,
  loadingLabel = "Loading ledger...",
  emptyMessage = "No ledger entries matched the current filters.",
  ariaLabel = "Customer account ledger",
  showEntryColumns = false,
  entryMetaByTxId,
  weekGroupByDay = false,
  sortBy,
  sortDir,
  onToggleSort,
  onToggleEntrySort,
  onCustomerClick,
  uploadingTxId,
  onViewReceipt,
  onUploadReceipt,
  onEditTx,
  onReverseTx,
}: LedgerTransactionTableProps) {
  const { rows: ledgerRows } = useMemo(
    () => buildLedgerDisplayRows(transactions),
    [transactions]
  );

  const ledgerGroups = useMemo(() => {
    const groups: Array<{
      txId: string;
      isMultiItem: boolean;
      rows: LedgerDisplayRow[];
    }> = [];
    for (const row of ledgerRows) {
      const last = groups[groups.length - 1];
      if (last && last.txId === row.txId) {
        last.rows.push(row);
      } else {
        groups.push({
          txId: row.txId,
          isMultiItem: row.isMultiItemTx,
          rows: [row],
        });
      }
    }
    return groups;
  }, [ledgerRows]);

  const colCount = showEntryColumns ? 10 : 8;
  const colDivider = "border-r border-slate-300 dark:border-slate-700/80";

  const renderReceiptActions = (row: LedgerDisplayRow) => {
    const meta = entryMetaByTxId?.[row.txId];
    const tx = row.tx;
    const baseCanEdit =
      !row.isReversed &&
      tx.docKind !== "REVERSAL" &&
      (tx.category === "SALE" || tx.category === "PAYMENT") &&
      !tx.linkedInvoiceNumber;
    const canEdit = meta ? meta.canEdit : baseCanEdit;
    const editTitle =
      meta?.editDisabledReason ||
      (tx.linkedInvoiceNumber
        ? `Linked to statutory invoice ${tx.linkedInvoiceNumber}`
        : !baseCanEdit
        ? "This transaction cannot be edited directly"
        : "Edit transaction");

    return (
      <div className="inline-flex items-center justify-end gap-1">
        {row.receiptAttachmentId ? (
          <button
            type="button"
            onClick={() => onViewReceipt(row.receiptAttachmentId!)}
            title="View Receipt"
            aria-label="View Receipt"
            className="inline-flex items-center justify-center p-1.5 rounded-lg bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/20 transition-colors"
          >
            <Eye className="w-3.5 h-3.5" />
          </button>
        ) : (
          <label
            title={uploadingTxId === row.txId ? "Uploading Receipt..." : "Upload Receipt"}
            aria-label={uploadingTxId === row.txId ? "Uploading Receipt..." : "Upload Receipt"}
            className="inline-flex items-center justify-center p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover cursor-pointer transition-colors"
          >
            {uploadingTxId === row.txId ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-foreground" />
            ) : (
              <Upload className="w-3.5 h-3.5" />
            )}
            <input
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif,application/pdf"
              className="hidden"
              disabled={uploadingTxId === row.txId}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void onUploadReceipt(row.txId, f);
                e.target.value = "";
              }}
            />
          </label>
        )}
        {onEditTx && (
          <button
            type="button"
            disabled={!canEdit}
            onClick={() => {
              if (canEdit) onEditTx(tx);
            }}
            title={editTitle}
            aria-label={canEdit ? "Edit transaction" : editTitle}
            className={`inline-flex items-center justify-center p-1.5 rounded-lg transition-colors ${
              canEdit
                ? "text-muted hover:text-brand hover:bg-brand/10"
                : "text-muted/35 cursor-not-allowed"
            }`}
          >
            <Pencil className="w-3.5 h-3.5" />
          </button>
        )}
        {onReverseTx &&
          !row.isReversed &&
          tx.docKind !== "OPENING_RECEIVABLE" &&
          tx.docKind !== "OPENING_PAYABLE" && (
            <button
              type="button"
              onClick={() => onReverseTx(row.txId)}
              title="Reverse transaction"
              aria-label="Reverse transaction"
              className="inline-flex items-center justify-center p-1.5 rounded-lg text-muted hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
            >
              <RotateCcw className="w-3.5 h-3.5" />
            </button>
          )}
      </div>
    );
  };

  const renderEntryAddedCell = (
    txId: string,
    rowSpan: number | undefined,
    extraClass: string
  ) => {
    const meta = entryMetaByTxId?.[txId];
    const dateText = meta ? formatDateDDMMYYYY(meta.entryDateIst) : "—";
    const timeText = meta ? formatTime12hIST(meta.enteredAt) : "";
    return (
      <td
        rowSpan={rowSpan}
        className={`px-3 py-1.5 text-xs whitespace-nowrap align-top ${colDivider} ${extraClass}`}
      >
        <div className="font-medium text-foreground tabular-nums">{dateText}</div>
        {timeText && <div className="text-[11px] text-muted tabular-nums">{timeText}</div>}
      </td>
    );
  };

  const renderCustomerCell = (
    tx: TransactionRecord,
    rowSpan: number | undefined,
    extraClass: string
  ) => (
    <td
      rowSpan={rowSpan}
      className={`px-3 py-1.5 text-xs font-medium align-top ${colDivider} ${extraClass}`}
    >
      {onCustomerClick ? (
        <button
          type="button"
          onClick={() => onCustomerClick(tx.customerId)}
          className="text-left font-semibold text-foreground hover:text-brand hover:underline transition-colors max-w-[160px] truncate block"
          title={`Open ${tx.customerName} ledger`}
        >
          {tx.customerName}
        </button>
      ) : (
        <span className="text-foreground font-semibold">{tx.customerName}</span>
      )}
    </td>
  );

  // Track day headings when Week mode groups rows by entryDateIst
  let lastDayHeading: string | null = null;
  let dayGroupCounts: Record<string, number> | undefined;
  if (weekGroupByDay && entryMetaByTxId) {
    dayGroupCounts = {};
    for (const g of ledgerGroups) {
      const d = entryMetaByTxId[g.txId]?.entryDateIst;
      if (d) dayGroupCounts[d] = (dayGroupCounts[d] || 0) + 1;
    }
  }

  return (
    <div className="bg-surface border border-slate-400 dark:border-slate-700 rounded-xl overflow-hidden">
      <div tabIndex={0} role="region" aria-label={ariaLabel} className="table-wrapper">
        <table className="w-full text-sm text-left border-collapse">
          <thead className="bg-slate-100 dark:bg-slate-900/90 text-[11px] text-muted uppercase tracking-wide border-b-2 border-slate-700/80 dark:border-slate-500/80">
            <tr>
              {showEntryColumns && (
                <th className={`px-3 py-2 font-semibold whitespace-nowrap ${colDivider}`}>
                  {onToggleEntrySort ? (
                    <button
                      type="button"
                      onClick={onToggleEntrySort}
                      className="inline-flex items-center gap-1 hover:text-foreground"
                      title={sortDir === "asc" ? "Oldest first (click to switch)" : "Newest first (click to switch)"}
                    >
                      Entry Added <ArrowUpDown className="w-3 h-3" />
                    </button>
                  ) : (
                    "Entry Added"
                  )}
                </th>
              )}
              <th className={`px-3 py-2 font-semibold whitespace-nowrap ${colDivider}`}>
                {onToggleSort && sortBy ? (
                  <button
                    type="button"
                    onClick={() => onToggleSort("date")}
                    className="inline-flex items-center gap-1 hover:text-foreground"
                  >
                    Date <ArrowUpDown className="w-3 h-3" />
                  </button>
                ) : (
                  "Date"
                )}
              </th>
              {showEntryColumns && (
                <th className={`px-3 py-2 font-semibold whitespace-nowrap ${colDivider}`}>
                  Customer / Supplier
                </th>
              )}
              <th className={`px-3 py-2 font-semibold whitespace-nowrap ${colDivider}`}>
                {onToggleSort && sortBy ? (
                  <button
                    type="button"
                    onClick={() => onToggleSort("type")}
                    className="inline-flex items-center gap-1 hover:text-foreground"
                  >
                    Transaction Type <ArrowUpDown className="w-3 h-3" />
                  </button>
                ) : (
                  "Transaction Type"
                )}
              </th>
              <th className={`px-3 py-2 font-semibold ${colDivider}`}>
                Particulars / Product
              </th>
              <th className={`px-3 py-2 font-semibold text-right whitespace-nowrap ${colDivider}`}>
                Qty
              </th>
              <th className={`px-3 py-2 font-semibold text-right whitespace-nowrap ${colDivider}`}>
                Unit Price
              </th>
              <th className={`px-3 py-2 font-semibold text-right whitespace-nowrap ${colDivider}`}>
                Subtotal
              </th>
              <th className={`px-3 py-2 font-semibold text-right whitespace-nowrap ${colDivider}`}>
                {onToggleSort && sortBy ? (
                  <button
                    type="button"
                    onClick={() => onToggleSort("amount")}
                    className="inline-flex items-center gap-1 hover:text-foreground ml-auto"
                  >
                    Total <ArrowUpDown className="w-3 h-3" />
                  </button>
                ) : (
                  "Total"
                )}
              </th>
              <th className="px-3 py-2 font-semibold text-right whitespace-nowrap">Receipt</th>
            </tr>
          </thead>

          {loading ? (
            <tbody>
              <tr>
                <td colSpan={colCount} className="px-4 py-10 text-center text-muted">
                  <Loader2 className="w-4 h-4 animate-spin inline mr-2 text-brand" />
                  {loadingLabel}
                </td>
              </tr>
            </tbody>
          ) : ledgerRows.length === 0 ? (
            <tbody>
              <tr>
                <td colSpan={colCount} className="px-4 py-10 text-center text-muted">
                  {emptyMessage}
                </td>
              </tr>
            </tbody>
          ) : (
            ledgerGroups.map((group, groupIdx) => {
              const entryDateIst = entryMetaByTxId?.[group.txId]?.entryDateIst;
              const showDayBanner =
                weekGroupByDay && entryDateIst && entryDateIst !== lastDayHeading;
              if (weekGroupByDay && entryDateIst) {
                lastDayHeading = entryDateIst;
              }

              const isAlt = groupIdx % 2 === 1;
              const rowTone = isAlt ? "bg-slate-50/70 dark:bg-slate-900/40" : "bg-surface";
              const isLastGroup = groupIdx === ledgerGroups.length - 1;
              const txSeparatorBorder = isLastGroup
                ? ""
                : "border-b-2 border-b-slate-700/80 dark:border-b-slate-500/80";

              const dayBannerNode = showDayBanner ? (
                <tbody key={`day-hdr-${entryDateIst}`}>
                  <tr className="bg-slate-200/80 dark:bg-slate-800/90 border-t-2 border-b-2 border-t-slate-700/80 border-b-slate-700/80 dark:border-t-slate-500/80 dark:border-b-slate-500/80">
                    <td colSpan={colCount} className="px-3 py-1.5">
                      <div className="flex items-center justify-between text-xs font-semibold text-slate-900 dark:text-slate-100">
                        <span>{formatDaySectionHeading(entryDateIst!)}</span>
                        <span className="text-[11px] font-medium text-muted">
                          {dayGroupCounts?.[entryDateIst!] || 0}{" "}
                          {(dayGroupCounts?.[entryDateIst!] || 0) === 1 ? "entry" : "entries"}
                        </span>
                      </div>
                    </td>
                  </tr>
                </tbody>
              ) : null;

              if (!group.isMultiItem) {
                const row = group.rows[0];
                const tx = row.tx;
                const items = tx.items ?? [];
                const isSingleProduct = items.length === 1;
                const taxTotal = (tx.cgstPaise || 0) + (tx.sgstPaise || 0) + (tx.igstPaise || 0);

                let singleSubtotalDisplay = "—";
                const subtotalCharges: string[] = [];
                let nonChargeMeta: string[] = [];

                if (isSingleProduct) {
                  const it = items[0];
                  const gross = calcLineAmountPaise(it.qtyMilli, it.pricePaise);
                  const storedSub =
                    tx.subtotalPaise > 0 || taxTotal > 0 || tx.transportationCostPaise > 0
                      ? tx.subtotalPaise
                      : Math.max(0, gross - (it.discountPaise || 0));
                  // Entry lists the full discount separately below the gross subtotal.
                  singleSubtotalDisplay = formatRupees(showEntryColumns ? gross : storedSub);

                  if (taxTotal > 0) subtotalCharges.push(`GST ${formatRupees(taxTotal)}`);
                  if (tx.transportationCostPaise > 0) {
                    subtotalCharges.push(`Transport ${formatRupees(tx.transportationCostPaise)}`);
                  }
                  if (tx.discountPaise > 0) {
                    subtotalCharges.push(`Discount -${formatRupees(tx.discountPaise)}`);
                  }
                  if (it.discountPaise > 0) {
                    nonChargeMeta.push(`Line disc: -${formatRupees(it.discountPaise)}`);
                  }
                  if (tx.paidAmountPaise > 0 && tx.category === "SALE") {
                    nonChargeMeta.push(
                      `Paid (${(tx.paymentMethod || "cash").toUpperCase()}): ${formatRupees(tx.paidAmountPaise)}`
                    );
                  }
                  if (tx.linkedInvoiceNumber) nonChargeMeta.push(`Invoice: ${tx.linkedInvoiceNumber}`);
                  if (tx.referenceNo?.trim()) nonChargeMeta.push(`Ref: ${tx.referenceNo.trim()}`);
                  if (tx.notes?.trim()) nonChargeMeta.push(tx.notes.trim());
                } else {
                  nonChargeMeta = row.subDetails;
                }

                return (
                  <Fragment key={group.txId}>
                    {dayBannerNode}
                    <tbody>
                      <tr className={`${rowTone} hover:bg-surface-hover/50 align-top ${txSeparatorBorder}`}>
                        {showEntryColumns && renderEntryAddedCell(group.txId, undefined, "")}
                        <td className={`px-3 py-1.5 text-xs text-muted whitespace-nowrap ${colDivider}`}>
                          {formatDateDDMMYYYY(row.txDate)}
                        </td>
                        {showEntryColumns && renderCustomerCell(tx, undefined, "")}
                        <td className={`px-3 py-1.5 whitespace-nowrap ${colDivider}`}>
                          <TxTypeBadge tx={tx} labelOverride={row.txTypeLabel} />
                        </td>
                        <td className={`px-3 py-1.5 ${colDivider}`}>
                          <div className="text-sm font-semibold text-foreground">{row.particulars}</div>
                          {nonChargeMeta.length > 0 && (
                            <div className="text-[11px] text-muted mt-0.5 leading-snug">
                              {nonChargeMeta.join(" · ")}
                            </div>
                          )}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.qtyDisplay}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.unitPriceDisplay}
                        </td>
                        <td className={`px-3 py-1.5 text-xs text-right tabular-nums whitespace-nowrap ${colDivider}`}>
                          <div className="font-medium text-foreground">{singleSubtotalDisplay}</div>
                          {subtotalCharges.map((line, i) => (
                            <div key={i} className="text-[11px] text-muted leading-tight">
                              {line}
                            </div>
                          ))}
                        </td>
                        <td className={`px-3 py-1.5 text-sm text-right tabular-nums font-bold text-slate-950 dark:text-white whitespace-nowrap ${colDivider}`}>
                          {formatRupees(row.totalPaise)}
                        </td>
                        <td className="px-3 py-1.5 text-right whitespace-nowrap">
                          {renderReceiptActions(row)}
                        </td>
                      </tr>
                    </tbody>
                  </Fragment>
                );
              }

              const firstRow = group.rows[0];
              const tx = firstRow.tx;
              const taxTotal = (tx.cgstPaise || 0) + (tx.sgstPaise || 0) + (tx.igstPaise || 0);
              const chargeRows: Array<{ key: string; label: string; amountText: string }> = [];
              if (tx.transportationCostPaise > 0) {
                chargeRows.push({
                  key: `${group.txId}-transport`,
                  label: "Transport",
                  amountText: formatRupees(tx.transportationCostPaise),
                });
              }
              if (tx.discountPaise > 0) {
                chargeRows.push({
                  key: `${group.txId}-discount`,
                  label: "Discount",
                  amountText: `-${formatRupees(tx.discountPaise)}`,
                });
              }
              if (taxTotal > 0) {
                chargeRows.push({
                  key: `${group.txId}-gst`,
                  label: "GST",
                  amountText: formatRupees(taxTotal),
                });
              }

              const summaryMeta: string[] = [];
              if (tx.paidAmountPaise > 0 && tx.category === "SALE") {
                summaryMeta.push(
                  `Paid (${(tx.paymentMethod || "cash").toUpperCase()}): ${formatRupees(tx.paidAmountPaise)}`
                );
              }
              if (tx.linkedInvoiceNumber) summaryMeta.push(`Invoice: ${tx.linkedInvoiceNumber}`);
              if (tx.referenceNo?.trim()) summaryMeta.push(`Ref: ${tx.referenceNo.trim()}`);
              if (tx.notes?.trim()) summaryMeta.push(tx.notes.trim());

              const blockRowSpan = group.rows.length + chargeRows.length + 1;
              const blockBorderLeft = "border-l-2 border-l-slate-900 dark:border-l-slate-200";
              const innerItemDivider = "border-t border-slate-200 dark:border-slate-800";

              return (
                <Fragment key={group.txId}>
                  {dayBannerNode}
                  <tbody className={rowTone}>
                    {group.rows.map((row, itemIdx) => (
                      <tr
                        key={row.key}
                        className={`hover:bg-surface-hover/40 align-top transition-colors ${
                          itemIdx > 0 ? innerItemDivider : ""
                        }`}
                      >
                        {itemIdx === 0 && showEntryColumns &&
                          renderEntryAddedCell(
                            group.txId,
                            blockRowSpan,
                            `${blockBorderLeft} ${txSeparatorBorder}`
                          )}
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 text-xs text-muted whitespace-nowrap align-top ${colDivider} ${
                              showEntryColumns ? "" : blockBorderLeft
                            } ${txSeparatorBorder}`}
                          >
                            {formatDateDDMMYYYY(row.txDate)}
                          </td>
                        )}
                        {itemIdx === 0 && showEntryColumns &&
                          renderCustomerCell(tx, blockRowSpan, txSeparatorBorder)}
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 whitespace-nowrap align-top ${colDivider} ${txSeparatorBorder}`}
                          >
                            <TxTypeBadge tx={tx} labelOverride={row.txTypeLabel} />
                          </td>
                        )}
                        <td className={`px-3 py-1 ${colDivider}`}>
                          <div className="text-[13.5px] font-semibold text-foreground">{row.particulars}</div>
                          {row.subDetails.length > 0 && (
                            <div className="text-[11px] text-muted mt-0.5 leading-snug">
                              {row.subDetails.join(" · ")}
                            </div>
                          )}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.qtyDisplay}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-foreground whitespace-nowrap ${colDivider}`}>
                          {row.unitPriceDisplay}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right tabular-nums font-medium text-foreground whitespace-nowrap ${colDivider}`}>
                          {formatRupees(showEntryColumns
                            ? calcLineAmountPaise(tx.items[itemIdx].qtyMilli, tx.items[itemIdx].pricePaise)
                            : row.totalPaise)}
                        </td>
                        <td className={`px-3 py-1 text-xs text-right whitespace-nowrap ${colDivider}`} />
                        {itemIdx === 0 && (
                          <td
                            rowSpan={blockRowSpan}
                            className={`px-3 py-1.5 text-right whitespace-nowrap align-top ${txSeparatorBorder}`}
                          >
                            {renderReceiptActions(row)}
                          </td>
                        )}
                      </tr>
                    ))}
                    {chargeRows.map((ch) => (
                      <tr key={ch.key} className={innerItemDivider}>
                        <td className={`px-3 py-1 text-xs text-muted ${colDivider}`}>{ch.label}</td>
                        <td className={`px-3 py-1 ${colDivider}`} />
                        <td className={`px-3 py-1 ${colDivider}`} />
                        <td className={`px-3 py-1 text-xs text-right tabular-nums text-muted whitespace-nowrap ${colDivider}`}>
                          {ch.amountText}
                        </td>
                        <td className={`px-3 py-1 ${colDivider}`} />
                      </tr>
                    ))}
                    <tr className={`bg-slate-100/90 dark:bg-slate-800/70 border-t border-slate-300 dark:border-slate-700 ${txSeparatorBorder}`}>
                      <td className={`px-3 py-1.5 ${colDivider}`}>
                        <span className="text-xs font-bold uppercase tracking-wide text-slate-900 dark:text-slate-100">
                          Bill Total
                        </span>
                        {summaryMeta.length > 0 && (
                          <span className="ml-2 text-[11px] text-muted">{summaryMeta.join(" · ")}</span>
                        )}
                      </td>
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 ${colDivider}`} />
                      <td className={`px-3 py-1.5 text-sm text-right tabular-nums font-bold text-slate-950 dark:text-white whitespace-nowrap ${colDivider}`}>
                        {formatRupees(tx.amountPaise)}
                      </td>
                    </tr>
                  </tbody>
                </Fragment>
              );
            })
          )}
        </table>
      </div>
    </div>
  );
}
