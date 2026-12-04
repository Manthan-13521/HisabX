# Start Here — AquaSync Agent Quickstart

## 1. Privacy Notice for the Owner
Before analyzing uploaded bills, handwritten pages, or receipts, remind the owner:
> Uploading images or document text to an external AI assistant transmits those document contents to your AI provider. AquaSync itself runs 100% locally and never transmits your database or records over the network.

## 2. Discover Live Instance & Schema
```bash
aquasync-agent status --json
aquasync-agent capabilities --json
aquasync-agent schema --json
```
Always check `dbInstanceId` and `schemaVersion` (must be `9` for this desktop release) before reading or proposing.
Note: Before proposing tax-inclusive/exclusive GST treatments, check business profile GST settings (`gstRegistrationType` / `gstPriceMode`). If `'PENDING_CONFIRMATION'`, ask the owner to confirm in **Settings**.
Do not pass passwords as plain CLI arguments (`--password` does not exist). Authenticate cleanly via stdin into a short-lived scoped session:
```bash
aquasync-agent auth login --username business --password-stdin --scope propose --agent-source codex
```

## 3. Standard AI-Assisted Workflow (10 Mandatory Steps)
1. **Read existing records first:** `customers search` and `products search` (paginated, small limits).
2. **Inspect attachments read-only:** `attachments inspect --file <path>` to verify image/PDF magic bytes, size (`<= 10 MB`), and SHA-256 duplicate status without mutating storage.
3. **Interpret deterministically:** Compute totals in integer paise (`1 INR = 100 paise`) and quantities in integer milli-units (`1 unit = 1000`).
4. **Create a proposal batch (no DB commit):** `aquasync-agent proposals create --file batch.json`.
5. **Handle `NEEDS_USER_VERIFICATION`:** If any field is ambiguous, display the exact alternatives and ask the owner to verify/edit inside AquaSync UI.
6. **Present before/after preview clearly:** Show Customer Name + ID, current receivable/payable balance, proposed line items / payments, warnings (`POSSIBLE_DUPLICATE_TRANSACTION`, `AI_TOTAL_MISMATCH`, `DUPLICATE_ATTACHMENT_DETECTED`), and resulting balance.
7. **Owner approves in AquaSync UI:** Ask the owner to review and approve in **AquaSync Business → Approvals** (individual rows or full batch).
8. **Execute approved proposal atomically:** Either owner clicks **Approve & Apply** in UI, or agent runs `aquasync-agent proposals apply --id <PROPOSAL_ID>` using the UI-issued approval.
9. **Reconcile & show receipt:** Output created IDs and confirm `balanceMismatches == 0` via `proposals receipt --id <PROPOSAL_ID>`.
10. **Never retry failed destructive tricks:** On rejection, stale precondition, or error, explain cleanly per `.aquasync-ai/RECOVERY_GUIDE.md`.
