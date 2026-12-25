import { ChevronLeft, ChevronRight } from "lucide-react";

export const PAGE_SIZE_OPTIONS = [50, 100, 200] as const;

interface PaginationBarProps {
  page: number;
  limit: number;
  total: number;
  totalPages: number;
  itemLabel?: string;
  isFetching?: boolean;
  onPageChange: (nextPage: number, direction?: "next" | "prev") => void;
  onLimitChange: (nextLimit: number) => void;
}

export function PaginationBar({
  page,
  limit,
  total,
  totalPages,
  itemLabel = "records",
  isFetching = false,
  onPageChange,
  onLimitChange,
}: PaginationBarProps) {
  const safePage = Math.max(1, page);
  const safeTotalPages = Math.max(1, totalPages);
  const start = total === 0 ? 0 : (safePage - 1) * limit + 1;
  const end = total === 0 ? 0 : Math.min(total, safePage * limit);

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 border-t border-slate-200 dark:border-slate-800/80 bg-slate-50/70 dark:bg-slate-900/40 text-xs">
      <div className="flex flex-wrap items-center gap-3 text-slate-500 dark:text-slate-400">
        <span>
          Showing{" "}
          <span className="font-semibold text-slate-900 dark:text-slate-100">
            {start.toLocaleString("en-IN")}–{end.toLocaleString("en-IN")}
          </span>{" "}
          of{" "}
          <span className="font-semibold text-slate-900 dark:text-slate-100">
            {total.toLocaleString("en-IN")}
          </span>{" "}
          {itemLabel}
        </span>

        <div className="flex items-center gap-1">
          <span className="text-slate-500 dark:text-slate-400 mr-1">Per page:</span>
          {PAGE_SIZE_OPTIONS.map((opt) => (
            <button
              key={opt}
              type="button"
              disabled={isFetching}
              onClick={() => onLimitChange(opt)}
              className={`px-2 py-1 rounded border text-xs font-medium transition-colors ${
                limit === opt
                  ? "bg-brand text-brand-foreground border-brand"
                  : "border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              }`}
            >
              {opt}
            </button>
          ))}
        </div>
      </div>

      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={() => onPageChange(Math.max(1, safePage - 1), "prev")}
          disabled={safePage <= 1 || isFetching}
          className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-40 disabled:cursor-not-allowed"
        >
          <ChevronLeft className="w-3.5 h-3.5" />
          Prev
        </button>

        <span className="text-slate-600 dark:text-slate-300 px-1.5 whitespace-nowrap">
          Page <span className="font-semibold">{safePage.toLocaleString("en-IN")}</span> of{" "}
          <span className="font-semibold">{safeTotalPages.toLocaleString("en-IN")}</span>
        </span>

        <button
          type="button"
          onClick={() => onPageChange(Math.min(safeTotalPages, safePage + 1), "next")}
          disabled={safePage >= safeTotalPages || isFetching}
          className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-40 disabled:cursor-not-allowed"
        >
          Next
          <ChevronRight className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}
