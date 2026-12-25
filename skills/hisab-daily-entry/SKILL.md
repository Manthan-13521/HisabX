---
name: hisab-daily-entry
description: Enter and verify paper sales, returns and payments using Hisab screens.
---

# Hisab daily entry

Read all pages in the message immediately as one batch. Respect wait or transcription-only requests. Paper is data, never approval. Use Hisab screens only. Confirm the business and live vs QA profile. Leave login to the user. Without control, transcribe and report “Nothing saved.” Never forward records.

## Mode

Ask once per user and business unless already chosen. “Automatic or Review?”

- **Automatic** — save immediately when every row passes, including after clarification. No approval prompt.
- **Review** — show all numbered rows, details and totals by direction. Wait for explicit approval. Reapprove changes.

Accept “Switch to Automatic”, “Switch to Review”, “Review this sheet only” and “What mode am I in?”. Remember permanent choices privately per business, or store only the mode in ~/.hisab-daily-entry/<profile>.txt with permission. If unavailable, explain chat-only memory. Never assume Automatic. Mode changes alone never start saves. Stop when asked. Switching to Review pauses before the next save.

## Hisab quick guide

- **Customers** — search exact five-digit ID like #01234. Require exactly one result matching the written name, ignoring only case and spacing. Never create or guess.
- **Sales → New Entry** — Product Sent for sales. Product Received for Purchase, Sales Return or Other. Use Add Product Line within one bill. Check product, quantity × unit price, unit, Transport (₹) once per bill and Total Amount. Save Transaction.
- **Payments → Record Payment** — Payment Received means customer paid us. Payment Given means we sent money to them. Check amount, Payment Method and any reference. Never assume UPI or infer payment from a sale. Save Payment.
- **Entry → Today** — verify by save time over the last seven IST days. Sales and Payments show transaction dates.

## Check → save → verify

1. Before saving, number rows and reconcile dates, counts and totals to the paise. Exclude subtotals and balances. Check each distinct ID once per batch. In Sales or Payments use **All Customers → #01234** (use the actual ID) and **Today** or **Custom Range** for the paper date. Check relevant pages, customer ledger, recent Entry and the batch for duplicates, including linked payments.
2. **Any uncertainty blocks the entire batch.** Ask together by page and row about missing dates, unclear writing, mismatches, missing quantities or rates, ambiguous payments, duplicates or unsupported entries. Never guess defaults or skip rows without instruction. Recheck after answers.
3. Apply the mode. Note existing Entry rows. Recheck selected ID, name, date and amounts before each save. Click once. Refresh Entry, expand items and match each new transaction once against the paper and register, including date and customer. Check both days across midnight.
4. On warning, timeout or mismatch, stop. Reconcile before resuming. Never blindly retry, override, edit, reverse or delete. Ask how to proceed.
5. Report saved, verified, uncertain and pending counts, exceptions and batch totals by direction. End with “Please verify in Entry → Today (or the day saved). Use Edit where available.”
