import { useState } from "react";
import { Calendar, ChevronDown } from "lucide-react";
import { formatDateDDMMYYYY, todayIST } from "../lib/ipc";
import { DateInput } from "./DateInput";

interface DateRangePickerPopoverProps {
  startDate: string;
  endDate: string;
  onChange: (start: string, end: string) => void;
  onlyPayments?: boolean;
  onOnlyPaymentsChange?: (val: boolean) => void;
}

function shiftDays(days: number): string {
  const now = new Date();
  now.setDate(now.getDate() - days);
  return now.toLocaleDateString("sv-SE", { timeZone: "Asia/Kolkata" });
}

function currentFYStart(): string {
  const today = todayIST();
  const y = parseInt(today.slice(0, 4), 10);
  const m = parseInt(today.slice(5, 7), 10);
  const fyYear = m >= 4 ? y : y - 1;
  return `${fyYear}-04-01`;
}

export function DateRangePickerPopover({
  startDate,
  endDate,
  onChange,
  onlyPayments,
  onOnlyPaymentsChange,
}: DateRangePickerPopoverProps) {
  const [open, setOpen] = useState(false);

  const label =
    !startDate && !endDate
      ? "All Time"
      : `${startDate ? formatDateDDMMYYYY(startDate) : "Start"} → ${endDate ? formatDateDDMMYYYY(endDate) : "Today"}`;

  const applyPreset = (s: string, e: string) => {
    onChange(s, e);
    setOpen(false);
  };

  return (
    <div className="relative">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex items-center gap-2 px-3 py-2 rounded-xl border border-border bg-surface hover:bg-surface-hover text-sm text-foreground"
      >
        <Calendar className="w-4 h-4 text-brand" />
        <span>{label}</span>
        <ChevronDown className="w-3.5 h-3.5 text-muted" />
      </button>

      {open && (
        <div className="absolute right-0 mt-2 w-72 bg-popover border border-border rounded-2xl shadow-xl p-4 z-40 space-y-3">
          <div className="grid grid-cols-2 gap-1.5">
            <button
              type="button"
              onClick={() => applyPreset(shiftDays(30), todayIST())}
              className="px-2.5 py-1.5 text-xs rounded-lg bg-surface-hover hover:bg-brand/20 text-foreground text-left"
            >
              Last 30 Days
            </button>
            <button
              type="button"
              onClick={() => applyPreset(shiftDays(90), todayIST())}
              className="px-2.5 py-1.5 text-xs rounded-lg bg-surface-hover hover:bg-brand/20 text-foreground text-left"
            >
              Last 90 Days
            </button>
            <button
              type="button"
              onClick={() => applyPreset(shiftDays(180), todayIST())}
              className="px-2.5 py-1.5 text-xs rounded-lg bg-surface-hover hover:bg-brand/20 text-foreground text-left"
            >
              Last 180 Days
            </button>
            <button
              type="button"
              onClick={() => applyPreset(currentFYStart(), todayIST())}
              className="px-2.5 py-1.5 text-xs rounded-lg bg-surface-hover hover:bg-brand/20 text-foreground text-left"
            >
              This FY
            </button>
            <button
              type="button"
              onClick={() => applyPreset("", "")}
              className="col-span-2 px-2.5 py-1.5 text-xs rounded-lg bg-brand/15 hover:bg-brand/25 text-brand font-medium text-center"
            >
              All Time
            </button>
          </div>

          <div className="border-t border-border pt-2 space-y-2">
            <div>
              <label className="block text-xs text-muted mb-1">From Date</label>
              <DateInput
                value={startDate}
                onChange={(iso) => onChange(iso, endDate)}
                className="w-full px-2.5 py-1.5 text-xs rounded-lg bg-input border border-input-border text-foreground"
              />
            </div>
            <div>
              <label className="block text-xs text-muted mb-1">To Date</label>
              <DateInput
                value={endDate}
                onChange={(iso) => onChange(startDate, iso)}
                className="w-full px-2.5 py-1.5 text-xs rounded-lg bg-input border border-input-border text-foreground"
              />
            </div>
            {onOnlyPaymentsChange && (
              <label className="flex items-center gap-2 text-xs text-foreground pt-1 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(onlyPayments)}
                  onChange={(e) => onOnlyPaymentsChange(e.target.checked)}
                  className="rounded border-border"
                />
                Only Payments
              </label>
            )}
          </div>
          <div className="flex justify-end">
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="px-3 py-1 text-xs rounded-lg bg-brand text-white"
            >
              Done
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
