import { useState } from "react";
import { X, Calculator as CalculatorIcon } from "lucide-react";

export function CalculatorWidget({ onClose }: { onClose: () => void }) {
  const [display, setDisplay] = useState("0");
  const [previousValue, setPreviousValue] = useState<number | null>(null);
  const [operator, setOperator] = useState<string | null>(null);
  const [waitingForNewValue, setWaitingForNewValue] = useState(false);

  const performCalculation = (op: string, a: number, b: number): number | null => {
    switch (op) {
      case "+": return a + b;
      case "−": return a - b;
      case "×": return a * b;
      case "÷": return b === 0 ? null : a / b;
      default: return b;
    }
  };

  const handleInput = (val: string) => {
    if (display === "Error") {
      setDisplay(val === "." ? "0." : val);
      setWaitingForNewValue(false);
      return;
    }
    if (waitingForNewValue) {
      setDisplay(val === "." ? "0." : val);
      setWaitingForNewValue(false);
    } else {
      if (val === "." && display.includes(".")) return;
      setDisplay(display === "0" && val !== "." ? val : display + val);
    }
  };

  const handleOperator = (nextOp: string) => {
    if (display === "Error") {
      clear();
      return;
    }
    const currentValue = parseFloat(display);
    if (previousValue === null) {
      setPreviousValue(currentValue);
    } else if (operator && !waitingForNewValue) {
      const result = performCalculation(operator, previousValue, currentValue);
      if (result === null) {
        setDisplay("Error");
        setPreviousValue(null);
        setOperator(null);
        setWaitingForNewValue(true);
        return;
      }
      const finalResult = String(parseFloat(result.toFixed(6)));
      setDisplay(finalResult);
      setPreviousValue(parseFloat(finalResult));
    }
    setOperator(nextOp);
    setWaitingForNewValue(true);
  };

  const calculate = () => {
    if (operator === null || previousValue === null || display === "Error") return;
    const currentValue = parseFloat(display);
    const result = performCalculation(operator, previousValue, currentValue);
    setDisplay(result === null ? "Error" : String(parseFloat(result.toFixed(6))));
    setPreviousValue(null);
    setOperator(null);
    setWaitingForNewValue(true);
  };

  const clear = () => {
    setDisplay("0");
    setPreviousValue(null);
    setOperator(null);
    setWaitingForNewValue(false);
  };

  const handleDelete = () => {
    if (waitingForNewValue || display === "Error") {
      setDisplay("0");
      return;
    }
    setDisplay(display.length > 1 ? display.slice(0, -1) : "0");
  };

  const equationStr = previousValue !== null && operator ? `${previousValue} ${operator}` : "";

  return (
    <div className="fixed top-16 right-6 z-50 w-[280px] bg-surface/95 backdrop-blur-xl border border-border rounded-3xl shadow-2xl overflow-hidden">
      <div className="flex items-center justify-between p-4 bg-background/80 border-b border-border">
        <div className="flex items-center gap-2">
          <div className="p-1.5 bg-brand/20 rounded-lg">
            <CalculatorIcon className="w-4 h-4 text-brand" />
          </div>
          <h3 className="font-bold text-foreground text-sm tracking-wide">Calculator</h3>
        </div>
        <button
          onClick={onClose}
          aria-label="Close calculator"
          className="p-1.5 rounded-lg text-muted hover:text-rose-400 hover:bg-rose-500/10 transition-all"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="p-4 space-y-4">
        <div className="bg-background p-3 rounded-2xl border border-border shadow-inner text-right">
          <div className="text-xs text-muted min-h-[16px] mb-1 font-mono tracking-wider">{equationStr}</div>
          <div className="text-3xl font-bold text-foreground font-mono tracking-tight truncate" data-testid="calc-display">
            {display}
          </div>
        </div>

        <div className="grid grid-cols-4 gap-2">
          <button onClick={clear} className="col-span-2 p-3 rounded-xl bg-rose-500/15 text-rose-400 font-bold text-sm hover:bg-rose-500/25">AC</button>
          <button onClick={handleDelete} className="p-3 rounded-xl bg-surface-hover text-foreground font-bold hover:opacity-80">C</button>
          <button onClick={() => handleOperator("÷")} className="p-3 rounded-xl bg-brand/15 text-brand font-bold text-lg hover:bg-brand/25">÷</button>

          {["7", "8", "9"].map((d) => (
            <button key={d} onClick={() => handleInput(d)} className="p-3 rounded-xl bg-surface-hover text-foreground font-semibold text-lg hover:opacity-80">{d}</button>
          ))}
          <button onClick={() => handleOperator("×")} className="p-3 rounded-xl bg-brand/15 text-brand font-bold text-lg hover:bg-brand/25">×</button>

          {["4", "5", "6"].map((d) => (
            <button key={d} onClick={() => handleInput(d)} className="p-3 rounded-xl bg-surface-hover text-foreground font-semibold text-lg hover:opacity-80">{d}</button>
          ))}
          <button onClick={() => handleOperator("−")} className="p-3 rounded-xl bg-brand/15 text-brand font-bold text-lg hover:bg-brand/25">−</button>

          {["1", "2", "3"].map((d) => (
            <button key={d} onClick={() => handleInput(d)} className="p-3 rounded-xl bg-surface-hover text-foreground font-semibold text-lg hover:opacity-80">{d}</button>
          ))}
          <button onClick={() => handleOperator("+")} className="p-3 rounded-xl bg-brand/15 text-brand font-bold text-lg hover:bg-brand/25">+</button>

          <button onClick={() => handleInput("0")} className="col-span-2 p-3 rounded-xl bg-surface-hover text-foreground font-semibold text-lg hover:opacity-80">0</button>
          <button onClick={() => handleInput(".")} className="p-3 rounded-xl bg-surface-hover text-foreground font-bold text-lg hover:opacity-80">.</button>
          <button onClick={calculate} className="p-3 rounded-xl bg-brand text-white font-bold text-lg hover:opacity-90">=</button>
        </div>
      </div>
    </div>
  );
}
