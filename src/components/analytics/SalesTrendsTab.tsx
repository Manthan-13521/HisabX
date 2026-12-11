import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Loader2, TrendingUp } from "lucide-react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  LabelList,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import {
  formatCompactINR,
  formatRupees,
  ipc,
  type SalesTrendBucket,
  type SalesTrendGranularity,
} from "../../lib/ipc";

const GRANULARITIES: { id: SalesTrendGranularity; label: string }[] = [
  { id: "daily", label: "Daily" },
  { id: "weekly", label: "Weekly" },
  { id: "monthly", label: "Monthly" },
  { id: "yearly", label: "Yearly" },
];

interface TooltipPayloadItem {
  payload?: SalesTrendBucket;
}

function SalesTrendTooltip({
  active,
  payload,
}: {
  active?: boolean;
  payload?: TooltipPayloadItem[];
}) {
  const bucket = active ? payload?.[0]?.payload : undefined;
  if (!bucket) return null;

  return (
    <div className="rounded-xl bg-surface border border-border px-3.5 py-2.5 shadow-lg text-xs space-y-1 min-w-[180px]">
      <div className="font-semibold text-foreground">{bucket.rangeLabel}</div>
      <div className="flex items-center justify-between gap-4 pt-0.5">
        <span className="text-muted">Net Sales</span>
        <span
          className={`font-bold tabular-nums ${
            bucket.netSalesPaise < 0 ? "text-rose-500" : "text-foreground"
          }`}
        >
          {formatRupees(bucket.netSalesPaise)}
        </span>
      </div>
      {bucket.salesReturnsPaise > 0 && (
        <>
          <div className="flex items-center justify-between gap-4 text-[11px]">
            <span className="text-muted">Gross Sales</span>
            <span className="tabular-nums text-foreground">
              {formatRupees(bucket.grossSalesPaise)}
            </span>
          </div>
          <div className="flex items-center justify-between gap-4 text-[11px]">
            <span className="text-muted">Sales Returns</span>
            <span className="tabular-nums text-rose-500">
              -{formatRupees(bucket.salesReturnsPaise)}
            </span>
          </div>
        </>
      )}
      <div className="text-[11px] text-muted pt-0.5 border-t border-border-subtle">
        {bucket.salesCount} sale{bucket.salesCount === 1 ? "" : "s"}
        {bucket.returnsCount > 0
          ? ` · ${bucket.returnsCount} return${bucket.returnsCount === 1 ? "" : "s"}`
          : ""}
      </div>
    </div>
  );
}

interface BarValueLabelProps {
  x?: number | string;
  y?: number | string;
  width?: number | string;
  height?: number | string;
  value?: number | string | boolean | null;
}

function renderBarCompactLabel(props: BarValueLabelProps) {
  const raw = Number(props.value ?? 0);
  if (!Number.isFinite(raw) || raw === 0) return null;
  const x = Number(props.x ?? 0);
  const y = Number(props.y ?? 0);
  const w = Number(props.width ?? 0);
  const h = Number(props.height ?? 0);
  const labelY = raw >= 0 ? y - 6 : y + Math.abs(h) + 12;
  return (
    <text
      x={x + w / 2}
      y={labelY}
      textAnchor="middle"
      fontSize={11}
      fontWeight={500}
      fill="var(--muted)"
    >
      {formatCompactINR(raw)}
    </text>
  );
}

export function SalesTrendsTab() {
  const [granularity, setGranularity] = useState<SalesTrendGranularity>("daily");

  const { data, isLoading, isError, error } = useQuery({
    queryKey: ["sales-trends", granularity],
    queryFn: () => ipc.getSalesTrends(granularity),
    staleTime: 30_000,
  });

  const hasNegative = data?.buckets.some((b) => b.netSalesPaise < 0) ?? false;
  const allZero = data ? data.buckets.every((b) => b.netSalesPaise === 0) : false;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div
          role="group"
          aria-label="Sales trend timeframe"
          className="inline-flex items-center gap-1 p-1 rounded-xl bg-surface border border-border"
        >
          {GRANULARITIES.map((g) => {
            const active = granularity === g.id;
            return (
              <button
                key={g.id}
                type="button"
                aria-pressed={active}
                onClick={() => setGranularity(g.id)}
                className={`px-3.5 py-1.5 rounded-lg text-xs font-medium transition-colors ${
                  active
                    ? "bg-brand text-white shadow-sm"
                    : "text-muted hover:text-foreground hover:bg-surface-hover/60"
                }`}
              >
                {g.label}
              </button>
            );
          })}
        </div>

        {data && (
          <div className="flex items-center gap-2 text-xs text-muted">
            <TrendingUp className="w-3.5 h-3.5 text-brand" />
            <span>Net sales excl. GST &amp; freight</span>
          </div>
        )}
      </div>

      {isLoading ? (
        <div className="p-12 rounded-2xl bg-surface border border-border flex items-center justify-center gap-2 text-sm text-muted">
          <Loader2 className="w-4 h-4 animate-spin text-brand" /> Loading sales trends...
        </div>
      ) : isError || !data ? (
        <div className="p-6 rounded-2xl bg-surface border border-rose-500/30 text-sm text-rose-500">
          Failed to load sales trends: {error instanceof Error ? error.message : "Unknown error"}
        </div>
      ) : (
        <div className="p-5 rounded-2xl bg-surface border border-border space-y-5">
          <div className="flex flex-wrap items-end justify-between gap-4">
            <div>
              <div className="text-xs text-muted font-medium">
                Total sales · {data.periodLabel}
              </div>
              <div
                title={`Exact net sales: ${formatRupees(data.totalNetSalesPaise)}`}
                aria-label={`Total sales ${data.periodLabel}: ${formatCompactINR(data.totalNetSalesPaise)} (Exact: ${formatRupees(data.totalNetSalesPaise)})`}
                className={`text-3xl font-bold tracking-tight tabular-nums mt-1 cursor-default inline-block ${
                  data.totalNetSalesPaise < 0 ? "text-rose-500" : "text-foreground"
                }`}
              >
                {formatCompactINR(data.totalNetSalesPaise)}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-4 text-xs text-muted">
              {data.totalReturnsPaise > 0 && (
                <span>
                  Gross:{" "}
                  <strong className="text-foreground tabular-nums">
                    {formatRupees(data.totalGrossSalesPaise)}
                  </strong>{" "}
                  · Returns:{" "}
                  <strong className="text-rose-500 tabular-nums">
                    -{formatRupees(data.totalReturnsPaise)}
                  </strong>
                </span>
              )}
              <span>
                <strong className="text-foreground tabular-nums">{data.totalSalesCount}</strong>{" "}
                sale{data.totalSalesCount === 1 ? "" : "s"}
              </span>
            </div>
          </div>

          <div className="h-[300px] w-full">
            <ResponsiveContainer width="100%" height="100%" minWidth={0} minHeight={260}>
              <BarChart
                data={data.buckets}
                margin={{ top: 22, right: 12, left: 4, bottom: 8 }}
              >
                <CartesianGrid
                  stroke="var(--border)"
                  strokeDasharray="3 3"
                  vertical={false}
                  opacity={0.7}
                />
                <XAxis
                  dataKey="label"
                  tick={{ fill: "var(--muted)", fontSize: 11 }}
                  axisLine={{ stroke: "var(--border)" }}
                  tickLine={false}
                  interval={0}
                />
                <YAxis
                  domain={hasNegative ? ["auto", "auto"] : allZero ? [0, 100_000] : [0, "auto"]}
                  padding={hasNegative ? { top: 20, bottom: 20 } : { top: 18 }}
                  tickFormatter={(val) => formatCompactINR(Number(val))}
                  tick={{ fill: "var(--muted)", fontSize: 11 }}
                  axisLine={false}
                  tickLine={false}
                  width={60}
                />
                {hasNegative && (
                  <ReferenceLine y={0} stroke="var(--border)" strokeWidth={1.25} />
                )}
                <Tooltip
                  content={<SalesTrendTooltip />}
                  cursor={{ fill: "var(--surface-hover)", opacity: 0.45 }}
                />
                <Bar dataKey="netSalesPaise" radius={[6, 6, 0, 0]} maxBarSize={44}>
                  {data.buckets.map((b) => (
                    <Cell
                      key={b.key}
                      fill={b.netSalesPaise < 0 ? "#f43f5e" : "var(--brand)"}
                    />
                  ))}
                  <LabelList dataKey="netSalesPaise" content={renderBarCompactLabel} />
                </Bar>
              </BarChart>
            </ResponsiveContainer>
          </div>
          {allZero && (
            <div className="text-center text-xs text-muted">
              No sales recorded during {data.periodLabel.toLowerCase()}.
            </div>
          )}
        </div>
      )}
    </div>
  );
}
