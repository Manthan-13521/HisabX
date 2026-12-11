import { useEffect, useState } from "react";

/**
 * Returns a debounced copy of `value` after `delayMs` milliseconds of inactivity.
 * Immediately clears the active timer on value change or unmount.
 */
export function useDebouncedValue<T>(value: T, delayMs = 280): T {
  const [debounced, setDebounced] = useState<T>(value);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebounced(value);
    }, delayMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [value, delayMs]);

  return debounced;
}
