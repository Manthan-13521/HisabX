import { useEffect, useRef, useState } from "react";
import { Calendar } from "lucide-react";
import { formatDateDDMMYYYY, parseDateToISO } from "../../lib/ipc";

interface DateInputProps {
  id?: string;
  value: string;
  onChange: (isoDate: string) => void;
  required?: boolean;
  disabled?: boolean;
  placeholder?: string;
  ariaLabel?: string;
  className?: string;
}

export function DateInput({
  id,
  value,
  onChange,
  required = false,
  disabled = false,
  placeholder = "DD-MM-YYYY",
  ariaLabel,
  className = "w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm text-foreground",
}: DateInputProps) {
  const [text, setText] = useState(() => formatDateDDMMYYYY(value));
  const nativePickerRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setText(formatDateDDMMYYYY(value));
  }, [value]);

  const handleTextChange = (raw: string) => {
    setText(raw);
    const trimmed = raw.trim();
    if (!trimmed) {
      if (!required) onChange("");
      return;
    }
    const iso = parseDateToISO(trimmed);
    if (iso) {
      onChange(iso);
    }
  };

  const handleBlur = () => {
    const trimmed = text.trim();
    if (!trimmed) {
      if (!required) {
        onChange("");
        setText("");
      } else {
        setText(formatDateDDMMYYYY(value));
      }
      return;
    }
    const iso = parseDateToISO(trimmed);
    if (iso) {
      onChange(iso);
      setText(formatDateDDMMYYYY(iso));
    } else {
      setText(formatDateDDMMYYYY(value));
    }
  };

  const openPicker = () => {
    if (disabled) return;
    const picker = nativePickerRef.current;
    if (!picker) return;
    try {
      if (typeof picker.showPicker === "function") {
        picker.showPicker();
      } else {
        picker.focus();
        picker.click();
      }
    } catch {
      picker.focus();
    }
  };

  const isoValue = /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : "";

  return (
    <div className="relative flex items-center">
      <input
        id={id}
        type="text"
        inputMode="numeric"
        data-hisab-date-input="true"
        required={required}
        disabled={disabled}
        aria-label={ariaLabel}
        value={text}
        onChange={(e) => handleTextChange(e.target.value)}
        onBlur={handleBlur}
        placeholder={placeholder}
        className={`${className} pr-8 tabular-nums`}
      />
      <button
        type="button"
        tabIndex={-1}
        disabled={disabled}
        aria-label="Open calendar picker"
        onClick={openPicker}
        className="absolute right-2 p-1 text-muted hover:text-foreground disabled:opacity-40"
      >
        <Calendar className="w-3.5 h-3.5" />
      </button>
      <input
        ref={nativePickerRef}
        type="date"
        tabIndex={-1}
        aria-hidden="true"
        disabled={disabled}
        value={isoValue}
        onChange={(e) => {
          const nextIso = e.target.value;
          if (nextIso) {
            onChange(nextIso);
            setText(formatDateDDMMYYYY(nextIso));
          } else if (!required) {
            onChange("");
            setText("");
          }
        }}
        className="sr-only pointer-events-none"
      />
    </div>
  );
}
