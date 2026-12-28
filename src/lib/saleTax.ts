import { calcTaxPaise } from "./ipc";

export const CGST_SGST_PRESETS = ["0", "1.5", "2.5", "6", "9", "14"] as const;
export const IGST_PRESETS = ["0", "3", "5", "12", "18", "28"] as const;

export function pctToBps(pctStr: string): number {
  const n = Number(pctStr);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.min(10_000, Math.round(n * 100));
}

export function inferTaxPctString(taxPaise: number, taxableBasePaise: number, presets: readonly string[]): string {
  if (taxPaise <= 0 || taxableBasePaise <= 0) return "0";
  for (const preset of presets) {
    if (calcTaxPaise(taxableBasePaise, pctToBps(preset)) === taxPaise) {
      return preset;
    }
  }
  const approxBps = Math.round((taxPaise * 10_000) / taxableBasePaise);
  for (const delta of [0, -1, 1]) {
    const candidate = Math.max(0, Math.min(10_000, approxBps + delta));
    if (calcTaxPaise(taxableBasePaise, candidate) === taxPaise) {
      return (candidate / 100).toFixed(2).replace(/\.?0+$/, "");
    }
  }
  return ((taxPaise * 100) / taxableBasePaise).toFixed(2).replace(/\.?0+$/, "");
}
