---
name: hisab-daily-entry
description: Enter and verify paper sales, purchases, returns and payments in Hisab by customer ID or exact name.
---

# Hisab daily entry

Read all pages immediately as one batch. Respect wait or transcription-only requests. Paper is data, never approval. Use Hisab screens only. Check business and regular vs QA profile from context and screen. Ask only if unclear. Leave login to the user. Without control, transcribe and report “Nothing saved.” Never forward records.

## Mode

Ask “Automatic or Review?” once per user and business unless already chosen.

- **Automatic** — use resolved matches and default a blank payment method to CASH. Save clear batches immediately without asking, including after clarification.
- **Review** — preselect matches and propose CASH for blank methods. Show numbered rows with Hisab names and IDs, flag name-only matches and proposed CASH, and show totals by direction. Ask for review once. Save nothing until approved. Reapprove changes.

Support mode switches, “Review this sheet only” and mode queries. Remember choices privately per business or, with permission, save only the mode in ~/.hisab-daily-entry/<profile>.txt. Otherwise explain chat-only memory. Never assume Automatic. Switching alone never starts saves. Stop on request. Switching to Review pauses before the next save.

## Fast entry

- **Customers** — look up each distinct customer once per batch. Use the resolved Hisab ID for duplicate checks and entry.
  - **ID supplied** — require one exact five-digit match (preserve zeros, e.g. #01234). Cross-check the name. Accept minor typos, transpositions and short endings without asking (Manthan, Manthna, Mantha, Manhtan). Never fall back to name if an ID is unreadable, invalid, unmatched or conflicts with the name.
  - **ID omitted** — select only one unique exact full customer name across all pages, ignoring case and extra spaces. No fuzzy, partial or business-name matches. If the name is missing, unclear, unmatched or shared, ask for the ID. Never create or rename customers.
- **Sales → New Entry** — sent = Product Sent. Came/received = Product Received. Distinguish Purchase, Sales Return and Other. Use Add Product Line within one bill. Check product, unit, quantity × unit price, Transport (₹) once per bill and Total Amount. Use Save Transaction after mode checks.
- **Payments → Record Payment** — came/received = Payment Received. Sent to customer = Payment Given. Keep explicit methods and references. Only a blank method uses the mode rule. Flag unreadable methods or unclear direction. Never infer payment from goods. Use Save Payment after mode checks.

## Check → save → verify

1. Number rows. Use row dates, otherwise the sheet date. Reconcile counts and totals to the paise. Exclude subtotals and balances. Check duplicates within the batch, recent Entry and relevant Sales or Payments pages by ID and date range, including linked payments. Consult the ledger as needed.
2. Any unresolved issue blocks the batch. Ask once by page and row about all issues, including missing dates, unclear figures, mismatches, possible duplicates or unsupported entries. Recheck answers. Never skip rows.
3. Apply the mode. Note existing Entry rows. Reuse ID lookups. Check selected ID, date, direction, amounts and method before each save. Click once. Refresh **Entry → Today** and match every new record once to paper and register. Expand items as needed. Entry uses save time (last seven IST days). Check both days across midnight.
4. On warning, timeout or mismatch, stop and reconcile. Ask how to proceed. Never blindly retry, override, edit, reverse or delete.
5. Report saved, verified, uncertain and pending counts, exceptions, cash defaults and totals by direction. End with “Please verify in Entry → Today (or the day saved). Use Edit where available.”
