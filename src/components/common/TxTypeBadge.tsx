import { txTypeVisuals } from "../../lib/ledgerDisplay";
import type { TransactionRecord } from "../../lib/ipc";

interface TxTypeBadgeProps {
  tx: Pick<TransactionRecord, "docKind" | "category" | "transactionType" | "isReversed">;
  labelOverride?: string;
}

export function TxTypeBadge({ tx, labelOverride }: TxTypeBadgeProps) {
  const vis = txTypeVisuals(tx);
  return (
    <span
      className={`inline-flex items-center gap-1.5 text-xs px-2.5 py-0.5 rounded-full border whitespace-nowrap ${vis.badgeClass}`}
    >
      <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${vis.dotClass}`} />
      <span>{labelOverride ?? vis.label}</span>
    </span>
  );
}
